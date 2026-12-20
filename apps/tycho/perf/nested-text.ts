// A nested value's way to its cell's text, each tried and priced below the
// app: the page sent with its nested columns as DuckDB types them (what a
// reader that learned the types would decode, and what today's reader
// skips), as DuckDB's own text, as JSON text, as that text cut, and read
// from tables that stored the nested keys as JSON text; on a JSON Lines
// file read into a table and on a Parquet file of the same values. The
// measurement a nested value's text is decided from (the notes,
// `docs/research/tycho-jsonl.md` at the repo root). By hand, on the release build, through `?bench`'s bridge. It
// judges nothing: it prints each figure, and the verdict is read from them.
//
// The JSON functions are the JSON extension's: `json-extension.ts` loads it
// before the lock without touching the app. The files are `data/drop/`'s
// (`just tycho nested-files`): `nested-wide` (101 columns, ten nested) and
// `embeddings` (an id, a label, a list of 768 floats).
//
// Its passes (`--only`, all by default):
// - `texts`: each hand-written nested case (`data/fixtures-src/jsonl/nested-*.jsonl`
//   and the Parquet file written from it): every nested value's text five
//   ways (the JSON Lines file typed, as DuckDB's text and as JSON; its keys
//   stored as JSON; the Parquet file, as DuckDB's text and as JSON), and
//   where two sources of one value write different text.
// - `read`: on each of `--files`, in each of `--browsers`: the JSON Lines
//   file sniffed and read whole into a table twice (typed, and its nested
//   keys as JSON), each one's time and DuckDB's counted memory; then a page
//   of 1,024 rows read from the Parquet file and from each table in each
//   form (its time, the median of five pages, and the answer's bytes); one
//   row read whole; and what reads a whole column of the text (a filter
//   over it, its distinct values).
// - `fling`: in Chromium, the app as it stands opening each Parquet file as
//   a visitor's: the nested columns typed (today: each cell its type's
//   name), already text and whole, and already text and cut at 200
//   characters: the time to its first rows, then a fling from top to
//   bottom, the work of each frame that drew (`workRecorder`) and the app's
//   own memory after it.
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/nested-text.ts [url] [--only texts,read,fling]
//        [--files wide,embeddings] [--browsers chromium,firefox,webkit] [--port n] [--out file]
// `url` is the release build's (`just tycho preview`, the default).

import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark, workRecorder, workBetween } from '../../../shared-web/perf/harness.ts';
import { ensureExtension, loadBeforeLock, startProxy, type CheckGlobal, type Proxy } from './json-extension.ts';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const CASES_DIR = join(DATA, 'fixtures-src/jsonl');
const RAW = join(import.meta.dirname, 'results/raw');
const TIMEOUT = 120_000;
const MIB = 1 << 20;
const PAGE_ROWS = 1024;
const PORT = Number(flag('port') ?? 4392);
const passes = list('only') ?? ['texts', 'read', 'fling'];
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const out = flag('out') ?? join(RAW, `nested-text-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();

interface Dataset {
  name: string;
  rows: number;
  /** The column a filter and a grouping read as text. */
  probe: string;
  /** Text the filter looks for in it. */
  needle: string;
}
const DATASETS: Record<string, Dataset> = {
  wide: { name: 'nested-wide', rows: 50_000, probe: 'messages', needle: 'bravo' },
  embeddings: { name: 'embeddings', rows: 20_000, probe: 'embedding', needle: '0.8414' },
};
const datasets = (list('files') ?? ['wide', 'embeddings']).map((name) => {
  const dataset = DATASETS[name];
  if (!dataset) throw new Error(`no file named ${name}`);
  return dataset;
});

let nextId = 970_000;
interface Sent {
  ms: number;
  bytes: number;
  error: string | null;
}
const send = (page: Page, sql: string): Promise<Sent> =>
  page.evaluate(
    ([sql, id]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        (answer) => ({ ms: performance.now() - start, bytes: answer.byteLength, error: null }),
        (error: unknown) => ({ ms: performance.now() - start, bytes: 0, error: error instanceof Error ? error.message : String(error) }),
      );
    },
    [sql, nextId++] as const,
  );
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow); else the query's own error. */
async function read(page: Page, sql: string): Promise<string> {
  const { error } = await send(page, `SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
  const value = error?.match(/read-value:([\s\S]*?):read-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${(error ?? 'it answered').split('\n')[0]!.slice(0, 300)}`);
  return value;
}
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
const counted = async (page: Page) => Number(await read(page, `SELECT ${COUNTED}`)) / MIB;
const NESTED = /^(STRUCT|MAP|UNION)\(|\[\d*\]$/;
interface Column {
  name: string;
  type: string;
}
async function describe(page: Page, from: string): Promise<Column[]> {
  const answer = await read(page, `SELECT array_to_string(list(column_name || chr(29) || column_type), chr(30)) FROM (DESCRIBE SELECT * FROM ${from})`);
  return answer.split('\u001e').map((pair) => {
    const [name, type] = pair.split('\u001d');
    return { name: name!, type: type! };
  });
}
const fixed = (columns: Column[]) => `columns = {${columns.map((c) => `${literal(c.name)}: ${literal(c.type)}`).join(', ')}}`;
const asJson = (columns: Column[]) => columns.map((c) => (NESTED.test(c.type) ? { ...c, type: 'JSON' } : c));

async function fresh(browser: Browser, proxy: Proxy): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(loadBeforeLock);
  const page = await context.newPage();
  const url = new URL(proxy.url);
  url.searchParams.set('bench', '');
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  return { context, page };
}
/** Registers the file at `path` under `name`, handed to the page as a
 *  visitor's file is (an input of the script's own): no byte crosses here. */
async function registerPath(page: Page, path: string, name: string): Promise<void> {
  await page.evaluate(() => {
    if (document.getElementById('bench-file')) return;
    const input = document.createElement('input');
    input.type = 'file';
    input.id = 'bench-file';
    input.style.display = 'none';
    document.body.append(input);
  });
  await page.setInputFiles('#bench-file', path);
  await page.evaluate((name) => (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, (document.getElementById('bench-file') as HTMLInputElement).files![0]!), name);
}

// ───────────────────────── texts ─────────────────────────

async function texts(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  console.log(`\ntexts (${name}): each nested value's text, by its source and its way`);
  const { context, page } = await fresh(browser, proxy);
  try {
    let number = 0;
    for (const file of readdirSync(CASES_DIR).filter((file) => /^nested-.*\.jsonl$/.test(file)).sort()) {
      const parquetPath = join(DATA, 'drop', file.replace('.jsonl', '.parquet'));
      if (!existsSync(parquetPath)) {
        console.log(`  ${file}: skip, ${basename(parquetPath)} isn't there (just tycho nested-files)`);
        continue;
      }
      const jsonl = `tycho/texts-${++number}.jsonl`;
      const parquet = `tycho/texts-${number}.parquet`;
      await registerPath(page, join(CASES_DIR, file), jsonl);
      await registerPath(page, parquetPath, parquet);
      const base = `read_json(${literal(jsonl)}, format = 'newline_delimited'`;
      const columns = await describe(page, `${base})`);
      const stored = `${base}, ${fixed(asJson(columns))})`;
      const inFile = await describe(page, `read_parquet(${literal(parquet)})`);
      console.log(`\n  ${file}`);
      for (const column of columns.filter((c) => NESTED.test(c.type))) {
        const c = ident(column.name);
        const parquetType = inFile.find((p) => p.name === column.name)?.type;
        console.log(`    ${column.name}: ${column.type}${parquetType === column.type ? '' : `; in the Parquet file ${parquetType}`}`);
        const ways: [string, string][] = [
          ["JSON Lines, typed, DuckDB's text", `SELECT CAST(${c} AS VARCHAR) AS t, id FROM ${base})`],
          ['JSON Lines, typed, as JSON', `SELECT CAST(to_json(${c}) AS VARCHAR) AS t, id FROM ${base})`],
          ['JSON Lines, the key stored as JSON', `SELECT CAST(${c} AS VARCHAR) AS t, id FROM ${stored}`],
          ["Parquet, DuckDB's text", `SELECT CAST(${c} AS VARCHAR) AS t, id FROM read_parquet(${literal(parquet)})`],
          ['Parquet, as JSON', `SELECT CAST(to_json(${c}) AS VARCHAR) AS t, id FROM read_parquet(${literal(parquet)})`],
        ];
        const answers: string[][] = [];
        for (const [, sql] of ways) answers.push((await read(page, `SELECT string_agg(coalesce(t, '(NULL)'), chr(30) ORDER BY id) FROM (${sql})`)).split('\u001e'));
        for (let row = 0; row < answers[0]!.length; row++) {
          for (const [way, [label]] of ways.entries()) console.log(`      ${label.padEnd(36)} ${JSON.stringify(answers[way]![row]).slice(1, -1)}`);
          const same = (a: number, b: number) => answers[a]![row] === answers[b]![row];
          const notes = [same(0, 3) ? null : "DuckDB's text differs by source", same(1, 4) ? null : 'the JSON text differs by source', same(1, 2) ? null : 'the stored JSON differs from the typed value written as JSON'].filter(Boolean);
          console.log(`      ${notes.length ? `→ ${notes.join('; ')}` : '→ the same by source'}`);
          record({ pass: 'texts', browser: name, file, column: column.name, row, texts: Object.fromEntries(ways.map(([label], way) => [label, answers[way]![row]])), notes });
        }
      }
    }
  } finally {
    await context.close();
  }
}

// ───────────────────────── read ─────────────────────────

async function readPass(browser: Browser, name: string, proxy: Proxy, dataset: Dataset): Promise<void> {
  const jsonlPath = join(DATA, 'drop', `${dataset.name}.jsonl`);
  const parquetPath = join(DATA, 'drop', `${dataset.name}.parquet`);
  if (!existsSync(jsonlPath) || !existsSync(parquetPath)) {
    console.log(`\nread (${name}): ${dataset.name}: skip, its files aren't there (just tycho nested-files)`);
    return;
  }
  console.log(`\nread (${name}): ${dataset.name}`);
  const { context, page } = await fresh(browser, proxy);
  try {
    const what = { pass: 'read', browser: name, file: dataset.name };
    const jsonl = `tycho/${dataset.name}.jsonl`;
    const parquet = `tycho/${dataset.name}.parquet`;
    await registerPath(page, jsonlPath, jsonl);
    await registerPath(page, parquetPath, parquet);
    const base = `read_json(${literal(jsonl)}, format = 'newline_delimited'`;
    const sniff = await send(page, `DESCRIBE SELECT * FROM ${base})`);
    const columns = await describe(page, `${base})`);
    const nested = columns.filter((c) => NESTED.test(c.type));
    console.log(`  the sniff: ${sniff.ms.toFixed(0)} ms; ${columns.length} columns, ${nested.length} nested: ${nested.map((c) => `${c.name} ${c.type.length > 60 ? `${c.type.slice(0, 60)}…` : c.type}`).join('; ')}`);
    record({ ...what, label: 'sniff', ms: sniff.ms, columns });
    const schema = 'tycho_csv.f9400';
    await send(page, `CREATE SCHEMA IF NOT EXISTS ${schema}`);
    const start = await counted(page);
    const tables: [string, string, Column[]][] = [
      ['typed', 'the JSON Lines file read into a table, its nested keys typed', columns],
      ['json', 'the JSON Lines file read into a table, its nested keys as JSON', asJson(columns)],
    ];
    let before = start;
    for (const [table, label, given] of tables) {
      const made = await send(page, `CREATE TABLE ${schema}.${table} AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM ${base}, ${fixed(given)})`);
      if (made.error) throw new Error(`${label}: ${made.error.split('\n')[0]}`);
      await send(page, 'CHECKPOINT tycho_csv');
      const after = await counted(page);
      console.log(`  ${label}: ${(made.ms / 1000).toFixed(1)} s, ${(after - before).toFixed(0)} MiB counted (the file ${(readFileSync(jsonlPath).length / MIB).toFixed(0)} MiB)`);
      record({ ...what, label, ms: made.ms, mib: after - before });
      before = after;
    }

    const names = nested.map((c) => ident(c.name));
    const replace = (text: (c: string) => string) => `REPLACE (${names.map((c) => `${text(c)} AS ${c}`).join(', ')})`;
    const none: string[] = [];
    /** A form of the page: the columns it leaves out, and its `REPLACE`. */
    const forms: [string, string[], string, 'all' | 'typed' | 'json'][] = [
      ['without the nested columns', names, '', 'all'],
      ['as DuckDB types them (what a reader would decode)', none, '', 'typed'],
      ["as DuckDB's text", none, replace((c) => `CAST(${c} AS VARCHAR)`), 'typed'],
      ["as DuckDB's text, cut at 200 characters", none, replace((c) => `left(CAST(${c} AS VARCHAR), 200)`), 'typed'],
      ['as JSON text', none, replace((c) => `CAST(to_json(${c}) AS VARCHAR)`), 'typed'],
      ['as JSON text, cut at 200 characters', none, replace((c) => `left(CAST(to_json(${c}) AS VARCHAR), 200)`), 'typed'],
      ['as JSON text, cut at 10,000 characters', none, replace((c) => `left(CAST(to_json(${c}) AS VARCHAR), 10000)`), 'typed'],
      ['the stored JSON as text', none, replace((c) => `CAST(${c} AS VARCHAR)`), 'json'],
      ['the stored JSON as text, cut at 200 characters', none, replace((c) => `left(CAST(${c} AS VARCHAR), 200)`), 'json'],
    ];
    interface Source {
      label: string;
      kind: 'typed' | 'json';
      /** The page's SQL, as the app's page reads are written for this source. */
      page: (exclude: string[], replace: string, from: number, to: number) => string;
      whole: string;
    }
    const star = (hidden: string, exclude: string[], replace: string) => `* EXCLUDE (${[hidden, ...exclude].join(', ')})${replace ? ` ${replace}` : ''}`;
    const table = (which: string): Source['page'] => (exclude, replace, from, to) => `SELECT ${star('__tycho_row', exclude, replace)} FROM ${schema}.${which} WHERE __tycho_row >= ${from} AND __tycho_row < ${to} ORDER BY __tycho_row`;
    const sources: Source[] = [
      {
        label: 'the Parquet file',
        kind: 'typed',
        page: (exclude, replace, from, to) => `SELECT ${star('file_row_number', exclude, replace)} FROM read_parquet(${literal(parquet)}, file_row_number = true) WHERE file_row_number >= ${from} AND file_row_number < ${to} ORDER BY file_row_number`,
        whole: `read_parquet(${literal(parquet)})`,
      },
      { label: 'the table, typed', kind: 'typed', page: table('typed'), whole: `${schema}.typed` },
      { label: 'the table, nested keys as JSON', kind: 'json', page: table('json'), whole: `${schema}.json` },
    ];
    const starts = Array.from({ length: 5 }, (_, k) => Math.floor(((k + 0.5) * dataset.rows) / 5 / PAGE_ROWS) * PAGE_ROWS);
    for (const source of sources) {
      console.log(`  a page of ${PAGE_ROWS.toLocaleString('en-US')} rows from ${source.label}:`);
      for (const [label, exclude, replaced, kind] of forms) {
        if (kind !== 'all' && kind !== source.kind) continue;
        const ms: number[] = [];
        let bytes = 0;
        let failed: string | null = null;
        for (const from of starts) {
          const sql = source.page(exclude, replaced, from, from + PAGE_ROWS);
          const answer = await send(page, sql);
          if (answer.error) {
            failed = `${answer.error.split('\n')[0]!.slice(0, 200)} [${sql.slice(0, 160)}]`;
            break;
          }
          ms.push(answer.ms);
          bytes = answer.bytes;
        }
        console.log(failed ? `    ERROR ${label}: ${failed}` : `    ${`${median(ms).toFixed(0)} ms`.padStart(8)} ${`${(bytes / 1024).toFixed(0)} KiB`.padStart(11)}  ${label}  (of 5: ${Math.min(...ms).toFixed(0)}–${Math.max(...ms).toFixed(0)})`);
        record({ ...what, source: source.label, label, ms, bytes, failed });
      }
      // The probe column's text at one row, each way: where two ways, or two
      // sources, write one value differently.
      for (const [label, text] of source.kind === 'json' ? [['stored JSON', `CAST(${ident(dataset.probe)} AS VARCHAR)`]] : [["DuckDB's text", `CAST(${ident(dataset.probe)} AS VARCHAR)`], ['JSON text', `CAST(to_json(${ident(dataset.probe)}) AS VARCHAR)`]]) {
        const shown = await read(page, `SELECT left(${text}, 90) || ' … ' || length(${text}) || ' characters' FROM ${source.whole}${source.label === 'the Parquet file' ? '' : ' WHERE __tycho_row = 1'} LIMIT 1${source.label === 'the Parquet file' ? ' OFFSET 1' : ''}`).catch((error: unknown) => `ERROR ${String(error)}`);
        console.log(`    ${dataset.probe} at row 1, ${label}: ${shown}`);
        record({ ...what, source: source.label, label: `text: ${label}`, shown });
      }
      // One row, whole: what the Row tab asks when its page isn't loaded.
      const whole = source.kind === 'json' ? replace((c) => `CAST(${c} AS VARCHAR)`) : replace((c) => `CAST(to_json(${c}) AS VARCHAR)`);
      const one: number[] = [];
      let oneBytes = 0;
      for (const from of starts) {
        const answer = await send(page, source.page(none, whole, from + 7, from + 8));
        one.push(answer.ms);
        oneBytes = answer.bytes;
      }
      console.log(`    ${`${median(one).toFixed(0)} ms`.padStart(8)} ${`${(oneBytes / 1024).toFixed(0)} KiB`.padStart(11)}  one row, its nested values whole as text  (of 5: ${Math.min(...one).toFixed(0)}–${Math.max(...one).toFixed(0)})`);
      record({ ...what, source: source.label, label: 'one row', ms: one, bytes: oneBytes });
      // What reads the whole column as text.
      const probe = ident(dataset.probe);
      const textOf = source.kind === 'json' ? `CAST(${probe} AS VARCHAR)` : `CAST(to_json(${probe}) AS VARCHAR)`;
      const own = `CAST(${probe} AS VARCHAR)`;
      const readers: [string, string][] = [
        [`a filter over ${dataset.probe}'s text (contains ${JSON.stringify(dataset.needle)})`, `SELECT count(*) FROM ${source.whole} WHERE CASE WHEN contains(${textOf}, ${literal(dataset.needle)}) THEN true ELSE false END`],
        [`the distinct texts of ${dataset.probe} (a grouping's key)`, `SELECT count(*) FROM (SELECT ${textOf} AS k FROM ${source.whole} GROUP BY k)`],
      ];
      if (source.kind === 'typed') readers.push([`the same filter over DuckDB's own text`, `SELECT count(*) FROM ${source.whole} WHERE CASE WHEN contains(${own}, ${literal(dataset.needle)}) THEN true ELSE false END`]);
      for (const [label, sql] of readers) {
        const answer = await send(page, sql);
        const rows = answer.error ? null : await read(page, sql).catch(() => null);
        console.log(answer.error ? `    ERROR ${label}: ${answer.error.split('\n')[0]!.slice(0, 200)}` : `    ${`${answer.ms.toFixed(0)} ms`.padStart(8)} ${''.padStart(11)}  ${label}: ${rows}`);
        record({ ...what, source: source.label, label, ms: answer.ms, error: answer.error, rows });
      }
    }
    await send(page, `DROP SCHEMA IF EXISTS ${schema} CASCADE`);
  } finally {
    await context.close();
  }
}

// ───────────────────────── fling ─────────────────────────

type FlingGlobal = { __tychoView?: { source: { name: string } } | null; __tychoWasmMemory?: WebAssembly.Memory };
async function flingPass(browser: Browser, proxy: Proxy, dataset: Dataset): Promise<void> {
  console.log(`\nfling (chromium): ${dataset.name}, the app as it stands opening each Parquet file`);
  for (const [variant, label] of [['', 'nested columns typed (each cell its type\'s name)'], ['-cut', 'nested values already text, cut at 200 characters'], ['-text', 'nested values already text, whole']] as const) {
    const path = join(DATA, 'drop', `${dataset.name}${variant}.parquet`);
    if (!existsSync(path)) {
      console.log(`  skip ${basename(path)}: it isn't there (just tycho nested-files)`);
      continue;
    }
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await context.addInitScript(workRecorder);
    const page = await context.newPage();
    try {
      const url = new URL(proxy.url);
      url.searchParams.set('bench', '');
      await page.goto(url.href);
      await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
      const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
      const opened = await page.evaluate(() => performance.now());
      await chooser.setFiles(path);
      await page.waitForFunction((name) => (globalThis as FlingGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
      const firstRows = await waitMark(page, 'tycho:first-rows', opened, TIMEOUT);
      const memory = () => page.evaluate(() => ((globalThis as FlingGlobal).__tychoWasmMemory?.buffer.byteLength ?? 0) / (1 << 20));
      const before = await memory();
      const box = (await page.locator('#table-slot').boundingBox())!;
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      // A fling from top to bottom in about 3 s, as `shared-web/perf`'s is
      // (its target is another app's scrollbar): the pointer over the table.
      const total = dataset.rows * 30;
      const start = await page.evaluate(() => performance.now());
      const wallStart = Date.now();
      let sent = 0;
      while (Date.now() - wallStart < 3000) {
        const remaining = 3000 - (Date.now() - wallStart);
        const delta = Math.max(1000, ((total - sent) * 16) / Math.max(remaining, 16));
        await page.mouse.wheel(0, delta);
        sent += delta;
        // wait: fixed, the gap between a fling's wheel events
        await page.waitForTimeout(8);
      }
      if (sent < total) await page.mouse.wheel(0, total - sent);
      // wait: fixed, the frames that draw the pages the fling asked for are part of what is timed
      await page.waitForTimeout(2000);
      const end = await page.evaluate(() => performance.now());
      const work = (await workBetween(page, start, end)).map((sample) => sample.ms).sort((a, b) => a - b);
      const at = (share: number) => work[Math.min(work.length - 1, Math.floor(work.length * share))] ?? 0;
      const after = await memory();
      console.log(`  ${label}: first rows ${(firstRows - opened).toFixed(0)} ms after the file was chosen; ${work.length} frames drew, work p50 ${at(0.5).toFixed(1)} ms, p95 ${at(0.95).toFixed(1)}, max ${(work.at(-1) ?? 0).toFixed(1)}; over 16 ms: ${work.filter((ms) => ms > 16).length}; the app's memory ${before.toFixed(0)} MiB before, ${after.toFixed(0)} after`);
      record({ pass: 'fling', file: basename(path), label, firstRows: firstRows - opened, frames: work.length, p50: at(0.5), p95: at(0.95), max: work.at(-1) ?? 0, over16: work.filter((ms) => ms > 16).length, memoryBefore: before, memoryAfter: after });
    } finally {
      await context.close();
    }
  }
}

await ensureExtension();
const proxy = await startProxy(upstream, PORT);
console.log(`the release build at ${upstream.href}, through ${proxy.url.href}; into ${out}`);
let failures = 0;
const attempt = async (label: string, run: () => Promise<void>) => {
  try {
    await run();
  } catch (error) {
    failures++;
    console.log(`  FAIL ${label}: its run ended: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
  }
};
try {
  for (const name of browsers) {
    const type = BROWSERS[name];
    if (!type) throw new Error(`no browser named ${name}`);
    const browser = await type.launch();
    try {
      if (passes.includes('texts') && name === browsers[0]) await attempt(`texts (${name})`, () => texts(browser, name, proxy));
      if (passes.includes('read')) for (const dataset of datasets) await attempt(`read (${name}) ${dataset.name}`, () => readPass(browser, name, proxy, dataset));
      if (passes.includes('fling') && name === 'chromium') for (const dataset of datasets) await attempt(`fling ${dataset.name}`, () => flingPass(browser, proxy, dataset));
    } finally {
      await browser.close();
    }
  }
} finally {
  proxy.close();
}
console.log(failures ? `\nFAIL: ${failures} runs ended early` : '\ndone');
process.exit(failures ? 1 : 0);
