// What the page says of a build that spills, in Chromium, Firefox, and
// WebKit: DuckDB writes the blocks its limit leaves no room for to buffers in
// the tab's memory (`crate/src/engine.rs`' `SPILL_SQL`), and the task says how
// much (`docs/DECISIONS.md`, "Scope", 2026-12-29).
//
// DuckDB's own limit is lowered to 128 MiB ahead of the lock
// (`limits-side.ts`), the app's line and cap left as they are, so a grouping
// of `data/drop/asteroids-x3.parquet` by a name a row spills in seconds. Then:
// 1. While it builds, the new view's haze and the task's line under Tasks
//    both say "using 812 MiB more of the tab's memory" after what the task
//    reads, and the figure they reach is near DuckDB's own.
// 2. It's stored whole: its groups are the rows DuckDB counts apart.
// 3. The meter in the views list's foot counts what DuckDB holds, spilled or
//    not, and no task says it spills once none runs.
// No console errors.
//
// By hand, on the release build (`just tycho preview`), since it needs the
// large file (`just tycho drop-files x3.parquet`).
// Usage: node apps/tycho/perf/spill.ts [url] [--only chromium,firefox,webkit]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { command, counted, idle, LIST, LONG, makeCheck, MIB, read, TIMEOUT, type CheckGlobal } from './duckdb-side.ts';
import { sendBeforeLock, settled } from './limits-side.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
url.searchParams.set('bench', '');
const FILE = join(import.meta.dirname, '../data/drop/asteroids-x3.parquet');
const LIMIT_MIB = 128;
const KEY = 'full_name';
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };
const at = process.argv.indexOf('--only');
const only = at < 0 ? Object.keys(ENGINES) : (process.argv[at + 1] ?? '').split(',');
if (only.some((name) => !(name in ENGINES))) {
  console.error(`--only takes ${Object.keys(ENGINES).join(', ')}`);
  process.exit(2);
}
if (!existsSync(FILE)) {
  console.error(`${FILE} isn't there: run \`just tycho drop-files x3.parquet\` first`);
  process.exit(2);
}

/** Words said of the spill, by where they were read. */
interface Said {
  haze: string[];
  list: string[];
}
/** In the page: each new text of the haze and of the tasks' lines kept, read
 *  every frame, since a build says a figure for a quarter of a second. */
function keepWords(): void {
  const said: Said = { haze: [], list: [] };
  (globalThis as unknown as { __said: Said }).__said = said;
  const keep = (list: string[], nodes: Iterable<Element>) => {
    for (const node of nodes) {
      const text = node.textContent ?? '';
      if (/tab's memory/.test(text) && list.at(-1) !== text) list.push(text);
    }
  };
  const look = () => {
    keep(said.haze, document.querySelectorAll('[data-task-haze]'));
    keep(said.list, [...document.querySelectorAll('[data-task]')].filter((task) => !task.closest('[data-task-haze]')));
    requestAnimationFrame(look);
  };
  look();
}

/** The most MiB `said` gives, or 0 where nothing was said. */
const most = (said: string[]) =>
  Math.max(0, ...said.map((text) => /using ([\d.,]+) (MiB|GiB) more of the tab's memory/.exec(text)).map((found) => (found ? Number(found[1]!.replaceAll(',', '')) * (found[2] === 'GiB' ? 1024 : 1) : 0)));

async function run(page: Page, check: ReturnType<typeof makeCheck>['check']): Promise<void> {
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await settled(page);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(FILE);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(FILE), { timeout: TIMEOUT });
  await panel(page, 'columns', true);
  await page.waitForSelector(LIST, { timeout: TIMEOUT });
  await idle(page);
  const start = await counted(page);
  // The tasks' list, open while the grouping builds.
  await command(page, `group ${KEY} count max(H)`);
  await page.click('header [data-tasks]', { timeout: TIMEOUT });
  // DuckDB's own figure, asked between the build's slices.
  let spilled = 0;
  const until = Date.now() + LONG;
  while (Date.now() < until && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks.length > 0))) {
    spilled = Math.max(spilled, Number(await read(page, 'SELECT coalesce(sum(temporary_storage_bytes), 0)::BIGINT FROM duckdb_memory()')) / MIB);
    // wait: poll
    await page.waitForTimeout(250);
  }
  await idle(page);
  const said = await page.evaluate(() => (globalThis as unknown as { __said: Said }).__said);
  const figures = `DuckDB's at most ${spilled.toFixed(0)} MiB, ${LIMIT_MIB} MiB its limit`;
  check('the grouping spills', spilled > 64, figures);
  // Both polled, a quarter of a second apart: near, never the same reading.
  const near = (figure: number) => figure > spilled / 2 && figure < spilled * 2;
  check("the haze says what the task takes of the tab's memory", near(most(said.haze)), `${said.haze.at(-1) ?? 'nothing said'}; at most ${most(said.haze)} MiB, ${figures}`);
  check('so does its line under Tasks', near(most(said.list)), `${said.list.at(-1) ?? 'nothing said'}; at most ${most(said.list)} MiB`);

  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView);
  const groups = await page.evaluate(() => document.querySelector('#toolbar [data-count]')?.textContent ?? '');
  const file = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.source.name ?? '');
  const table = await read(page, "SELECT max(estimated_size) FROM duckdb_tables() WHERE database_name = 'tycho_view'");
  check('it is stored, a row a group', Number(groups.replace(/\D/g, '')) > 1_000_000 && Number(table) === Number(groups.replace(/\D/g, '')), `"${groups}", ${table} rows in its table; ${file}, ${view ? 'shown' : 'no view'}`);

  const held = await counted(page);
  const foot = await page.locator(`${LIST} [data-memory]`).textContent();
  const meter = Number(/([\d,]+) of 2,918 MiB/.exec(foot ?? '')?.[1]?.replaceAll(',', ''));
  check('the meter counts what DuckDB holds, spilled or not', Math.abs(meter - held) <= 32 && held > start, `"${foot}", ${held} MiB held (${start} before)`);
  const still = await page.evaluate(() => /tab's memory/.test(document.querySelector('[data-task-haze]')?.textContent ?? ''));
  check('nothing says it spills once no task runs', !still, still ? 'the haze does' : 'nothing does');
}

const { check, failures } = makeCheck();
for (const name of only) {
  const browser = await ENGINES[name]!.launch();
  console.log(`\n${name} ${browser.version()}`);
  try {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await context.addInitScript(sendBeforeLock, [`SET GLOBAL memory_limit = '${LIMIT_MIB}MiB'`]);
    await context.addInitScript(keepWords);
    const page = await context.newPage();
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
    await run(page, check).catch((error: unknown) => check('the run finished', false, error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error)));
    check('no console error', errors.length === 0, errors.join('; '));
  } finally {
    await browser.close();
  }
}
console.log(failures() ? `\nFAIL: ${failures()} check(s)` : '\nPASS');
process.exit(failures() ? 1 : 0);
