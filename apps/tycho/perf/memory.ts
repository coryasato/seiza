// DuckDB's memory across a session on a large Parquet file, in Chromium: what
// views, filters, groupings, and stopped tasks build is all given back, so
// the budget a filter is checked against (`seiza_duckdb::sql::MEMORY_SQL`)
// never fills for good. By hand, since it needs the ~1 GB file
// (`just tycho drop-files x27.parquet`); run it after a change to how a query
// is canceled (`engines/duckdb/web/src/engine.ts`), to what a view or a task
// stores and drops, or to the budget.
//
// 1. A filter, then `clear all`; a filter cleared while its index builds.
// 2. A grouping and its "Show all rows" (`rows all`), both closed; "Show
//    all rows" stopped while its index builds; a grouping stopped mid-way
//    from its view's row.
// 3. `duplicates`, its view closed; another stopped from the top bar's
//    tasks, its view closing with it.
// 4. A filter typed in a second view and built while All rows is shown, its
//    view closed before it's shown again.
// Then: `tycho_view` holds no table; `CHECKPOINT tycho_view` runs (a
// canceled `CREATE TABLE … AS` left a write transaction open, which
// refuses it); the memory the budget counts is within 32 MiB of what it was
// with the file just opened; and a filter runs, its index stored compressed
// (under 64 MiB: uncompressed, 40 million row numbers take ~400 MiB).
// No console errors.
//
// DuckDB is read through `?bench`'s `__tychoBridge`. Its answers are Arrow,
// which nothing here decodes: a value is read out of the message of an
// `error()` DuckDB raises with it (`read`).
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build, and another file's path to use it instead.
// Usage: node apps/tycho/perf/memory.ts [url] [file.parquet]

import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x27.parquet');
const TIMEOUT = 60_000;
/** A grouping or an index of every row of the large file. */
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const MIB = 1 << 20;
/** What the counted memory may end over its start. */
const SLACK_MIB = 32;
/** An index of the file's rows, compressed, stays under this. */
const INDEX_MIB = 64;
/** The budget's own query (`seiza_duckdb::sql::MEMORY_SQL`), read from
 *  where it's written, so the check counts what the app counts. */
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `SELECT coalesce((${sql}), 0)`;
})();
const TABLES = "SELECT count(*) FROM duckdb_tables() WHERE database_name = 'tycho_view'";
const IN_TABLES = "SELECT coalesce(sum(memory_usage_bytes), 0)::BIGINT FROM duckdb_memory() WHERE tag = 'IN_MEMORY_TABLE'";

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { kind: string; name: string }; filters?: unknown[] } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean }[]; tasks: unknown[] };
  __tychoWorkbench?: { notice?: string | null; status?: string };
};

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

/** How long a parked view's index of the large file may take to be built. */
const PARKED_MS = 60_000;

/** Ids the app's own queries never use. */
let nextId = 900_000;

/** Sends `sql` through the app's bridge: null, or the error's message. */
const send = (page: Page, sql: string): Promise<string | null> =>
  page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );

/** The one value `sql` selects, as a number. */
async function read(page: Page, sql: string): Promise<number> {
  const message = await send(page, `SELECT error('tycho-read:' || (${sql})::VARCHAR || ':')`);
  const value = message?.match(/tycho-read:(-?\d+):/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return Number(value);
}

/** Types `line` into the command bar and runs it. */
async function command(page: Page, line: string): Promise<void> {
  // A press while a menu is still closing opens nothing: pressed again.
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(200);
  // An answer keeps the bar open.
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}

/** Waits until no task runs and no filter's index is being built. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: LONG },
  );
  // Past the drops the app sends as a view or a task ends.
  // wait: to convert (the drops sent: the log quiet)
  await page.waitForTimeout(1000);
}

/** Opens the left panel, where the views list is. */
async function showViews(page: Page): Promise<void> {
  if (!(await page.locator('#views').isVisible())) await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: TIMEOUT });
}

/** Closes every view but All rows: one a task is reading by its row's
 *  Stop, the rest by the list's Close all and its one ask. */
async function closeViews(page: Page): Promise<void> {
  await showViews(page);
  for (;;) {
    // A locator, found again if its row is drawn anew under the press.
    const stop = page.locator('#views [aria-label^="Stop reading "]').first();
    if (!(await stop.count())) break;
    const before = (await views(page)).length;
    await stop.click({ timeout: TIMEOUT });
    // Each press takes a view with it, or the run fails here.
    await page.waitForFunction((before) => (globalThis as CheckGlobal).__tychoViews!.views.length < before, before, { timeout: TIMEOUT });
  }
  if ((await views(page)).length > 1) {
    await page.click('[data-views-menu]');
    await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
    await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 1, null, { timeout: TIMEOUT });
  }
  await idle(page);
}

const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.map((view) => view.name));
const count = async (page: Page) => (await page.textContent('[data-count]').catch(() => null)) ?? '(no count)';
const notice = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench?.notice ?? '');

/** Fills `outcomes` as it goes, so a run that throws keeps what passed. */
async function run(page: Page, outcomes: Outcome[]): Promise<void> {
  const check = (what: string, ok: boolean, detail: string) => outcomes.push({ what, ok, detail });
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);

  // The file, from the first screen's row.
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  const all = await count(page);
  const start = await read(page, COUNTED);
  check('the file opened', (await read(page, TABLES)) === 0, `${all}; DuckDB counts ${Math.round(start / MIB)} MiB`);

  // 1. A filter cleared, and one cleared while it builds.
  await command(page, 'filter H > 15');
  await idle(page);
  const filtered = await count(page);
  check('a filter', filtered !== all && / of /.test(filtered), filtered);
  await command(page, 'clear all');
  await idle(page);
  await command(page, 'filter H > 16');
  const building = await count(page);
  await command(page, 'clear all');
  await idle(page);
  check('a filter cleared while it built', /Counting|Filtering/.test(building) && (await count(page)) === all, `"${building}" when it was cleared, then ${await count(page)}`);

  // 2. A grouping and its rows, closed; a grouping stopped.
  await command(page, 'group class count median(H)');
  await idle(page);
  await command(page, 'rows all');
  await idle(page);
  const made = await views(page);
  check('a grouping and "Show all rows"', made.length === 3, made.join(', '));
  await closeViews(page);
  // "Show all rows" stopped while its index builds: its grouping's first.
  await command(page, 'group class count');
  await idle(page);
  await command(page, 'rows all');
  // wait: to convert (the allRows task running)
  await page.waitForTimeout(1500);
  const indexing = await page.evaluate(() => (globalThis as unknown as { __tychoViews: { tasks: { kind: string; label: string; running: boolean }[] } }).__tychoViews.tasks);
  await closeViews(page);
  check(
    '"Show all rows" stopped mid-way',
    // Its own task alone: the view never builds the same index itself.
    indexing.length === 1 && indexing[0]!.kind === 'allRows' && (await views(page)).length === 1,
    `tasks when it was stopped: ${indexing.map((task) => `${task.label} (${task.kind}, ${task.running ? 'running' : 'waiting'})`).join('; ')}`,
  );
  await command(page, 'group class count median(H)');
  // wait: to convert (the grouping's task running)
  await page.waitForTimeout(1500);
  const stopping = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks.length);
  await closeViews(page);
  check('a grouping stopped mid-way', stopping === 1 && (await views(page)).length === 1, `${stopping} task(s) running when it was stopped`);

  // 3. `duplicates`, and one stopped from the top bar.
  await command(page, 'duplicates class');
  await idle(page);
  await closeViews(page);
  await command(page, 'duplicates class, H');
  await page.waitForSelector('header [data-tasks]', { timeout: TIMEOUT });
  await page.click('header [data-tasks]');
  await page.click('#tasks [data-task-stop]');
  await idle(page);
  check('duplicates stopped from the tasks', (await views(page)).length === 1, (await views(page)).join(', '));

  // 4. A second view's index, built while All rows is shown, never shown.
  await showViews(page);
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.click('[data-plus-menu] [role=menuitem]:has-text("New view of all rows")');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 2, null, { timeout: TIMEOUT });
  await command(page, 'filter H > 15');
  await page.click('#views li[data-view="0"] button');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views[0]!.current, null, { timeout: TIMEOUT });
  // Its index answers behind All rows: the one table in `tycho_view`.
  const deadline = Date.now() + PARKED_MS;
  let parkedTables = await read(page, TABLES);
  while (parkedTables !== 1 && Date.now() < deadline) {
    // wait: poll
    await page.waitForTimeout(500);
    parkedTables = await read(page, TABLES);
  }
  // Past its `CREATE`'s answer reaching the app.
  // wait: to convert (the CREATE's answer in the app's state)
  await page.waitForTimeout(2000);
  // What the app said and was doing, for a run where it isn't there.
  const meanwhile = parkedTables === 1 ? '' : `; notice: ${await notice(page) || 'none'}; tasks: ${await page.evaluate(() => JSON.stringify((globalThis as unknown as { __tychoViews: { tasks: unknown[] } }).__tychoViews.tasks))}`;
  await closeViews(page);
  check('a view closed with an index it was never shown with', parkedTables === 1, `${parkedTables} table(s) in tycho_view before it closed${meanwhile}`);

  // What's left.
  const tables = await read(page, TABLES);
  check('tycho_view holds no table', tables === 0, `${tables} table(s)`);
  const checkpoint = await send(page, 'CHECKPOINT tycho_view');
  check('no write transaction is left open', checkpoint === null, checkpoint ?? 'CHECKPOINT tycho_view ran');
  const end = await read(page, COUNTED);
  check(
    `the counted memory is back within ${SLACK_MIB} MiB`,
    end - start <= SLACK_MIB * MIB,
    `${Math.round(start / MIB)} MiB with the file opened, ${Math.round(end / MIB)} MiB after`,
  );

  // A filter after it all.
  await command(page, 'filter H > 15');
  await idle(page);
  const after = await count(page);
  const index = await read(page, IN_TABLES);
  const said = await notice(page);
  check('a filter runs after it', after === filtered && !/Couldn't filter/.test(said), `${after}${said ? `; "${said}"` : ''}`);
  check(`its index is stored compressed (under ${INDEX_MIB} MiB)`, index < INDEX_MIB * MIB, `${Math.round(index / MIB)} MiB of in-memory tables`);
}

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x27.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}

const browser = await chromium.launch();
const errors: string[] = [];
const outcomes: Outcome[] = [];
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.goto(url.href);
  await run(page, outcomes);
} catch (error) {
  outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
} finally {
  await browser.close();
}
for (const error of errors) outcomes.push({ what: 'no console error', ok: false, detail: error });
let failures = 0;
for (const outcome of outcomes) {
  if (!outcome.ok) failures += 1;
  console.log(`${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
