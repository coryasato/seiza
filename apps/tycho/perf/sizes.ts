// Whether the memory DuckDB gains over a build is a size worth showing for
// what was built (`docs/DECISIONS.md`, "Scope", 2026-11-29: DuckDB gives no
// size per table, so a view's size is measured as it's built), in Chromium
// on a large Parquet file. By hand, since it needs the ~1 GB file
// (`just tycho drop-files x27.parquet`); run it after a change to what the
// budget counts (`seiza_duckdb::sql::MEMORY_SQL`) or a DuckDB-Wasm bump.
//
// A filter's index, a sort's copy, and a grouping, each built twice and
// dropped after each: the counted memory before, built, and dropped, and
// the in-memory tables' own figure beside it. A size holds up if the two
// builds of the same thing gain about the same, and the total is back
// where it was once it's dropped.
//
// Usage: node apps/tycho/perf/sizes.ts [url] [file.parquet]

import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x27.parquet');
const TIMEOUT = 60_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const MIB = 1 << 20;
/** Two builds of the same thing may differ by this, and a drop leave it. */
const SLACK_MIB = 16;
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `SELECT coalesce((${sql}), 0)`;
})();
const IN_TABLES = "SELECT coalesce(sum(memory_usage_bytes), 0)::BIGINT FROM duckdb_memory() WHERE tag = 'IN_MEMORY_TABLE'";

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { name: string }; sort?: unknown } | null;
  __tychoViews?: { views: { id: number }[]; tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null };
};

let nextId = 800_000;
const send = (page: Page, sql: string): Promise<string | null> =>
  page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );
async function read(page: Page, sql: string): Promise<number> {
  const message = await send(page, `SELECT error('tycho-read:' || (${sql})::VARCHAR || ':')`);
  const value = message?.match(/tycho-read:(-?\d+):/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return Number(value);
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar detached, or the command's answer shown)
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
async function idle(page: Page): Promise<void> {
  // wait: to convert (the asked work under way: its task listed)
  await page.waitForTimeout(500);
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: LONG },
  );
  // wait: to convert (what is read next: the table drawn at rest)
  await page.waitForTimeout(1500);
}
const both = async (page: Page) => ({ counted: (await read(page, COUNTED)) / MIB, tables: (await read(page, IN_TABLES)) / MIB });
const f = (n: number) => n.toFixed(1).padStart(7);

const BUILDS: { what: string; build: string; drop: string }[] = [
  { what: "a filter's index (H > 15)", build: 'filter H > 15', drop: 'clear all' },
  { what: "a sort's copy (sort H)", build: 'sort H', drop: 'clear sort' },
  { what: 'a grouping (group class count median(H))', build: 'group class count median(H)', drop: 'close' },
];

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x27.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}
const browser = await chromium.launch();
let failures = 0;
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  console.log('what'.padEnd(44), ' before    built     gain  (tables)  dropped');
  for (const { what, build, drop } of BUILDS) {
    const gains: number[] = [];
    for (let run = 1; run <= 2; run++) {
      const before = await both(page);
      await command(page, build);
      await idle(page);
      const built = await both(page);
      if (drop === 'close') await page.evaluate(() => (document.querySelector('[data-tasks]') as HTMLElement | null)?.blur());
      if (drop === 'close') await command(page, 'undo');
      else await command(page, drop);
      await idle(page);
      const dropped = await both(page);
      const gain = built.counted - before.counted;
      gains.push(gain);
      const back = Math.abs(dropped.counted - before.counted) <= SLACK_MIB;
      if (!back) failures++;
      console.log(`${what} #${run}`.padEnd(44), f(before.counted), f(built.counted), f(gain), `(${f(built.tables - before.tables).trim()})`.padStart(9), f(dropped.counted), back ? '' : ' NOT BACK');
    }
    const same = Math.abs(gains[0]! - gains[1]!) <= SLACK_MIB;
    if (!same) failures++;
    console.log(`  ${same ? 'ok  ' : 'FAIL'} the two builds gain within ${SLACK_MIB} MiB of each other: ${gains.map((gain) => gain.toFixed(1)).join(', ')} MiB`);
  }
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
