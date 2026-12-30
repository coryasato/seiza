// How a view's rows are kept and ordered, today's way beside others: "Show
// all rows" three ways, and a sort as row numbers in its order rather than a
// copy. The measurement their decisions rest on (the notes,
// `docs/research/tycho-memory.md` at the repo root). By hand, on the release
// build, in Chromium, through `?bench`'s bridge, each case in a page of its
// own. It fails on a wrong answer, or an engine that doesn't answer after a
// refusal, its database ended among them; the rest it prints.
//
// "Show all rows" (`--jobs`, all by default but `order`): the rows of the
// groups a grouping keeps, on `asteroids-x3.parquet` (4.7 M rows) and
// `asteroids-x27.parquet` (42 M), by `class` (13 groups) and by `pdes` (1.57
// M), every row kept, and by `first_obs`, some of its days kept and NULL's
// among them; and, only when named, `omb`: `pdes`' again with a filter of the
// view's own, which keeps about one row in thirty. The SQL is the crate's own (`crate/src/group.rs`'s ignored test
// `print_all_rows_cases`, piped in by the recipe, a file at a time), its ways
// (`--ways`):
// - `every`: no condition, what the rest add to (where every row is kept);
// - `exists`: the condition as Tycho writes it, the grouping again in an
//   `EXISTS`;
// - `stored`: a semi join to the grouping's stored table;
// - `keys`: a semi join to a small table of the kept keys, the grouping's
//   table dropped before it's read;
// - `slice`, only when named and never for `index` and `copy`: the view's
//   own index, already built. A range's rows are a semi join to its row
//   numbers; every other job's, those whose number is in it, as the filter's
//   `CASE`.
// Its jobs:
// - `index`: the view's index, as its filter job writes it;
// - `copy`: a sort's copy over it (×3 alone: Tycho sorts no larger file);
// - `number`, `text`: a profile's exact stage of `H` and of `full_name`;
// - `find`: find's count of a term in every column;
// - `range`: a sum over 1,000 rows in the file's middle (`--range` of them),
//   as a selection's summary reads a filtered view's
//   (`FilteredRange::rows_between`);
// - `beside-number`, `beside-text`, `beside-find`: each of those three sent
//   beside a build (three medians by 1.57 M keys, in the background lane).
// Each is sent in the lane the app sends it in: the index and the profile's
// reads in the background, where they take turns with a build there (the
// range's too); the copy and find's count in the foreground, where a build
// waits for them.
//
// A sort as row numbers (`order`): the file's row numbers in `H`'s order, in
// `full_name`'s, and `shuffled` (by a hash of the row's number, a column that
// follows nothing in the file; `--orders`), stored, then pages of it at five
// places, held to each other alone, read by a join to the file's rows between
// the page's first and last (`bounded`, a filter's way, on ×3 alone: it reads
// nearly the whole file), to all of them (`whole`), and by a list of the
// numbers (`listed`), of every column and of six; the same pages of a copy
// beside them on ×3, and of the file in its own order.
//
// Printed for each: the seconds, what DuckDB counted before and at its most
// (every 100 ms), DuckDB's worker's heap before and after (it never shrinks),
// the spill's buffers at their most, and the tab's most.
//
// Usage: just tycho row-ways [url] [--files x3,x27] [--cases class,pdes,first_obs]
//        [--ways exists,stored] [--jobs index,find] [--orders H]
//        [--range 1000] [--at own:2048] [--runs n] [--out file]
// `--at limit:spill`: `limits.ts`'. A case takes 5 to 60 s, so name what's
// asked rather than run it all, one run at a time: another beside it moves
// the times. Needs `just tycho drop-files x3.parquet
// x27.parquet`.

import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';
import { LONG, MIB, answersAfter, counted, heldIn, native, openPage, read, send, words, type Settings, type Side } from './limits-side.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const NAME = 'tycho/all-rows.parquet';
const TIMES: Record<string, number> = { x3: 3, x27: 27 };
const CASES = ['class', 'pdes', 'first_obs', 'omb'];
const WAYS = ['every', 'exists', 'stored', 'keys', 'slice'];
const BESIDE = ['beside-number', 'beside-text', 'beside-find'];
const JOBS = ['index', 'copy', 'number', 'text', 'find', 'range', ...BESIDE, 'order'];
const chosen = (name: string, all: string[], some = all) => {
  const given = flag(name)?.split(',') ?? some;
  const unknown = given.filter((one) => !all.includes(one));
  if (unknown.length) {
    console.error(`--${name} takes ${all.join(', ')}; got ${unknown.join(', ')}`);
    process.exit(2);
  }
  return given;
};
const files = chosen('files', Object.keys(TIMES));
const cases = chosen('cases', CASES, CASES.slice(0, -1));
const ways = chosen('ways', WAYS, WAYS.slice(0, -1));
const jobs = chosen('jobs', JOBS, JOBS.slice(0, -1));
const orders = chosen('orders', ['H', 'full_name', 'shuffled']);
const runs = Number(flag('runs') ?? 1);
const RANGE = Number(flag('range') ?? 1000);
const [limit, spill] = (flag('at') ?? 'own:0').split(':');
const settings: Settings = { limit: limit === 'own' ? null : Number(limit), spill: Number(spill) };
if (Number.isNaN(settings.limit) || Number.isNaN(settings.spill) || !(runs >= 1) || !(RANGE >= 1)) {
  console.error('--at takes limit:spill in MiB (`own` for DuckDB’s limit), --runs and --range a count from 1');
  process.exit(2);
}
const DROP = join(import.meta.dirname, '../data/drop');
const RAW = join(import.meta.dirname, 'results/raw');
mkdirSync(RAW, { recursive: true });
const out = flag('out') ?? join(RAW, `row-ways-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);

interface Printed {
  case: string;
  /** The column it groups by. */
  key: string;
  /** The view's own filter, as SQL. */
  own: string | null;
  /** Its groups of more rows than this are kept. */
  more: number;
  create: string;
  keep: string;
  ways: Record<string, { index: string; reads: Record<string, string> }>;
}
/** The crate's cases, a file's lines after a line naming it. */
const printed = new Map<string, Printed[]>();
for (const line of readFileSync(0, 'utf8').split('\n').filter((line) => line.startsWith('{'))) {
  const parsed = JSON.parse(line) as Printed | { cases: number } | { file: string };
  if ('file' in parsed) printed.set(parsed.file, []);
  else if ('create' in parsed) [...printed.values()].at(-1)!.push(parsed);
  else if ([...printed.values()].at(-1)!.length !== parsed.cases) throw new Error('the crate printed fewer cases than it said');
}
if (files.some((file) => printed.get(file)?.length !== CASES.length)) {
  console.error("the crate's cases aren't all here: run it as `just tycho row-ways`");
  process.exit(1);
}

const ROW = '__seiza_row';
const COLUMNS = ['spkid', 'full_name', 'pdes', 'name', 'neo', 'pha', 'class', 'H', 'diameter', 'albedo', 'a', 'e', 'i', 'q', 'per_y', 'first_obs', 'last_obs', 'n_obs_used'];
const quoted = (name: string) => `"${name}"`;
/** The rows an index's `CREATE` keeps, as one relation. */
function keptOf(index: string): string {
  const kept = index.match(/^CREATE TABLE \S+ AS SELECT __seiza_row FROM \(([\s\S]*)\) ORDER BY __seiza_row$/)?.[1];
  if (!kept) throw new Error("couldn't read an index's rows out of its SQL");
  return kept;
}
/** Find's count over `rows` (`view_rows.rs`, `find_count_sql`), its sum
 *  nested as the crate's is. */
const findSql = (rows: string) => {
  const flags = COLUMNS.map((name) => `(coalesce(contains(lower(CAST(${quoted(name)} AS VARCHAR)), lower('2001')), false))::INT`);
  const half = flags.length / 2;
  return `SELECT coalesce(sum((${flags.slice(0, half).join(' + ')}) + (${flags.slice(half).join(' + ')})), 0)::BIGINT AS matches FROM (SELECT ${ROW} AS __seiza_at, * FROM (${rows}))`;
};
/** `--range` rows of `file`, about its middle. */
const rangeOf = (file: string) => {
  const from = Math.max(0, Math.floor((TIMES[file]! * 1_567_523 - RANGE) / 2));
  return `file_row_number >= ${from} AND file_row_number < ${from + RANGE}`;
};
/** The range's sum over `kept`, whose one numbered scan reads those rows. */
const rangeSql = (kept: string, file: string) => {
  const scan = `FROM read_parquet('${NAME}', file_row_number = true)`;
  if (kept.split(scan).length !== 2) throw new Error("couldn't find where the rows are numbered");
  return `SELECT count(*) AS n, sum(spkid) AS s FROM (${kept.replace(scan, `${scan} WHERE ${rangeOf(file)}`)})`;
};
/** The same sum, its rows those the view's index (`tycho_view.made`) has. */
const sliceSql = (file: string) =>
  `SELECT count(*) AS n, sum(spkid) AS s FROM (SELECT file_row_number AS ${ROW}, spkid FROM read_parquet('${NAME}', file_row_number = true) WHERE ${rangeOf(file)}) WHERE ${ROW} IN (SELECT ${ROW} FROM tycho_view.made WHERE ${rangeOf(file).replaceAll('file_row_number', ROW)})`;
/** What's compared of a job's answer: never the mean, whose last digits
 *  follow the order its rows are added in. */
const answerOf = (job: string, sql: string) => {
  const columns = job === 'number' ? 'n, present, nonfinite, lo, hi, median, distinct_values, lo_at, hi_at' : '*';
  return `(SELECT count(*) || ' ' || sum(hash(t)) FROM (SELECT ${columns} FROM (${sql})) t)`;
};
/** What's compared of a table of row numbers and more. */
const digestOf = (table: string) => `(SELECT count(*) || ' ' || sum(hash(t)) || ' ' || sum(${ROW}) FROM ${table} t)`;

const truths = new Map<string, string>();
/** What `job` must answer: native DuckDB's over the rows whose key's count,
 *  read by a window, is over the case's line, none of the ways' SQL. */
async function truthOf(file: string, test: Printed, job: string): Promise<string> {
  const key = `${file} ${test.case} ${job}`;
  const known = truths.get(key);
  if (known) return known;
  const path = `read_parquet('${join(DROP, `asteroids-${file}.parquet`)}', file_row_number = true)`;
  const wanted = job === 'range' ? ['spkid'] : job === 'number' ? ['H'] : job === 'text' ? ['full_name'] : job === 'index' ? [] : COLUMNS;
  // The read it's taken from keeps the view's own filter.
  const filtered = test.own?.match(/"(\w+)"/)?.[1];
  if (filtered && (job === 'number' || job === 'text')) wanted.push(filtered);
  const columns = [`file_row_number AS ${ROW}`, ...wanted.map(quoted)].join(', ');
  // Where the case keeps every row there's nothing to pick.
  const every = Number(await native(`SELECT min(n) FROM (SELECT count(*) AS n FROM ${path} GROUP BY ${quoted(test.key)})`)) > test.more;
  const own = test.own ? ` WHERE ${test.own}` : '';
  const rows = every ? `SELECT ${columns} FROM ${path}${own}` : `SELECT ${[ROW, ...wanted.map(quoted)].join(', ')} FROM (SELECT ${columns}, count(*) OVER (PARTITION BY ${quoted(test.key)}) AS __n, ${test.own ?? 'true'} AS __own FROM ${path}) WHERE __n > ${test.more} AND __own`;
  let sql: string;
  if (job === 'index' || job === 'copy') sql = `SELECT ${digestOf(`(${rows})`)}`;
  else if (job === 'range') sql = `SELECT ${answerOf(job, `SELECT count(*) AS n, sum(spkid) AS s FROM (${rows}) WHERE ${rangeOf(file).replaceAll('file_row_number', ROW)}`)}`;
  else if (job === 'find') sql = `SELECT ${answerOf(job, findSql(rows))}`;
  else {
    const read = test.ways.every!.reads[job]!;
    const from = `read_parquet('${NAME}')`;
    if (read.split(from).length !== 2) throw new Error("couldn't find where a read names its file");
    sql = `SELECT ${answerOf(job, read.replace(from, `(${rows})`))}`;
  }
  const truth = await native(sql);
  truths.set(key, truth);
  return truth;
}

let failures = 0;
function report(ok: boolean, label: string, text: string, line: Record<string, unknown>): void {
  if (!ok) failures += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${label.padEnd(36)} ${text}`);
  appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), label, settings, ok, ...line })}\n`);
}
const must = async (page: Page, sql: string, background = false) => {
  const refused = await send(page, sql, background, LONG);
  if (refused) throw new Error(`${sql.slice(0, 60)}…: ${words(refused)}`);
};

interface Watched {
  peak: number;
  tab: number;
  /** Readings DuckDB answered. */
  readings: number;
}
/** `work`, with DuckDB's count and the tab's memory read as it runs. */
async function watched<T>(side: Side, work: () => Promise<T>): Promise<[T, Watched]> {
  let running = true;
  const seen: Watched = { peak: 0, tab: 0, readings: 0 };
  const every = async (ms: number, look: () => Promise<void>) => {
    while (running) {
      await look();
      // wait: poll
      await new Promise((done) => setTimeout(done, ms));
    }
  };
  const watch = Promise.all([
    every(100, async () => {
      const now = await counted(side.page).catch(() => null);
      if (now !== null) [seen.peak, seen.readings] = [Math.max(seen.peak, now), seen.readings + 1];
    }),
    every(250, async () => {
      seen.tab = Math.max(seen.tab, (await side.footprint().catch(() => null)) ?? 0);
    }),
  ]);
  try {
    return [await work(), seen];
  } finally {
    running = false;
    await watch;
  }
}

/** Three medians by every `pdes`: a build that's admitted on ×27. */
const BUILD = `CREATE TABLE tycho_view.built AS SELECT pdes, count(*) AS n, median(H) AS h, median(a) AS a, median(e) AS e FROM read_parquet('${NAME}') GROUP BY pdes ORDER BY n DESC, pdes NULLS LAST`;

async function runWay(browser: Browser, file: string, test: Printed, way: string, job: string): Promise<void> {
  const label = `${file} ${test.case} ${way} ${job}`;
  const side = await openPage(browser, url, settings, join(DROP, `asteroids-${file}.parquet`), NAME);
  const { page, worker } = side;
  try {
    // The index a `slice` reads is today's.
    const { index } = test.ways[way === 'slice' ? 'exists' : way]!;
    const { reads } = test.ways[way]!;
    const made: Record<string, number> = {};
    const make = async (name: string, sql: string) => {
      const [before, started] = [await counted(page), performance.now()];
      await must(page, sql, true);
      await must(page, 'CHECKPOINT tycho_view', true);
      made[`${name}Seconds`] = (performance.now() - started) / 1000;
      made[`${name}Mib`] = (await counted(page)) - before;
    };
    if (way === 'stored' || way === 'keys') await make('grouping', test.create);
    if (way === 'keys') {
      await make('keys', test.keep);
      await must(page, 'DROP TABLE tycho_view.grouping');
      await must(page, 'CHECKPOINT tycho_view');
    }
    if (way === 'slice') await make('index', index.replace(/^CREATE TABLE \S+/, 'CREATE TABLE tycho_view.made'));
    const beside = job.startsWith('beside-');
    const what = job.replace('beside-', '');
    // The lane the app sends each in: "Show all rows"' index and a profile's
    // reads in the background, a sort's copy and find's count ahead of it.
    const background = what !== 'copy' && what !== 'find';
    const kept = keptOf(test.ways[way]!.index);
    const query = what === 'find' ? findSql(kept) : what === 'range' ? (way === 'slice' ? sliceSql(file) : rangeSql(kept, file)) : reads[what];
    const [before, heapBefore] = [await counted(page), (await heldIn(worker)).heap / MIB];
    let refused: string | null = null;
    let buildRefused: string | null = null;
    let answer = '';
    let seconds = 0;
    const [, seen] = await watched(side, async () => {
      // Its failure is caught as it's sent: it may come before the read's.
      const build = beside ? send(page, BUILD, true, LONG).catch((error: Error) => error.message) : null;
      // wait: fixed, the build under way before the read is sent
      if (build) await new Promise((done) => setTimeout(done, 1000));
      const started = performance.now();
      if (what === 'index' || what === 'copy') {
        const table = what === 'index' ? index.replace(/^CREATE TABLE \S+/, 'CREATE TABLE tycho_view.made') : `CREATE TABLE tycho_view.made AS SELECT * FROM (${kept}) ORDER BY "H" NULLS LAST, ${ROW}`;
        refused = await send(page, table, background, LONG);
        seconds = (performance.now() - started) / 1000;
        refused ??= await send(page, 'CHECKPOINT tycho_view', background, LONG);
      } else {
        answer = await read(page, answerOf(what, query!), background, LONG).catch((error: Error) => {
          refused = error.message;
          return '';
        });
        seconds = (performance.now() - started) / 1000;
      }
      if (build) buildRefused = await build;
    });
    const holds = await heldIn(worker);
    let said = 'refused';
    let ok = true;
    if (refused || buildRefused) {
      const after = await answersAfter(page, 'tycho_view');
      ok = after.ok;
      said = `refused; after: ${after.said}`;
    }
    if (ok && !refused) {
      if (what === 'index' || what === 'copy') answer = await read(page, digestOf('tycho_view.made'), false, LONG);
      const truth = await truthOf(file, test, what).catch((error: Error) => `none: ${words(error.message)}`);
      ok = answer === truth;
      said = ok ? 'right' : `WRONG (${answer}, native ${truth})`;
    }
    const after = await counted(page).catch(() => NaN);
    const heap = holds.heap / MIB;
    report(
      ok,
      label,
      `${said} in ${seconds.toFixed(1)} s; counted ${before.toFixed(0)} → ${seen.peak.toFixed(0)} (+${(seen.peak - before).toFixed(0)}), ${after.toFixed(0)} after; heap ${heapBefore.toFixed(0)} → ${heap.toFixed(0)}, spill ${(holds.mostBuffers / MIB).toFixed(0)}, tab ${seen.tab.toFixed(0)}; ${seen.readings} readings` +
        (Object.keys(made).length ? `; made ${Object.entries(made).map(([name, value]) => `${name} ${value.toFixed(1)}`).join(', ')}` : '') +
        (refused ? `\n        refused: ${words(refused)}` : '') +
        (beside ? `\n        the build beside it: ${buildRefused ? `refused: ${words(buildRefused)}` : 'stored'}` : ''),
      { file, case: test.case, way, job, said, seconds, before, after, ...seen, heapBefore, heap, spill: holds.mostBuffers / MIB, made, refused, buildRefused },
    );
  } finally {
    await page.context().close();
  }
}

const PAGE = 1024;
/** Six columns, about what a window shows. */
const SHOWN = ['full_name', 'class', 'H', 'a', 'e', 'first_obs'];
async function order(browser: Browser, file: string, column: string): Promise<void> {
  const side = await openPage(browser, url, settings, join(DROP, `asteroids-${file}.parquet`), NAME);
  const { page, worker } = side;
  const from = `read_parquet('${NAME}', file_row_number = true)`;
  const by = column === 'shuffled' ? `hash(${ROW})` : quoted(column);
  const numbered = (columns: string[] | null) => `SELECT file_row_number AS ${ROW}, ${columns ? columns.map(quoted).join(', ') : '* EXCLUDE (file_row_number)'} FROM ${from}`;
  try {
    const timed = async (sql: string) => {
      const before = await counted(page);
      const [[refused, seconds], seen] = await watched(side, async () => {
        const started = performance.now();
        const refused = await send(page, sql, false, LONG);
        const seconds = (performance.now() - started) / 1000;
        return [refused ?? (await send(page, 'CHECKPOINT tycho_view', false, LONG)), seconds] as const;
      });
      const [heap, kept] = [(await heldIn(worker)).heap / MIB, (await counted(page).catch(() => NaN)) - before];
      return { refused, seconds, before, ...seen, heap, kept, after: refused ? await answersAfter(page, 'tycho_view') : null };
    };
    const saidOf = (made: Awaited<ReturnType<typeof timed>>) => `${made.refused ? `refused (${words(made.refused)}; after: ${made.after!.said})` : 'stored'} in ${made.seconds.toFixed(1)} s, counted ${made.before.toFixed(0)} → ${made.peak.toFixed(0)}, keeps ${made.kept.toFixed(0)}, heap ${made.heap.toFixed(0)}`;
    const ordered = await timed(`CREATE TABLE tycho_view.ordered AS SELECT ${ROW} FROM (${numbered(null)}) ORDER BY ${by} NULLS LAST, ${ROW}`);
    report(ordered.after?.ok ?? true, `${file} order ${column}`, saidOf(ordered), { file, column, job: 'order', ordered });
    if (ordered.refused) return;
    const rows = Number(await read(page, '(SELECT count(*) FROM tycho_view.ordered)'));
    let copied = false;
    if (file === 'x3') {
      const copy = await timed(`CREATE TABLE tycho_view.copied AS SELECT * FROM (${numbered(null)}) ORDER BY ${by} NULLS LAST, ${ROW}`);
      report(copy.after?.ok ?? true, `${file} copy ${column}`, saidOf(copy), { file, column, job: 'order-copy', copy });
      copied = !copy.refused;
      if (copy.after && !copy.after.ok) return;
    }
    const places = [0, 0.25, 0.5, 0.75, 1].map((share) => Math.floor((rows - PAGE) * share));
    const slice = (at: number) => `(SELECT ${ROW}, rowid AS __seiza_at FROM tycho_view.ordered WHERE rowid >= ${at} AND rowid < ${at + PAGE})`;
    const joined = (at: number, source: string) => `SELECT i.__seiza_at, s.* FROM ${slice(at)} i JOIN (${source}) s ON s.${ROW} = i.${ROW}`;
    const PAGES: Record<string, (at: number, columns: string[] | null) => Promise<string>> = {
      file: async (at, columns) => `${numbered(columns)} WHERE file_row_number >= ${at} AND file_row_number < ${at + PAGE}`,
      ...(file === 'x3' && { bounded: async (at: number, columns: string[] | null) => {
        const [lo, hi] = (await read(page, `(SELECT min(${ROW}) || ' ' || max(${ROW}) FROM ${slice(at)})`)).split(' ');
        return joined(at, `${numbered(columns)} WHERE file_row_number >= ${lo} AND file_row_number <= ${hi}`);
      } }),
      whole: async (at, columns) => joined(at, numbered(columns)),
      listed: async (at, columns) => {
        const list = await read(page, `(SELECT string_agg(${ROW}::VARCHAR, ', ' ORDER BY __seiza_at) FROM ${slice(at)})`);
        return joined(at, `${numbered(columns)} WHERE file_row_number IN (${list})`);
      },
      ...(copied && { copy: async (at: number, columns: string[] | null) => `SELECT rowid AS __seiza_at, ${ROW}, ${columns ? columns.map(quoted).join(', ') : `* EXCLUDE (${ROW})`} FROM tycho_view.copied WHERE rowid >= ${at} AND rowid < ${at + PAGE}` }),
    };
    for (const [columnsName, columns] of [['every column', null], ['six columns', SHOWN]] as const) {
      const first = new Map<number, string>();
      for (const [way, write] of Object.entries(PAGES)) {
        const times: number[] = [];
        let wrong = null as string | null;
        let refused = null as string | null;
        const before = await counted(page);
        const [, seen] = await watched(side, async () => {
          for (const at of places) {
            const started = performance.now();
            const sql = await write(at, columns);
            const answer = await read(page, `(SELECT count(*) || ' ' || sum(hash(t)) FROM (${sql}) t)`, false, LONG).catch((error: Error) => {
              refused ??= words(error.message);
              return null;
            });
            times.push(performance.now() - started);
            if (answer === null) continue;
            if (!answer.startsWith(`${PAGE} `)) wrong ??= `row ${at}: ${answer}`;
            else if (way !== 'file') {
              // Held to the first way that read the place whole.
              if (!first.has(at)) first.set(at, answer);
              if (answer !== first.get(at)) wrong ??= `row ${at}: ${answer}, not ${first.get(at)}`;
            }
          }
        });
        report(!wrong, `${file} page ${column} ${way}, ${columnsName}`, `${times.map((ms) => ms.toFixed(0)).join(', ')} ms; counted +${(seen.peak - before).toFixed(0)}, heap ${((await heldIn(worker)).heap / MIB).toFixed(0)}${wrong ? `; WRONG: ${wrong}` : ''}${refused ? `; refused: ${refused}` : ''}`, { file, column, job: 'order-page', way, columns: columnsName, times, wrong, refused, before, peak: seen.peak });
      }
    }
  } finally {
    await page.context().close();
  }
}

console.log(`into ${out}`);
const browser = await chromium.launch();
const guarded = (label: string, run: () => Promise<void>) => run().catch((error: unknown) => report(false, label, `the run itself failed: ${words(error instanceof Error ? error.message : String(error))}`, { failed: String(error) }));
try {
  for (const file of files) {
    for (const test of printed.get(file)!.filter((test) => cases.includes(test.case))) {
      for (const job of jobs) {
        // What the header says each is read on.
        if (job === 'order' || (job === 'copy' && file !== 'x3')) continue;
        if (test.case === 'first_obs' && !(job === 'index' || (file === 'x3' && !job.startsWith('beside-')))) continue;
        // With no condition its rows are the case's only where all are kept.
        for (const way of ways.filter((way) => (way !== 'every' || test.more === 1) && (way !== 'slice' || (job !== 'index' && job !== 'copy')))) for (let run = 0; run < runs; run++) await guarded(`${file} ${test.case} ${way} ${job}`, () => runWay(browser, file, test, way, job));
      }
    }
    if (jobs.includes('order')) for (const column of orders) await guarded(`${file} order ${column}`, () => order(browser, file, column));
  }
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} case(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
