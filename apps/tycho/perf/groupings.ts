// A grouping's memory: where a grouping runs out of DuckDB's memory, by its
// groups, its summaries, its keys' width, and the memory already held. The
// measurement a grouping's warning was decided from (the plan and its runs:
// docs/milestones.md, "When DuckDB runs out", the warning's measurement). By hand, in Chromium,
// on `data/drop/groupings.parquet` (`just tycho drop-files groupings`). It
// judges nothing: it prints each run's outcome and peak, and the verdict is
// read from them.
//
// Its cases are the crate's own SQL, one JSON line each on stdin, printed by
// `crate/src/group.rs`'s ignored test `print_grouping_cases`: a grouping of
// every row, stored as the workbench stores one (`CREATE TABLE … AS`, in the
// background lane), for each level of groups (1 to 30 million), keys (`int`,
// `t16`, `t64`, `int+t16`), and summaries (`count` alone, `sum-avg`,
// `median`, `distinct`, `each`). `just tycho groupings` pipes them here.
//
// Each run below the UI, in a fresh page (a fresh engine), through `?bench`'s
// `__tychoBridge`, with no file opened in the app: the file registered from
// disk; the memory held, if any, stored first in `tycho_view` (random
// doubles, 64 MiB at a time until DuckDB counts that much more); then the
// grouping, DuckDB's counted memory (the engine's `MEMORY_SQL`) read every
// `--every` ms (250 by default) until it answers. Its outcome is one of:
// - `stored`: every group there and every row counted (`stored_rows_sql`);
// - `short`: stored, with fewer groups or rows (said, never retried away);
// - `oom`: DuckDB's "Out of Memory Error", the engine checked up after;
// - `stopped`: DuckDB's worker stopped (`EngineStopped`);
// - `hung`: no answer in 10 minutes (a wedged worker sends no error);
// - `error`: anything else, named.
// After `oom` and `error` the engine is read once more: one that no longer
// answers is said with the outcome.
//
// Each run is printed as it ends and appended to a JSON Lines file in the
// gitignored `perf/results/raw/` (`--out` names another).
//
// The cases: `--pass 1` (groups × summaries, the BIGINT key, nothing held),
// `--pass 2` (the other keys at `count` and `median`, nothing held), or
// any of `--groups 1,2,…`, `--keys int,t16,…`, `--summaries count,…`, and
// `--held 0,768,1400` (MiB) to choose; each is all of its levels (held:
// 0) where not given. `--runs n` runs each case n times (1 by default).
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: just tycho groupings [url] [--pass 1|2] [--groups …] [--keys …]
//        [--summaries …] [--held …] [--runs n] [--every ms] [--out file]

import { appendFileSync, existsSync, mkdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const FILE = 'drop/groupings.parquet';
const PATH = join(import.meta.dirname, '../data', FILE);
/** The name the file is registered under: `just tycho groupings` gives the
 *  printing test the same, and each case's SQL is checked to read it. */
const NAME = 'tycho/groupings.parquet';
const LONG = 600_000;
const MIB = 1 << 20;
const HELD_STEP_ROWS = (64 * MIB) / 8;
const every = Number(flag('every') ?? 250);
const runs = Number(flag('runs') ?? 1);
// A reading sent with no pause would hold the grouping's background lane
// back (it runs only while no foreground query is in DuckDB).
if (!Number.isInteger(every) || every < 50 || !Number.isInteger(runs) || runs < 1) {
  console.error(`--every takes whole ms from 50, --runs a count from 1; got ${flag('every') ?? 250} and ${flag('runs') ?? 1}`);
  process.exit(2);
}
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `groupings-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();

interface Printed {
  groups: number;
  keys: string;
  summaries: string;
  create: string;
  stored: string;
}
type Bridge = {
  registerFile(name: string, source: File | string): Promise<unknown>;
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
};
type CheckGlobal = { __tychoBridge?: Bridge; __checkInput?: HTMLInputElement };

// The cases, from the test's lines.
const lines = readFileSync(0, 'utf8')
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as Printed | { cases: number });
const last = lines.at(-1);
const printed = lines.filter((line): line is Printed => 'create' in line);
if (!last || !('cases' in last) || last.cases !== printed.length) {
  console.log(`FAIL  the test printed ${printed.length} cases and ${last && 'cases' in last ? `said ${last.cases}` : 'no count'}: it stopped partway (run \`just tycho groupings\`)`);
  process.exit(1);
}
if (printed.some((line) => !line.create.includes(`read_parquet('${NAME}')`))) {
  console.log(`FAIL  the cases don't read ${NAME}: \`just tycho groupings\` names it for the test`);
  process.exit(1);
}
const manifest = (JSON.parse(readFileSync(join(import.meta.dirname, '../data/MANIFEST.json'), 'utf8')) as Record<string, { rows: number; bytes: number }>)[FILE];
if (!existsSync(PATH) || !manifest || statSync(PATH).size !== manifest.bytes) {
  console.log(`FAIL  ${FILE} is missing or isn't the one MANIFEST.json records: \`just tycho drop-files groupings\``);
  process.exit(1);
}
const ROWS = manifest.rows;

const pass = flag('pass');
const PRESETS: Record<string, { groups?: string[]; keys: string[]; summaries?: string[] }> = {
  '1': { keys: ['int'] },
  '2': { keys: ['t16', 't64', 'int+t16'], summaries: ['count', 'median'] },
};
if (pass !== undefined && !(pass in PRESETS)) {
  console.error(`--pass takes 1 or 2; got ${pass}`);
  process.exit(2);
}
const preset = pass ? PRESETS[pass] : undefined;
const groups = list('groups') ?? preset?.groups;
const keys = list('keys') ?? preset?.keys;
const summaries = list('summaries') ?? preset?.summaries;
const held = (list('held') ?? ['0']).map(Number);
const cases = printed.filter(
  (line) => (!groups || groups.includes(String(line.groups))) && (!keys || keys.includes(line.keys)) && (!summaries || summaries.includes(line.summaries)),
);
if (cases.length === 0 || held.some((mib) => !(mib >= 0))) {
  console.error('no case matches the flags');
  process.exit(2);
}

let nextId = 980_000;
/** `sql`'s rejection's name and message, or null when it answers. */
const send = (page: Page, sql: string, background = false): Promise<{ name: string; message: string } | null> =>
  page.evaluate(
    ([sql, id, background]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: background as boolean }).then(
        () => null,
        (error: unknown) => (error instanceof Error ? { name: error.name, message: error.message } : { name: 'Error', message: String(error) }),
      ),
    [sql, nextId++, background] as const,
  );
/** The one value `sql` selects, as text, split at spaces: read out of an
 *  `error()` DuckDB raises with it (nothing here decodes Arrow). */
async function read(page: Page, sql: string): Promise<string[]> {
  const failed = await send(page, `SELECT error('groupings-read:' || coalesce((${sql})::VARCHAR, '') || ':groupings-end')`);
  const values = failed?.message.match(/groupings-read:([\s\S]*?):groupings-end/)?.[1];
  if (values === undefined) throw new Error(`couldn't read: ${failed?.message ?? 'it answered'}`);
  return values.split(' ');
}
const counted = async (page: Page) => Number((await read(page, `SELECT ${COUNTED}`))[0]) / MIB;

interface Run {
  groups: number;
  keys: string;
  summaries: string;
  held: number;
  run: number;
  outcome: 'stored' | 'short' | 'oom' | 'stopped' | 'hung' | 'error';
  /** The rejection's first line, or a short store's counts. */
  detail: string | null;
  /** DuckDB's counted memory in MiB: before the grouping (with what's
   *  held), its peak while it ran, and after. */
  before: number;
  peak: number;
  after: number | null;
  /** What the held table added, in MiB. */
  heldCounted: number;
  readings: number;
  seconds: number;
}

async function runCase(browser: Browser, test: Printed, heldMib: number, run: number): Promise<Run> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  try {
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, LONG);
    // The file from disk, as a visitor's: a `File` the page reads in place.
    await page.evaluate(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      (globalThis as CheckGlobal).__checkInput = input;
    });
    const input = await page.evaluateHandle(() => (globalThis as CheckGlobal).__checkInput!);
    await input.asElement()!.setInputFiles(PATH);
    await page.evaluate((name) => {
      const g = globalThis as CheckGlobal;
      return g.__tychoBridge!.registerFile(name, g.__checkInput!.files![0]!);
    }, NAME);
    const empty = await counted(page);
    if (heldMib > 0) {
      const made = await send(page, 'CREATE TABLE tycho_view.held (r DOUBLE)');
      if (made) throw new Error(`the held table: ${made.message}`);
      while ((await counted(page)) - empty < heldMib) {
        const added = await send(page, `INSERT INTO tycho_view.held SELECT random() FROM range(${HELD_STEP_ROWS})`);
        if (added) throw new Error(`holding ${heldMib} MiB: ${added.message.split('\n')[0]}`);
      }
    }
    const before = await counted(page);
    const readings: number[] = [];
    let polling = true;
    const poller = (async () => {
      while (polling) {
        const sent = Date.now();
        const reading = await counted(page).catch(() => null);
        if (reading !== null) readings.push(reading);
        const wait = every - (Date.now() - sent);
        // wait: poll
        if (wait > 0) await new Promise((done) => setTimeout(done, wait));
      }
    })();
    const start = Date.now();
    const HUNG = Symbol('hung');
    let deadline: ReturnType<typeof setTimeout> | undefined;
    const failed = await Promise.race([
      send(page, test.create, true),
      // wait: deadline
      new Promise<typeof HUNG>((done) => (deadline = setTimeout(() => done(HUNG), LONG))),
    ]);
    clearTimeout(deadline);
    const seconds = (Date.now() - start) / 1000;
    polling = false;
    // A wedged worker answers no reading either: the context's close ends
    // the one in flight, and the loop with it.
    if (failed !== HUNG) await poller;
    let outcome: Run['outcome'];
    let detail: string | null = null;
    if (failed === HUNG) {
      outcome = 'hung';
      detail = `no answer in ${LONG / 1000} s`;
    } else if (failed === null) {
      const [stored, n] = (await read(page, `SELECT groups || ' ' || n FROM (${test.stored})`)).map(Number);
      const whole = stored === test.groups * 1_000_000 && n === ROWS;
      outcome = whole ? 'stored' : 'short';
      if (!whole) detail = `${stored} groups of ${test.groups * 1_000_000}, ${n} rows of ${ROWS}`;
    } else {
      detail = failed.message.split('\n')[0]!.slice(0, 200);
      outcome = failed.name === 'EngineStopped' ? 'stopped' : /Out of Memory Error/.test(failed.message) ? 'oom' : 'error';
    }
    // After an error the engine is checked up: one that no longer answers
    // is said with it. A hung one isn't asked again (the reading would wait
    // behind the grouping).
    const after = outcome === 'stopped' || outcome === 'hung' ? null : await counted(page).catch(() => null);
    if ((outcome === 'oom' || outcome === 'error') && after === null) detail = `${detail}; the engine didn't answer after`;
    return {
      groups: test.groups,
      keys: test.keys,
      summaries: test.summaries,
      held: heldMib,
      run,
      outcome,
      detail,
      before,
      peak: Math.max(before, ...readings),
      after,
      heldCounted: before - empty,
      readings: readings.length,
      seconds,
    };
  } finally {
    await context.close();
  }
}

const f = (n: number | null) => (n === null ? '–' : n.toFixed(0)).padStart(6);
const label = (test: Printed, heldMib: number) => `${test.groups}M ${test.keys} ${test.summaries} held ${heldMib}`;
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const browser = await chromium.launch();
const outcomes = new Map<string, string[]>();
try {
  console.log(`${cases.length * held.length} cases × ${runs} runs, into ${out}`);
  console.log(`${'case'.padEnd(34)} run outcome   before   peak  after   held  secs   n  detail`);
  for (const heldMib of held) {
    for (const test of cases) {
      for (let run = 1; run <= runs; run++) {
        const result = await runCase(browser, test, heldMib, run).catch(
          (error: unknown) => `the run itself failed: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`,
        );
        const name = label(test, heldMib);
        if (typeof result === 'string') {
          console.log(`${name.padEnd(34)} ${String(run).padStart(3)} FAIL  ${result}`);
          outcomes.set(name, [...(outcomes.get(name) ?? []), 'failed']);
          continue;
        }
        appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), url: url.href, ...result })}\n`);
        outcomes.set(name, [...(outcomes.get(name) ?? []), result.outcome]);
        console.log(
          `${name.padEnd(34)} ${String(run).padStart(3)} ${result.outcome.padEnd(8)} ${f(result.before)} ${f(result.peak)} ${f(result.after)} ${f(result.heldCounted)} ${result.seconds.toFixed(1).padStart(5)} ${String(result.readings).padStart(3)}  ${result.detail ?? ''}`,
        );
      }
    }
  }
} finally {
  await browser.close();
}
// Each case's outcomes, and whether its runs agreed.
console.log('\noutcomes:');
for (const [name, seen] of outcomes) console.log(`${name.padEnd(34)} ${seen.join(', ')}${new Set(seen).size > 1 ? '  (runs differ)' : ''}`);
process.exit([...outcomes.values()].flat().includes('failed') ? 1 : 0);
