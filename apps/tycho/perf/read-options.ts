// How a CSV is read, tried below the app: what `sniff_csv` answers of a
// file's first chunk and which of `read_csv`'s options correct it, the test
// for a column whose values start with zeros beside the sniff's time, a whole
// file read again beside the tables of its first read, and what DuckDB does
// with a file that isn't UTF-8. The measurement "How a CSV was read, and
// reading it again" is decided from (`docs/DECISIONS.md`, "Scope"). By hand,
// in Chromium, on the release build, through `?bench`'s bridge. It judges
// nothing: it prints each answer, and the verdict is read from them.
//
// Its passes (`--only`, all but `again` and `zeros` by default, which need
// `--files`):
// - `cases`: each test file in `data/fixtures-src/read/` (written by hand,
//   a few rows each, one case a file), registered whole as a first chunk
//   is: the sniffer's answer, the rows read with the options Tycho writes
//   from it (`csv.rs`, `Dialect::read_options`, written again here:
//   everything fixed, `auto_detect = false`), then each correction, as an
//   option written over the first answer and as the sniffer asked again
//   with the option given, and a later chunk's rows where a case has one
//   (a file with no header, read with the first chunk's options).
// - `encoding`: files written here as bytes (UTF-16 with and without its
//   byte-order mark, Latin-1, UTF-8 with its mark, a byte that isn't UTF-8
//   in a first chunk and in a later one): the sniffer's answer or its
//   error, and the rows or theirs.
// - `zeros`: on each of `--files`, opened as a visitor's: the app's own
//   sniff of chunk 0 timed again, beside the zeros test (chunk 0 read once
//   more, its number columns as text, each tested by a regular expression),
//   chunk 0's own `CREATE`, and a strict UTF-8 decode of the chunk's bytes
//   in the page.
// - `again`: on each of `--files`, opened as a visitor's (its seconds
//   printed): every chunk the app registered read again into a schema of
//   its own with one number column as text, beside the first read's tables
//   (DuckDB's counted memory polled every `--every` ms: before, the peak,
//   after), then the first tables dropped, then the new ones dropped and
//   the file read a third time with nothing beside it, and a fourth with
//   every number column read as text, a value that starts with a zero and
//   a digit raised as an error, and the rest cast (what noticing zeros
//   past the first chunk would cost).
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/read-options.ts [url] [--only cases,encoding,zeros,again]
//        [--files gcat-csv,fixture,x6csv] [--gcat-csv <path>] [--case <regex>] [--every ms] [--out file]
// `gcat-csv` needs `--gcat-csv <path>`: GCAT written as a CSV (native
// DuckDB's `COPY`), kept outside the repo.

import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const READ = join(DATA, 'fixtures-src/read');
const TIMEOUT = 120_000;
const LONG = 900_000;
const MIB = 1 << 20;
const every = Number(flag('every') ?? 250);
const passes = list('only') ?? ['cases', 'encoding'];
const only = flag('case') ? new RegExp(flag('case')!) : null;
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `read-options-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();
const FILES: Record<string, string> = {
  'gcat-csv': flag('gcat-csv') ?? '',
  fixture: join(DATA, 'fixtures/asteroids.csv'),
  x6csv: join(DATA, 'drop/asteroids-x6.csv'),
};
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

type Bridge = {
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
  registerFile(name: string, source: File | string): Promise<unknown>;
};
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __readLog?: { files: Record<string, File>; creates: string[]; sniffs: string[] };
  __tychoView?: { source: { name: string } } | null;
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
};
/** The app's CSV chunks, into `__readLog`: each file it registers, each
 *  chunk's `CREATE`, and its sniff (an init script, in place before the app). */
function logChunks(): void {
  const g = globalThis as unknown as CheckGlobal & { __readLog: NonNullable<CheckGlobal['__readLog']> };
  g.__readLog = { files: {}, creates: [], sniffs: [] };
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query, registerFile } = given;
      given.query = (...args) => {
        const sql = args[0];
        if (args[1] < 900_000 && /^CREATE TABLE tycho_csv\./.test(sql)) g.__readLog.creates.push(sql);
        if (args[1] < 900_000 && / FROM sniff_csv\(/.test(sql)) g.__readLog.sniffs.push(sql);
        return query.apply(given, args);
      };
      given.registerFile = (name, source) => {
        if (typeof source !== 'string') g.__readLog.files[name] = source;
        return registerFile.call(given, name, source);
      };
      bridge = given;
    },
  });
}

let nextId = 960_000;
interface Sent {
  ms: number;
  error: string | null;
}
const send = (page: Page, sql: string): Promise<Sent> =>
  page.evaluate(
    ([sql, id]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => ({ ms: performance.now() - start, error: null }),
        (error: unknown) => ({ ms: performance.now() - start, error: error instanceof Error ? error.message : String(error) }),
      );
    },
    [sql, nextId++] as const,
  );
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow); else the query's own error. */
async function read(page: Page, sql: string): Promise<{ value: string } | { error: string }> {
  const { error } = await send(page, `SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
  const value = error?.match(/read-value:([\s\S]*?):read-end/)?.[1];
  return value === undefined ? { error: error ?? 'it answered' } : { value };
}
const must = async (page: Page, sql: string) => {
  const answer = await read(page, sql);
  if ('error' in answer) throw new Error(`couldn't read: ${answer.error.slice(0, 300)}`);
  return answer.value;
};
/** DuckDB's error as a visitor's line would be cut from it: its lines, without the hints. */
const errorLines = (error: string) =>
  error
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line && !/^(Possible|\*|file ?=|delimiter|quote|escape|new_line|header|skip|comment|strict_mode|date_format|timestamp_format|null_padding|sample_size|ignore_errors|all_varchar|encoding|LINE )/i.test(line))
    .slice(0, 5);
const counted = async (page: Page) => Number(await must(page, `SELECT ${COUNTED}`)) / MIB;
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;

let fileNumber = 0;
/** Registers `bytes` under a name of its own inside the lockdown's directory. */
async function register(page: Page, bytes: Uint8Array): Promise<string> {
  const name = `tycho/read-${++fileNumber}.csv`;
  await page.evaluate(([name, bytes]) => (globalThis as CheckGlobal).__tychoBridge!.registerFile(name as string, new File([new Uint8Array(bytes as number[])], 'read.csv')), [name, [...bytes]] as const);
  return name;
}

interface Sniffed {
  delimiter: string;
  quote: string;
  escape: string;
  newLine: string;
  header: boolean;
  dateFormat: string;
  timestampFormat: string;
  columns: { name: string; type: string }[];
}
/** What `sniff_csv` answers of `file`, with `given` options (a correction asked of the sniffer). */
async function sniff(page: Page, file: string, given = ''): Promise<Sniffed | { error: string }> {
  const sep = (code: number) => `chr(${code})`;
  const fields = ['Delimiter', 'Quote', 'Escape', 'NewLineDelimiter', 'CAST(HasHeader AS VARCHAR)', 'DateFormat', 'TimestampFormat'].map((field) => `coalesce(${field}, '')`);
  const columns = `array_to_string(list_transform(Columns, lambda c: c.name || ${sep(29)} || c.type), ${sep(30)})`;
  const answer = await read(page, `SELECT concat_ws(${sep(31)}, ${fields.join(', ')}, ${columns}) FROM sniff_csv(${literal(file)}${given ? `, ${given}` : ''})`);
  if ('error' in answer) return answer;
  const [delimiter, quote, escape, newLine, header, dateFormat, timestampFormat, described] = answer.value.split('\u001f');
  const empty = (value: string | undefined) => (value === undefined || value === '(empty)' ? '' : value);
  return {
    delimiter: delimiter!,
    quote: empty(quote),
    escape: empty(escape),
    newLine: newLine!,
    header: header === 'true',
    dateFormat: empty(dateFormat),
    timestampFormat: empty(timestampFormat),
    columns: (described ?? '').split('\u001e').map((pair) => {
      const [name, type] = pair.split('\u001d');
      return { name: name!, type: type! };
    }),
  };
}
const sniffLine = (s: Sniffed) =>
  `delim ${JSON.stringify(s.delimiter)} quote ${JSON.stringify(s.quote)} header ${s.header} dates ${s.dateFormat || '–'} timestamps ${s.timestampFormat || '–'} | ${s.columns.map((c) => `${c.name} ${c.type}`).join(', ')}`;

/** `read_csv`'s options as `Dialect::read_options` writes them from a sniff
 *  (RFC 4180's quote forced but for an unquoted TSV, as `from_sniff`), with
 *  `extra` options after the dialect's and before the columns. */
function fixed(s: Sniffed, first: boolean, extra = ''): string {
  const quote = s.quote || (s.delimiter === '\t' ? '' : '"');
  const escape = s.escape || quote;
  const newLine = s.newLine === '\\r\\n' || s.newLine === '\\r' ? s.newLine : '\\n';
  let options = `auto_detect = false, header = ${first && s.header}, skip = 0, delim = ${literal(s.delimiter)}, quote = ${literal(quote)}, escape = ${literal(escape)}, new_line = ${literal(newLine)}`;
  if (s.dateFormat) options += `, dateformat = ${literal(s.dateFormat)}`;
  if (s.timestampFormat) options += `, timestampformat = ${literal(s.timestampFormat)}`;
  if (extra) options += `, ${extra}`;
  return `${options}, columns = {${s.columns.map((c) => `${literal(c.name)}: ${literal(c.type)}`).join(', ')}}`;
}
const retyped = (s: Sniffed, names: string[], type = 'VARCHAR'): Sniffed => ({ ...s, columns: s.columns.map((c) => (names.includes(c.name) ? { ...c, type } : c)) });
const NUMBER = /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|UHUGEINT|DOUBLE|FLOAT|REAL|DECIMAL)/;
/** The proposed test: a zero, then digits, and nothing else. */
const ZEROS = "'0[0-9]+'";
/** Chunk `file` read once more with its number columns as text, each
 *  answering its least value that starts with a zero, or NULL. */
function zerosSql(file: string, s: Sniffed, first: boolean, extra = ''): { sql: string; tested: string[] } {
  const tested = s.columns.filter((c) => NUMBER.test(c.type)).map((c) => c.name);
  const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
  const parts = tested.map((name, i) => `min(${ident(name)}) FILTER (regexp_full_match(${ident(name)}, ${ZEROS})) AS z${i}`);
  return { sql: `SELECT ${parts.join(', ') || 'NULL AS none'} FROM read_csv(${literal(file)}, ${fixed(retyped(s, tested), first, extra)})`, tested };
}

/** Prints `sql`'s rows, each as DuckDB writes a row as text, or its error. */
async function show(page: Page, label: string, sql: string, what: Record<string, unknown>): Promise<void> {
  const answer = await read(page, `SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM (${sql}) t`);
  const lines = 'error' in answer ? errorLines(answer.error).map((line) => `ERROR ${line}`) : answer.value.split('\n');
  console.log(`    ${label}`);
  for (const line of lines) console.log(`      ${line}`);
  record({ ...what, label, sql, ...('error' in answer ? { error: answer.error } : { rows: lines }) });
}

interface Try {
  label: string;
  /** Options given to the sniffer, asked again. */
  ask?: string;
  /** Written over the first sniff's answer instead: its columns retyped, options added, the header or the delimiter replaced. */
  over?: (s: Sniffed) => Sniffed;
  extra?: string;
}
interface Case {
  file: string;
  tries: Try[];
  /** A file with no header, read with each try's options as a later chunk is. */
  later?: string;
  zeros?: true;
}
const CASES: Case[] = [
  {
    file: 'zeros.csv',
    tries: [
      { label: 'postal_code as a number, over the first answer', over: (s) => retyped(s, ['postal_code'], 'BIGINT') },
      { label: 'the sniffer asked with postal_code as a number', ask: "types = {'postal_code': 'BIGINT'}" },
      { label: 'the sniffer asked with order_id as text', ask: "types = {'order_id': 'VARCHAR'}" },
    ],
  },
  // One edge a column; its later chunk holds zeros in a column the first chunk read as a number.
  { file: 'zeros-edges.csv', later: 'zeros-edges-later.csv', zeros: true, tries: [] },
  {
    file: 'dates-day-first.csv',
    tries: [
      { label: 'month first forced over it', over: (s) => ({ ...s, dateFormat: '%m/%d/%Y', timestampFormat: '%m/%d/%Y %H:%M:%S' }) },
      { label: 'the sniffer asked with dateformat month first', ask: "dateformat = '%m/%d/%Y'" },
    ],
  },
  {
    file: 'dates-month-first.csv',
    tries: [
      { label: 'day first forced over it', over: (s) => ({ ...s, dateFormat: '%d/%m/%Y', timestampFormat: '%d/%m/%Y %H:%M:%S' }) },
      { label: 'the sniffer asked with timestampformat month first', ask: "timestampformat = '%m/%d/%Y %H:%M:%S'" },
      { label: 'the sniffer asked with both month first', ask: "dateformat = '%m/%d/%Y', timestampformat = '%m/%d/%Y %H:%M:%S'" },
    ],
  },
  // Every date reads both ways; its later chunk holds a 25th, month first.
  {
    file: 'dates-both.csv',
    later: 'dates-both-later.csv',
    tries: [
      { label: 'month first, over the first answer', over: (s) => ({ ...s, dateFormat: '%m/%d/%Y' }) },
      { label: 'the sniffer asked with dateformat month first', ask: "dateformat = '%m/%d/%Y'" },
    ],
  },
  {
    file: 'decimal-comma.csv',
    tries: [
      { label: "decimal_separator ',' over the first answer (its types kept)", extra: "decimal_separator = ','" },
      { label: "the sniffer asked with decimal_separator ','", ask: "decimal_separator = ','" },
    ],
  },
  {
    file: 'decimal-comma-thousands.csv',
    tries: [
      { label: "the sniffer asked with decimal_separator ','", ask: "decimal_separator = ','" },
      { label: "the sniffer asked with decimal_separator ',' and thousands '.'", ask: "decimal_separator = ',', thousands = '.'" },
    ],
  },
  { file: 'thousands.csv', tries: [{ label: "the sniffer asked with thousands ','", ask: "thousands = ','" }] },
  { file: 'tab.tsv', tries: [] },
  { file: 'pipe.csv', tries: [] },
  {
    file: 'semicolon-missed.csv',
    tries: [
      { label: "delim ';' over the first answer (its columns kept)", over: (s) => ({ ...s, delimiter: ';' }) },
      { label: "the sniffer asked with delim ';'", ask: "delim = ';'" },
    ],
  },
  {
    file: 'first-row-data.csv',
    tries: [
      { label: 'header false over the first answer (its names kept)', over: (s) => ({ ...s, header: false }) },
      { label: 'the sniffer asked with header false', ask: 'header = false' },
    ],
  },
  {
    file: 'header.csv',
    tries: [
      { label: 'header false over the first answer (its types kept)', over: (s) => ({ ...s, header: false }) },
      { label: 'the sniffer asked with header false', ask: 'header = false' },
      { label: 'the sniffer asked with header true (what it chose)', ask: 'header = true' },
    ],
  },
];

async function fresh(browser: Browser, init?: () => void): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  if (init) await context.addInitScript(init);
  const page = await context.newPage();
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  return { context, page };
}

async function cases(browser: Browser): Promise<void> {
  const { context, page } = await fresh(browser);
  console.log(`\ncases: DuckDB ${await must(page, 'SELECT version()')}, into ${out}`);
  try {
    for (const test of CASES.filter((test) => !only || only.test(test.file))) {
      console.log(`\n  ${test.file}`);
      const what = { pass: 'cases', file: test.file };
      const file = await register(page, readFileSync(join(READ, test.file)));
      const later = test.later ? await register(page, readFileSync(join(READ, test.later))) : null;
      const first = await sniff(page, file);
      if ('error' in first) {
        console.log(`    the sniffer: ERROR ${errorLines(first.error).join(' / ')}`);
        record({ ...what, label: 'sniff', error: first.error });
        continue;
      }
      console.log(`    the sniffer: ${sniffLine(first)}`);
      record({ ...what, label: 'sniff', sniffed: first });
      console.log(`    options: ${fixed(first, true)}`);
      await show(page, 'read with them', `SELECT * FROM read_csv(${literal(file)}, ${fixed(first, true)})`, what);
      if (later) await show(page, `a later chunk (${test.later}) read with them`, `SELECT * FROM read_csv(${literal(later)}, ${fixed(first, false)})`, what);
      if (test.zeros) {
        const { sql, tested } = zerosSql(file, first, true);
        console.log(`    the zeros test over ${tested.join(', ')}:`);
        await show(page, 'each column\'s least value that starts with a zero', sql, what);
      }
      for (const attempt of test.tries) {
        let sniffed: Sniffed = first;
        if (attempt.ask) {
          const asked = await sniff(page, file, attempt.ask);
          if ('error' in asked) {
            console.log(`    ${attempt.label}: ERROR ${errorLines(asked.error).join(' / ')}`);
            record({ ...what, label: attempt.label, error: asked.error });
            continue;
          }
          sniffed = asked;
          console.log(`    ${attempt.label}: ${sniffLine(asked)}`);
        }
        if (attempt.over) sniffed = attempt.over(sniffed);
        const extra = attempt.extra ?? attempt.ask?.split(', ').filter((option) => /^(decimal_separator|thousands)/.test(option)).join(', ');
        const options = fixed(sniffed, true, extra);
        console.log(`    options: ${options}`);
        await show(page, attempt.ask ? 'read with its answer, fixed' : attempt.label, `SELECT * FROM read_csv(${literal(file)}, ${options})`, { ...what, try: attempt.label });
        if (later) await show(page, `a later chunk (${test.later}) read with them`, `SELECT * FROM read_csv(${literal(later)}, ${fixed(sniffed, false, extra)})`, { ...what, try: attempt.label });
      }
    }
  } finally {
    await context.close();
  }
}

const utf16 = (text: string, big: boolean, mark: boolean) => {
  const bytes: number[] = mark ? (big ? [0xfe, 0xff] : [0xff, 0xfe]) : [];
  for (const char of text) {
    const code = char.charCodeAt(0);
    bytes.push(...(big ? [code >> 8, code & 255] : [code & 255, code >> 8]));
  }
  return Uint8Array.from(bytes);
};
const latin1 = (text: string) => Uint8Array.from([...text].map((char) => char.charCodeAt(0)));
async function encoding(browser: Browser): Promise<void> {
  const text = 'id,name,city\n1,René,Orléans\n2,Zoë,Köln\n3,Ana,Lisboa\n';
  const plain = 'id,name,city\n1,Rene,Orleans\n2,Zoe,Koln\n';
  const files: { name: string; bytes: Uint8Array; later?: Uint8Array; asked?: string }[] = [
    { name: 'UTF-8 with its byte-order mark', bytes: Uint8Array.from([0xef, 0xbb, 0xbf, ...new TextEncoder().encode(text)]) },
    { name: 'UTF-16 LE with its mark', bytes: utf16(text, false, true), asked: "encoding = 'utf-16'" },
    { name: 'UTF-16 BE with its mark', bytes: utf16(text, true, true), asked: "encoding = 'utf-16'" },
    { name: 'UTF-16 LE, no mark', bytes: utf16(text, false, false), asked: "encoding = 'utf-16'" },
    { name: 'Latin-1 (é as the byte 0xe9) in the first chunk', bytes: latin1(text), asked: "encoding = 'latin-1'" },
    { name: 'UTF-8, then a later chunk in Latin-1', bytes: new TextEncoder().encode(plain), later: latin1('4,René,Orléans\n5,Ana,Lisboa\n') },
  ];
  const { context, page } = await fresh(browser);
  console.log(`\nencoding: into ${out}`);
  try {
    for (const test of files) {
      console.log(`\n  ${test.name} (first bytes ${[...test.bytes.slice(0, 4)].map((byte) => byte.toString(16).padStart(2, '0')).join(' ')})`);
      const what = { pass: 'encoding', file: test.name };
      const file = await register(page, test.bytes);
      const first = await sniff(page, file);
      if ('error' in first) {
        console.log(`    the sniffer: ERROR ${errorLines(first.error).join(' / ')}`);
        record({ ...what, label: 'sniff', error: first.error });
      } else {
        console.log(`    the sniffer: ${sniffLine(first)}`);
        record({ ...what, label: 'sniff', sniffed: first });
        await show(page, 'read with its options, fixed', `SELECT * FROM read_csv(${literal(file)}, ${fixed(first, true)})`, what);
        await show(page, "the first column's name and a text cell, as bytes", `SELECT hex(column_name) AS name FROM (DESCRIBE SELECT * FROM read_csv(${literal(file)}, ${fixed(first, true)})) LIMIT 1`, what);
        if (test.later) {
          const later = await register(page, test.later);
          await show(page, 'the later chunk read with them', `SELECT *, hex(name) AS name_bytes FROM read_csv(${literal(later)}, ${fixed(first, false)})`, what);
        }
      }
      if (test.asked) await show(page, `read_csv with ${test.asked} (not built: what the engine has)`, `SELECT * FROM read_csv(${literal(file)}, ${test.asked})`, what);
    }
  } finally {
    await context.close();
  }
}

interface Opened {
  context: BrowserContext;
  page: Page;
  seconds: number;
  open: string;
  chunks: { file: string; options: string; numbered: string }[];
}
/** `path` opened as a visitor's, its chunks logged. */
async function open(browser: Browser, path: string): Promise<Opened> {
  const { context, page } = await fresh(browser, logChunks);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  const start = Date.now();
  await chooser.setFiles(path);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 100 });
  const seconds = (Date.now() - start) / 1000;
  // wait: to convert (the read log holding every chunk's CREATE)
  await page.waitForTimeout(2000);
  const creates = await page.evaluate(() => (globalThis as CheckGlobal).__readLog!.creates);
  const chunks = creates.map((sql) => {
    const at = sql.match(/^CREATE TABLE (tycho_csv\.f\d+)\.c\d+ AS SELECT (.*?)\* FROM read_csv\('([^']+)', ([\s\S]+)\)$/);
    if (!at) throw new Error(`couldn't read a chunk's CREATE: ${sql.slice(0, 200)}`);
    return { schema: at[1]!, numbered: at[2]!, file: at[3]!, options: at[4]! };
  });
  // A widened chunk is sent twice: its last CREATE is the one that stood.
  const last = new Map(chunks.map((chunk) => [chunk.file, chunk]));
  return { context, page, seconds, open: chunks[0]!.schema, chunks: [...last.values()] };
}
/** A chunk's `columns` map, read back from its options. */
const columnsOf = (options: string) => [...options.match(/columns = \{([\s\S]*)\}$/)![1]!.matchAll(/'((?:[^']|'')*)': '([^']+)'/g)].map((pair) => ({ name: pair[1]!.replaceAll("''", "'"), type: pair[2]! }));
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;

async function zeros(browser: Browser, name: string, path: string): Promise<void> {
  console.log(`\nzeros: ${name}`);
  const opened = await open(browser, path);
  const { page } = opened;
  try {
    const first = opened.chunks[0]!;
    const sniffSql = (await page.evaluate(() => (globalThis as CheckGlobal).__readLog!.sniffs))[0]!;
    const columns = columnsOf(first.options);
    const tested = columns.filter((c) => NUMBER.test(c.type)).map((c) => c.name);
    const asText = first.options.replace(/columns = \{[\s\S]*\}$/, `columns = {${columns.map((c) => `${literal(c.name)}: ${literal(tested.includes(c.name) ? 'VARCHAR' : c.type)}`).join(', ')}}`);
    const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
    const test = `SELECT ${tested.map((name, i) => `min(${ident(name)}) FILTER (regexp_full_match(${ident(name)}, ${ZEROS})) AS z${i}`).join(', ')} FROM read_csv(${literal(first.file)}, ${asText})`;
    const everyText = `SELECT ${tested.map((name, i) => `min(${ident(name)}) FILTER (regexp_full_match(${ident(name)}, ${ZEROS})) AS z${i}`).join(', ')} FROM read_csv(${literal(first.file)}, ${first.options.replace(/columns = \{[\s\S]*\}$/, `columns = {${columns.map((c) => `${literal(c.name)}: 'VARCHAR'`).join(', ')}}`)})`;
    const scratch = 'tycho_csv.f9100';
    await send(page, `CREATE SCHEMA IF NOT EXISTS ${scratch}`);
    const time = async (sql: string, after?: string) => {
      const ms: number[] = [];
      for (let n = 0; n < 9; n++) {
        const answer = await send(page, sql);
        if (answer.error) throw new Error(errorLines(answer.error).join(' / '));
        ms.push(answer.ms);
        if (after) await send(page, after);
      }
      return ms;
    };
    const bytes = await page.evaluate((file) => (globalThis as CheckGlobal).__readLog!.files[file]!.size, first.file);
    const decode = await page.evaluate(async (file) => {
      const buffer = new Uint8Array(await (globalThis as CheckGlobal).__readLog!.files[file]!.arrayBuffer());
      const ms: number[] = [];
      let valid = true;
      for (let n = 0; n < 9; n++) {
        const start = performance.now();
        try {
          new TextDecoder('utf-8', { fatal: true }).decode(buffer);
        } catch {
          valid = false;
        }
        ms.push(performance.now() - start);
      }
      return { ms, valid };
    }, first.file);
    const rows = [
      ['the sniff (the app\'s own statement)', await time(sniffSql)],
      [`the zeros test, ${tested.length} number columns of ${columns.length} as text`, await time(test)],
      ['the zeros test, every column as text', await time(everyText)],
      ['chunk 0\'s CREATE', await time(`CREATE TABLE ${scratch}.c0 AS SELECT ${first.numbered}* FROM read_csv(${literal(first.file)}, ${first.options})`, `DROP TABLE ${scratch}.c0`)],
      [`a strict UTF-8 decode of its bytes in the page (valid: ${decode.valid})`, decode.ms],
    ] as const;
    console.log(`  opened in ${opened.seconds.toFixed(1)} s, ${opened.chunks.length} chunks; chunk 0 is ${(bytes / MIB).toFixed(2)} MiB`);
    for (const [label, ms] of rows) {
      console.log(`  ${median(ms).toFixed(1).padStart(7)} ms  ${label}  (of ${ms.length}: ${Math.min(...ms).toFixed(1)}–${Math.max(...ms).toFixed(1)})`);
      record({ pass: 'zeros', file: name, label, ms });
    }
    const found = await read(page, `SELECT CAST(t AS VARCHAR) FROM (${test}) t`);
    console.log(`  its answer: ${'error' in found ? `ERROR ${errorLines(found.error).join(' / ')}` : found.value.slice(0, 400)}`);
    await send(page, `DROP SCHEMA IF EXISTS ${scratch} CASCADE`);
  } finally {
    await opened.context.close().catch(() => {});
  }
}

async function again(browser: Browser, name: string, path: string): Promise<void> {
  console.log(`\nagain: ${name}`);
  const opened = await open(browser, path);
  const { page } = opened;
  try {
    const columns = columnsOf(opened.chunks.at(-1)!.options);
    const column = columns.find((c) => /^(BIGINT|INTEGER)/.test(c.type)) ?? columns.find((c) => NUMBER.test(c.type));
    if (!column) throw new Error('no number column to read as text');
    const held = await counted(page);
    console.log(`  opened in ${opened.seconds.toFixed(1)} s, ${opened.chunks.length} chunks, ${held.toFixed(0)} MiB counted; ${column.name} (${column.type}) read as text`);
    record({ pass: 'again', file: name, label: 'open', seconds: opened.seconds, chunks: opened.chunks.length, held });
    /** Every chunk read into `schema`, `retype` as text: its seconds and memory. */
    const build = async (schema: string, mode: 'retype' | 'plain' | 'guard') => {
      await send(page, `CREATE SCHEMA IF NOT EXISTS ${schema}`);
      const before = await counted(page);
      const readings: number[] = [];
      let going = true;
      const poller = (async () => {
        while (going) {
          const at = Date.now();
          const reading = await counted(page).catch(() => null);
          if (reading !== null) readings.push(reading);
          const wait = every - (Date.now() - at);
          // wait: poll
          if (wait > 0) await new Promise((done) => setTimeout(done, wait));
        }
      })();
      const start = Date.now();
      let slowest = 0;
      let failed: string | null = null;
      for (const [index, chunk] of opened.chunks.entries()) {
        let options = mode === 'retype' ? chunk.options.replace(`${literal(column.name)}: ${literal(column.type)}`, `${literal(column.name)}: 'VARCHAR'`) : chunk.options;
        let star = '*';
        if (mode === 'guard') {
          // Every number column read as text, a value that starts with a
          // zero and a digit raised as an error, the rest cast to its type.
          const numbers = columnsOf(chunk.options).filter((c) => NUMBER.test(c.type));
          for (const c of numbers) options = options.replace(`${literal(c.name)}: ${literal(c.type)}`, `${literal(c.name)}: 'VARCHAR'`);
          const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
          star = `* REPLACE (${numbers.map((c) => `CASE WHEN regexp_matches(${ident(c.name)}, '^0[0-9]') THEN error('zeros in ' || ${literal(c.name)}) ELSE CAST(${ident(c.name)} AS ${c.type}) END AS ${ident(c.name)}`).join(', ')})`;
        }
        const answer = await send(page, `CREATE TABLE ${schema}.c${index} AS SELECT ${chunk.numbered}${star} FROM read_csv(${literal(chunk.file)}, ${options})`);
        slowest = Math.max(slowest, answer.ms);
        if (answer.error) {
          failed = `chunk ${index}: ${errorLines(answer.error).join(' / ')}`;
          break;
        }
      }
      const seconds = (Date.now() - start) / 1000;
      going = false;
      await poller;
      const after = await counted(page);
      return { seconds, before, peak: Math.max(before, after, ...readings), after, slowest, failed };
    };
    const line = (label: string, run: Awaited<ReturnType<typeof build>>) => {
      console.log(`  ${label}: ${run.seconds.toFixed(1)} s (the first open ${opened.seconds.toFixed(1)} s), slowest chunk ${run.slowest.toFixed(0)} ms; counted ${run.before.toFixed(0)} MiB before, peak ${run.peak.toFixed(0)}, ${run.after.toFixed(0)} after${run.failed ? `; FAILED at ${run.failed}` : ''}`);
      record({ pass: 'again', file: name, label, ...run });
    };
    line('read again beside the first tables, one column as text', await build('tycho_csv.f9001', 'retype'));
    await send(page, `DROP SCHEMA IF EXISTS ${opened.open} CASCADE`);
    const alone = await counted(page);
    console.log(`  the first tables dropped: ${alone.toFixed(0)} MiB counted (the new ones alone)`);
    record({ pass: 'again', file: name, label: 'first dropped', held: alone });
    await send(page, 'DROP SCHEMA IF EXISTS tycho_csv.f9001 CASCADE');
    console.log(`  both dropped: ${(await counted(page)).toFixed(0)} MiB counted`);
    line('read again with nothing beside it, as it was read', await build('tycho_csv.f9002', 'plain'));
    await send(page, 'DROP SCHEMA IF EXISTS tycho_csv.f9002 CASCADE');
    line('read again with nothing beside it, every number column guarded against zeros', await build('tycho_csv.f9003', 'guard'));
  } finally {
    await opened.context.close().catch(() => {});
  }
}

const browser = await chromium.launch();
let failures = 0;
try {
  if (passes.includes('cases')) await cases(browser);
  if (passes.includes('encoding')) await encoding(browser);
  for (const pass of ['zeros', 'again'] as const) {
    if (!passes.includes(pass)) continue;
    for (const name of list('files') ?? []) {
      const path = FILES[name];
      if (!path || !existsSync(path)) {
        console.log(`\n${pass}: ${name}: skip, its file isn't there (${path || 'pass --gcat-csv <path>'})`);
        continue;
      }
      try {
        await (pass === 'zeros' ? zeros : again)(browser, name, path);
      } catch (error) {
        failures++;
        console.log(`  FAIL ${name}: its run ended: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
      }
    }
  }
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} runs ended early` : '\ndone');
process.exit(failures ? 1 : 0);
