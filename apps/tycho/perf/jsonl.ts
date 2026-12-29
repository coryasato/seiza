// A JSON Lines file through the page (`crate/src/jsonl.rs`, its load
// `crate/src/chunked.rs`, opened by the workbench as a CSV is;
// `.claude/rules/tycho/jsonl.md`), in Chromium, Firefox, and WebKit,
// driven as a visitor drives it: the first screen, a drop, the file
// dialog, the command bar, the file's menu, the panels, the menus, Share.
// What it reads: the first screen's lines and the haze, the cells the
// table drew (`?cells`, each cell's exact text), the table's probe (the
// popover), the view state, the log, the notice, the file's facts, the
// Engine tab, the Row tab, the live regions, what DuckDB holds (through
// `?bench`'s bridge), the files an export wrote, and every request the
// page made. The values are `data/jsonl-expected.ts`'s, by hand from the
// test files' text, which `just tycho jsonl-check` holds the crate's
// reading to on native DuckDB.
//
// Each scenario is a fresh page at 1440×900 (390×844 for `phone`), and
// ends with nothing left held: one schema of chunk tables in `tycho_csv`
// (the file's), and no table in `tycho_view` that no view names. Every
// scenario fails on a request that leaves the page's origin, and on one
// that starts before `gpui:first-frame` but the page's own (its document,
// scripts, styles, wasm, and font, as `perf/smoke.ts` names them).
//
// 1. `cases`: each case of `data/jsonl-expected.ts` opened as a visitor
//    opens it, its rows, columns, types, and cells against the case's
//    values: a case of one file as it is, a case of a file and its
//    `-later` file as one file, the later lines past the first chunk
//    (the first file's lines repeated between them), so its late and
//    widened columns arrive as a later chunk brings them. Opened by the
//    dialog, a drop, and the bar's "Choose a file" row in turn.
//    `zipped`: the same cases compressed, held to the same values and
//    facts, and the unzipped size: as one member, as two that part
//    mid-line, and under a name that doesn't say so, in turn.
// 2. `refusals`: each refusal of a file that isn't JSON Lines in its line
//    on the first screen, with nothing registered or kept: one array (two
//    ways), a pretty-printed object, a line that isn't JSON, lines that
//    aren't objects, keys that differ only by case (named), an empty key,
//    a file compressed with zstd, gzip with a Parquet file or gzip again
//    inside, named for nothing, cut short, or damaged before its first
//    row, one array, UTF-16, nothing, or lines that aren't JSON inside
//    gzip, a compressed line with no end, UTF-16, and a file over the size
//    limit, compressed or not.
// 3. `held`: a file dropped before DuckDB is locked: held, then opened.
// 4. `late` (a log of 60,000 lines written here, its chunks slowed): while
//    it loads, every verb that waits typed and each refused by its step's
//    name, and so a new view, "Duplicate", a header's arrow, and "Copy as
//    SQL" pressed, `read` refused in a JSON Lines file's, columns hidden
//    and pinned, a range of columns selected, a popover open, and the Row
//    tab open; at the load's end the two late columns given once, last,
//    with one notice and one log entry naming them, the hidden and pinned
//    columns as they were, the Row tab's fields gaining them, the profile's
//    line for the row a late column first appears in, the file's facts
//    (JSONL, keys nested, times read from ISO text, the late keys' row, the
//    decimals' row), the status bar, and the Engine tab saying JSON Lines;
//    a decimal among integers widening its column, a timestamp of the `T`
//    form filtered by a date and grouped by its day, `error` null through
//    the first chunk filtered by `error = timeout`, a time column falling
//    back to text said in the log, and the live region's words.
// 5. `flat` (the same log, read whole): a filter, a sort, a grouping, a
//    pivot, find, and a profile on a flat column, each counting what the
//    file holds; the selection's summary and a grouping's totals.
// 6. `nested` (`nested-wide`-like lines written here, beside
//    `data/drop/nested-*.parquet`): a nested cell's text, its popover, and
//    its Row tab field's tree against the file's value (an object four
//    deep opened a twist at a time, 768 numbers), its twists kept on the
//    next row; a filter, find, a grouping's key, and a copy each reading
//    what the cell shows, a list's profile its lengths and an object's its
//    keys, a sort refused; a list of decimals a text column; a pivot keyed
//    by a nested column counting its row keys; a value past 10,000
//    characters cut in its cell and its popover, no Keep
//    or Leave out in its menu, its copy said, and a group's "Show rows" on
//    it answered in words; the same Parquet file's cell DuckDB's text, and
//    a grouping's key of it profiled as text.
// 7. `views` (the log): a view made, switched, and parked once the file is
//    in; another file opened mid-load leaving only its own tables; DuckDB
//    stopped mid-load (the file closes) and after the load with a sorted,
//    a grouped, and a parked view (each back, nothing arriving late twice).
// 8. `export` (the log): its view exported as CSV and as Parquet and read
//    back on native DuckDB, a nested value as its JSON text in both;
//    "Copy as SQL" run on native DuckDB to the same rows; the copied
//    context's lines, a nested column's type among them.
// 9. `kept` (the log): its views kept on the device and brought back when
//    it opens again, and a link to a view naming a late column, followed.
// 10. `phone`: at 390 px, a JSON Lines file opened, its facts in the views
//     list's head with no "Read it differently…", and its late columns'
//     notice.
// 11. `gzip` (the log, compressed): opened by the dialog, a drop, and the
//     bar, as one member, as two, under a name that doesn't say so, and
//     with zeros after its end, and the log itself named `.gz`, its late
//     columns and counts the log's, and what "Copy as SQL" adds for each;
//     an export's name; another file opened mid-load, a line that isn't
//     JSON partway and DuckDB's memory answered as full partway (each then
//     closed by DuckDB's stop, in its own reason's words), and DuckDB
//     stopped mid-load (the file closes), each leaving no unzipped chunk
//     with DuckDB; DuckDB
//     stopped after the load, and after one that stopped where the file
//     is cut: read again, with its rows and its words; its views kept, a
//     link followed, and none of them there for the log unzipped.
// 12. `ends` (the log, compressed and not): how a load that ends by itself
//     is said, in the notice, the log, the status bar, and the facts: a
//     line that isn't JSON, a file cut short, a part that can't be
//     unzipped, bytes after its end, a wrong checksum partway and at the end (a file of one chunk too), each once,
//     the late columns' notice after it; the unzipped size, never said
//     while it loads; a file's kept view that it doesn't fit now, said with
//     its end and its late columns, "Forget it" taking its own words
//     alone; a link offered while the file loads, there beside the end and
//     taken.
// 13. `bounds` (compressed files written here): a line with no end and a
//     line past DuckDB's 32 MiB, each stopped in its words with the rows
//     before it kept, the page drawing frames all the while.
// 14. `past` (written here): a file that unzips past 6 GB, stopped there in
//     its words, its rows kept, the bar answering and frames drawn while it
//     loads. The slowest here, most of a minute.
//
// Against the dev server by default (`just tycho dev`); pass the
// preview's URL for the release build. `nested` needs the nested test
// files (`just tycho nested-files nested-`). The load stopped at the
// load's memory limit is read by hand (`.claude/rules/tycho/jsonl.md`).
// Usage: node apps/tycho/perf/jsonl.ts [url] [--only cases,refusals,…] [--browsers chromium,firefox,webkit]

import { closeSync, existsSync, ftruncateSync, mkdtempSync, openSync, readFileSync, statSync, writeFileSync, writeSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync, zstdCompressSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserType, type ConsoleMessage, type Page, type Request } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED, type Expected } from '../data/jsonl-expected.ts';
import { answerTo } from './answers.ts';
import { uncompressed } from './compressed.ts';
import { firstPaintRequest } from './first-paint.ts';
import { panel } from './panels.ts';

const DATA = join(import.meta.dirname, '../data');
const CASES = join(DATA, 'fixtures-src/jsonl');
const DROP = join(DATA, 'drop');

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
url.searchParams.set('cells', '');
const flag = (name: string) => {
  const at = process.argv.findIndex((arg) => arg === `--${name}` || arg.startsWith(`--${name}=`));
  if (at < 0) return undefined;
  return process.argv[at]!.includes('=') ? process.argv[at]!.split('=')[1] : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',').filter(Boolean);
const only = list('only');
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !/^--(only|browsers)(=|$)/.test(arg));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only …] [--browsers …]`);
  process.exit(2);
}

const TIMEOUT = 60_000;
const LONG = 300_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** What the page logs because a scenario stopped DuckDB on purpose (as
 *  `perf/recovery.ts` lists them). */
const EXPECTED_ERRORS = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|EngineStopped|the engine stopped/;

/** The files written here; listed at the end and left there. */
const scratch = mkdtempSync(join(tmpdir(), 'tycho-jsonl-'));

// ------------------------------------------------------------ the files written here

/** A case's file as the page opens it: one file as it is; a file and its
 *  `-later` file as one, the first file's lines repeated after it until
 *  the later lines lie past the first chunk (1 MiB), so a later chunk
 *  brings them. `pad` is how many lines were repeated: a later line's row
 *  is its row in the two files, plus `pad`. */
interface CaseFile {
  path: string;
  first: number;
  pad: number;
}
function caseFile(files: string[]): CaseFile {
  const [first, later] = files.map((file) => readFileSync(join(CASES, file), 'utf8'));
  const lines = first!.split('\n').filter((line) => line.trim());
  if (later === undefined) return { path: join(CASES, files[0]!), first: lines.length, pad: 0 };
  const parts = [first!.endsWith('\n') ? first! : `${first}\n`];
  let bytes = parts[0]!.length;
  let pad = 0;
  while (bytes < 1.4 * (1 << 20)) {
    const line = `${lines[pad % lines.length]}\n`;
    parts.push(line);
    bytes += line.length;
    pad++;
  }
  parts.push(later);
  const path = join(scratch, `${files[0]!.replace('.jsonl', '')}+${files[1]!}`);
  writeFileSync(path, parts.join(''));
  return { path, first: lines.length, pad };
}

/** `bytes` as two gzip members, the second starting partway through a
 *  line. */
function joined(bytes: Buffer): Buffer {
  let half = bytes.length >> 1;
  while (bytes[half - 1] === 10) half++;
  return Buffer.concat([gzipSync(bytes.subarray(0, half)), gzipSync(bytes.subarray(half))]);
}
/** `gz`, its last trailer's checksum changed. */
function wrongChecksum(gz: Buffer): Buffer {
  const bytes = Buffer.from(gz);
  bytes[bytes.length - 8]! ^= 0xff;
  return bytes;
}
/** `gz` (one member, its header with no field), its first block of a kind
 *  that doesn't exist: nothing in it can be unzipped. */
function broken(gz: Buffer): Buffer {
  const bytes = Buffer.from(gz);
  bytes[10] = 0x07;
  return bytes;
}
/** A size as the page says it (`remote::mb`), under a GB. */
const sizeSaid = (bytes: number) => {
  if (bytes < 1000) return `${bytes} B`;
  const [value, unit] = bytes < 999_500 ? [bytes / 1e3, 'kB'] : [bytes / 1e6, 'MB'];
  return `${value < 9.95 ? value.toFixed(1).replace('.0', '') : value.toFixed(0)} ${unit}`;
};

/** The cases of `data/jsonl-expected.ts` the page reads (the crate's
 *  `crate/src/jsonl/check.rs` names each one's files; a read again's are
 *  `views`'), and the way each is opened. */
const PAGE_CASES: { name: string; files: string[] }[] = [
  { name: 'types', files: ['sniff.jsonl'] },
  { name: 'types, a time back to text', files: ['sniff.jsonl', 'times-later.jsonl'] },
  { name: 'keys', files: ['keys.jsonl', 'keys-later.jsonl'] },
  { name: 'type changes, text', files: ['type-changes.jsonl', 'type-changes-later.jsonl'] },
  { name: 'type changes, a decimal', files: ['type-changes.jsonl', 'type-changes-later-float.jsonl'] },
  { name: 'type changes, an object', files: ['type-changes.jsonl', 'type-changes-later-object.jsonl'] },
  { name: 'nested deep, a key inside it later', files: ['nested-deep.jsonl', 'keys-nested-later.jsonl'] },
  { name: 'nested lists', files: ['nested-lists.jsonl'] },
  { name: 'nested text', files: ['nested-text.jsonl'] },
  { name: 'nested empty', files: ['nested-empty.jsonl'] },
  { name: 'nulls, then text', files: ['nulls.jsonl', 'nulls-later.jsonl'] },
  { name: 'blank lines', files: ['lines-blank.jsonl'] },
  { name: 'words', files: ['words.jsonl'] },
  { name: 'words, later', files: ['words.jsonl', 'words-later.jsonl'] },
];

/** An evaluation log of `LOG_ROWS` lines (about 9 MiB, several chunks):
 *  its keys first appear and change type at known lines, and what each
 *  filter, grouping, and pivot below should count is counted as it's
 *  written. */
const LOG_ROWS = 60_000;
const LOG = {
  /** `n`'s one decimal, at this line (1-based): whole numbers before. */
  decimal: 38_035,
  /** `pending` is null through this line, then `p1`…`p6`. */
  pendingFrom: 30_001,
  /** `error` and `tool_calls` first appear from these lines on. */
  error: 40_006,
  tools: 45_002,
  /** `when` (ISO times of the `T` form) says "soon" here. */
  soon: 41_000,
  labels: ['refund', 'billing', 'login', 'export', 'other'],
};
interface LogCounts {
  timeout: number;
  tools: number;
  p1: number;
  /** Rows whose `at` falls on 2026-01-05 (UTC). */
  day: number;
  /** Distinct days `at` falls on. */
  days: number;
  /** Rows with label "refund". */
  refund: number;
  /** Rows whose message holds "twice". */
  twice: number;
  /** `n`'s sum, its decimal among it. */
  sum: number;
  pendings: number;
  /** The lines (1-based) `error` and `tool_calls` first appear in. */
  firstError: number;
  firstTools: number;
}
let logCounts: LogCounts | null = null;
function logFile(): { path: string; counts: LogCounts } {
  const path = join(scratch, 'eval-log.jsonl');
  if (existsSync(path) && logCounts) return { path, counts: logCounts };
  const counts: LogCounts = { timeout: 0, tools: 0, p1: 0, day: 0, days: 0, refund: 0, twice: 0, sum: 0, pendings: 0, firstError: 0, firstTools: 0 };
  const days = new Set<string>();
  const lines: string[] = [];
  const pendings = new Set<string>();
  for (let i = 1; i <= LOG_ROWS; i++) {
    const label = LOG.labels[i % 5]!;
    const at = new Date(Date.UTC(2026, 0, 5) + (i % 9) * 86_400_000 + (i % 1440) * 60_000);
    const iso = at.toISOString().replace('.000', '');
    const day = iso.slice(0, 10);
    days.add(day);
    if (day === '2026-01-05') counts.day++;
    const n = i === LOG.decimal ? 7.5 : i % 1000;
    counts.sum += n;
    if (label === 'refund') counts.refund++;
    const text = i % 7 === 0 ? 'I was charged twice this month' : 'Where do I change my address';
    if (i % 7 === 0) counts.twice++;
    const line: Record<string, unknown> = {
      id: `r-${i}`,
      model: `model-${'abc'[i % 3]}`,
      label,
      n,
      at: iso,
      when: i === LOG.soon ? 'soon' : iso,
      pending: i < LOG.pendingFrom ? null : `p${1 + (i % 6)}`,
      messages: [{ role: 'user', content: text }, { role: 'assistant', content: 'Thanks for writing. A charge that shows twice usually comes from a pending authorization beside the real charge.' }],
      meta: { lang: i % 2 ? 'en' : 'de', seats: i % 9 },
    };
    if (line.pending === 'p1') counts.p1++;
    if (line.pending) pendings.add(line.pending as string);
    if (i >= LOG.error && i % 3 === 0) {
      line.error = i % 2 ? 'timeout' : 'rate limited';
      counts.firstError ||= i;
      if (line.error === 'timeout') counts.timeout++;
    }
    if (i >= LOG.tools && i % 11 === 0) {
      line.tool_calls = [{ name: 'lookup', arguments: { query: `q${i}` } }];
      counts.firstTools ||= i;
      counts.tools++;
    }
    lines.push(JSON.stringify(line));
  }
  counts.days = days.size;
  counts.pendings = pendings.size;
  writeFileSync(path, `${lines.join('\n')}\n`);
  logCounts = counts;
  return { path, counts };
}

/** Nested values for `nested`: a few rows of an id, a key to group by, an
 *  object four deep, a list of objects, 768 numbers, an empty list beside
 *  a NULL, a list of decimals, and one value past 10,000 characters. */
const NESTED_ROWS = 8;
const EMBEDDING = Array.from({ length: 768 }, (_, k) => Math.round(Math.sin(k + 1) * 1e6) / 1e6);
function nestedFile(): { path: string; rows: Record<string, unknown>[] } {
  const rows = Array.from({ length: NESTED_ROWS }, (_, i) => ({
    id: i + 1,
    kind: i % 2 ? 'b' : 'a',
    deep: { customer: { plan: { limits: { seats: i, regions: i % 2 ? ['eu'] : ['us', 'eu'] } } } },
    calls: [{ name: 'lookup', arguments: { query: `q${i % 3}` } }, { name: 'reply', arguments: {} }],
    embedding: i === 0 ? EMBEDDING : EMBEDDING.slice(0, 4),
    empty: i % 2 ? [] : null,
    prices: [1.5, 2.25 + i, 3],
    tags: i % 3 === 0 ? ['x', 'y'] : i % 3 === 1 ? [] : null,
    long: i === 0 ? 'w'.repeat(12_000) : `short ${i}`,
    notes: i === 2 ? [{ text: 'z'.repeat(11_000) }] : [{ text: `note ${i}` }],
  }));
  const path = join(scratch, 'nested-values.jsonl');
  writeFileSync(path, `${rows.map((row) => JSON.stringify(row)).join('\n')}\n`);
  return { path, rows };
}

/** The files a refusal reads, written here, and what each must say. */
function refusalFiles(): [string, RegExp][] {
  const keys = readFileSync(join(CASES, 'keys.jsonl'));
  const write = (name: string, bytes: Buffer) => {
    writeFileSync(join(scratch, name), bytes);
    return join(scratch, name);
  };
  // Sparse: 6.1 GB that hold no bytes on the disk but the first few.
  const sparse = (name: string, first: Buffer) => {
    const path = join(scratch, name);
    if (existsSync(path)) return path;
    const fd = openSync(path, 'w');
    writeSync(fd, first);
    ftruncateSync(fd, 6_100_000_000);
    closeSync(fd);
    return path;
  };
  const huge = sparse('huge.jsonl', Buffer.alloc(0));
  const hugeZipped = sparse('huge-zipped.jsonl.gz', gzipSync(keys));
  const partial = Buffer.from('{"id":1,"text":"a first line of more than sixty-four bytes, so what is inside is told');
  return [
    [join(CASES, 'one-array.json'), /^one-array\.json is one JSON array\. Tycho reads JSONL: one object on each line\. Save it that way, then drop that file here\.$/],
    [join(CASES, 'one-array-one-line.json'), /^one-array-one-line\.json is one JSON array\. Tycho reads JSONL/],
    [join(CASES, 'one-object-pretty.json'), /^one-object-pretty\.json isn't JSONL\. Its first line isn't one whole object\. Tycho reads JSONL: one object on each line\.$/],
    [join(CASES, 'lines-not-json.jsonl'), /^lines-not-json\.jsonl isn't JSONL\. Its line 3 isn't JSON\./],
    [join(CASES, 'lines-not-objects.jsonl'), /^lines-not-objects\.jsonl isn't JSONL\. Some of its lines aren't objects\./],
    [join(CASES, 'names-case.jsonl'), /^names-case\.jsonl has keys that differ only by their case: (?=.*"Name")(?=.*"name")(?=.*"NAME").*Tycho can't show them all\.$/],
    [join(CASES, 'names-empty.jsonl'), /^names-empty\.jsonl has a key that is empty\. Tycho can't show it as a column\.$/],
    [write('keys.jsonl.zst', zstdCompressSync(keys)), /^keys\.jsonl\.zst is compressed with zstd\. Tycho reads gzip only\. Unzip it, then open the JSONL file inside\.$/],
    [write('events.parquet.gz', gzipSync(Buffer.from('PAR1\x15\x04\x15\x10', 'latin1'))), /^events\.parquet\.gz is a compressed Parquet file\. Unzip it, then open the Parquet file inside\.$/],
    [write('export.gz', gzipSync(keys)), /^export\.gz doesn't say what's inside\. Name it export\.csv\.gz or export\.jsonl\.gz, then open it\.$/],
    [write('twice.jsonl.gz', gzipSync(gzipSync(keys))), /^twice\.jsonl\.gz is compressed twice\. Unzip it once, then open the file inside\.$/],
    [write('cut.jsonl.gz', gzipSync(keys).subarray(0, 10)), /^cut\.jsonl\.gz ends early, before its first row\. It may not have been downloaded whole\.$/],
    [write('broken.jsonl.gz', broken(gzipSync(keys))), /^broken\.jsonl\.gz is damaged: nothing in it can be unzipped\.$/],
    [write('first-row.jsonl.gz', Buffer.concat([wrongChecksum(gzipSync(partial)), gzipSync(partial)])), /^first-row\.jsonl\.gz is damaged before the end of its first row\.$/],
    [write('first-row-more.jsonl.gz', Buffer.concat([gzipSync(partial), Buffer.from('left over')])), /^first-row-more\.jsonl\.gz goes on with bytes that aren't gzip before the end of its first row\.$/],
    [write('empty.jsonl.gz', gzipSync(Buffer.alloc(0))), /^empty\.jsonl\.gz is empty\.$/],
    [write('array.json.gz', gzipSync(readFileSync(join(CASES, 'one-array.json')))), /^array\.json\.gz is one JSON array\. Tycho reads JSONL/],
    [write('lines.jsonl.gz', gzipSync(readFileSync(join(CASES, 'lines-not-json.jsonl')))), /^lines\.jsonl\.gz isn't JSONL\. Its line 3 isn't JSON\./],
    [write('utf16-zipped.jsonl.gz', gzipSync(Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(keys.toString('utf8'), 'utf16le')]))), /^utf16-zipped\.jsonl\.gz isn't UTF-8 text\. It reads as UTF-16\./],
    [write('endless.jsonl.gz', gzipSync(Buffer.concat([Buffer.from('{"id":"'), Buffer.alloc(80 << 20, 'x')]))), /^endless\.jsonl\.gz starts with a line that runs on past 64\.0 MiB, the most Tycho unzips to find its end\.$/],
    [write('utf16.jsonl', Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(keys.toString('utf8'), 'utf16le')])), /^utf16\.jsonl isn't UTF-8 text\. It reads as UTF-16\./],
    [huge, /^huge\.jsonl is 6\.1 GB, too large: Tycho loads JSONL files up to 6\.0 GB, because it copies them into memory/],
    [hugeZipped, /^huge-zipped\.jsonl\.gz is 6\.1 GB, too large: Tycho loads JSONL files up to 6\.0 GB/],
  ];
}

// ------------------------------------------------------------ the page

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

interface Probe {
  state: string;
  name: string | null;
  rows: number | null;
  ingest: string | null;
  engine: string;
  notice: string | null;
  status: string | null;
  recovery: string;
  message: string | null;
}
interface DrawnCell {
  row: number;
  column: number;
  exact: string | null;
  shown: string | null;
}
interface Column {
  name: string;
  type: string;
  width?: number | null;
  hidden?: boolean;
}
interface Built {
  index: string | null;
  finished: string | null;
  waiting: string[];
  copy: string | null;
  building: string | null;
  groups: string | null;
}
interface ViewState {
  source: { name: string; kind?: string; rows?: number };
  columns: Column[];
  pinned?: number;
  filters?: { column: string }[];
  sort?: { column: string; direction?: string } | null;
}
interface TableProbe {
  rows: number;
  first: number;
  end: number;
  pending: number;
  failed: number;
  marked: number | null;
  selection: unknown;
  /** The cells' sideways scroll: a column's `x` is in the scrolled content. */
  scrollX?: number;
  popover: { cell: { row: number; column: number }; chars: number; cut: boolean } | null;
}
type CheckGlobal = {
  __tychoWorkbench?: Probe;
  __tychoView?: ViewState | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean; error?: string | null }[]; tasks: unknown[] };
  __tychoTable?: TableProbe;
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; pinned?: number; columns: { name: string; x: number; width: number; hidden: boolean; arrow?: { x: number; width: number } | null }[] };
  __tychoCells?: DrawnCell[];
  __tychoBuilt?: { views: Built[] };
  __tychoProfile?: { profiles: { column: string; profile: { stage: string; rows: number } | null; reading: boolean; failed: boolean }[] } | null;
  __tychoProfileAsk?: (columns: string[]) => void;
  __tychoBridge?: {
    query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
    registerFile(name: string, source: unknown): Promise<unknown>;
    dropFile(name: string): Promise<void>;
  };
  __tychoStopEngine?: () => void;
  __tychoGate?: (step: string) => void;
  __tychoCommand?: (text: string) => void;
  __tychoPin?: (n: number) => void;
  /** Each chunk's `CREATE` waits this long first, while set. */
  __checkSlowChunks?: number;
  /** DuckDB's memory is answered as past the load's budget, while set. */
  __checkFull?: boolean;
  /** The chunks' names registered with DuckDB and not dropped: a
   *  compressed file's, each of which holds its bytes in the tab. */
  __checkNames?: Set<string>;
  /** Every live region's text, each as it changed. */
  __checkSaid?: string[];
  /** The clipboard's writes, in order. */
  __checkCopied?: string[];
  /** The longest time between two frames since it was last read. */
  __checkGap?: number;
};

/** Before the page's scripts: the bridge wrapped as it's set (a chunk's
 *  `CREATE` slowed on ask), every live region's words kept, and every
 *  clipboard write kept. */
function instrument() {
  const g = globalThis as CheckGlobal;
  g.__checkSaid = [];
  g.__checkNames = new Set();
  // The names go with the worker that held them.
  const { terminate } = Worker.prototype;
  Worker.prototype.terminate = function () {
    g.__checkNames!.clear();
    terminate.call(this);
  };
  g.__checkCopied = [];
  // No save dialog: an export downloads, as where a browser has none.
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined });
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<CheckGlobal['__tychoBridge']>) {
      const { query } = given;
      given.query = async (...args) => {
        // wait: fixed, a chunk's CREATE slowed on ask, so steps land during the load
        if (g.__checkSlowChunks && /^CREATE TABLE tycho_csv\./.test(args[0])) await new Promise((resolve) => setTimeout(resolve, g.__checkSlowChunks));
        if (g.__checkFull && /^SELECT .*duckdb_memory\(\)/s.test(args[0]) && /\bbytes\b/.test(args[0])) args[0] = 'SELECT 2147483648::BIGINT AS bytes';
        return query.apply(given, args);
      };
      const { registerFile, dropFile } = given;
      given.registerFile = (name, source) => {
        if (/^tycho\/file-\d+-\d+b?\./.test(name)) g.__checkNames!.add(name);
        return registerFile.call(given, name, source);
      };
      given.dropFile = (name) => {
        g.__checkNames!.delete(name);
        return dropFile.call(given, name);
      };
      bridge = given;
    },
  });
  const clipboard = navigator.clipboard;
  if (clipboard) {
    const writeText = clipboard.writeText?.bind(clipboard);
    clipboard.writeText = async (text: string) => {
      g.__checkCopied!.push(text);
      return writeText?.(text).catch(() => undefined);
    };
    const write = clipboard.write?.bind(clipboard);
    clipboard.write = async (items: ClipboardItem[]) => {
      for (const item of items)
        if (item.types.includes('text/plain')) g.__checkCopied!.push(await (await item.getType('text/plain')).text());
      return write?.(items).catch(() => undefined);
    };
  }
  new MutationObserver(() => {
    for (const region of document.querySelectorAll('[aria-live], [role=status], [role=alert]')) {
      const text = (region as HTMLElement).innerText?.replace(/\s+/g, ' ').trim();
      if (text && !g.__checkSaid!.includes(text)) g.__checkSaid!.push(text);
    }
  }).observe(document, { subtree: true, childList: true, characterData: true });
}

/** A console error's text; Firefox's "JSHandle@…" named by its constructor. */
function said(message: ConsoleMessage): string | Promise<string> {
  const text = message.text();
  if (!text.startsWith('JSHandle@')) return text;
  return Promise.all(message.args().map((arg) => arg.evaluate((value) => (value as object | null)?.constructor?.name ?? String(value))))
    .then((names) => names.join(' '))
    .catch(() => text);
}

const probe = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench!);
const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const table = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
const heard = (page: Page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkSaid!]);
const copied = (page: Page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkCopied!]);
const waitProbe = (page: Page, test: string, timeout = TIMEOUT) =>
  page.waitForFunction(
    // A predicate over the probe, as text, made a function here and sent
    // as its source: the page's policy refuses a string it would evaluate.
    new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean,
    undefined,
    { timeout, polling: 50 },
  );
const typesOf = async (page: Page) => Object.fromEntries(((await view(page))?.columns ?? []).map((column) => [column.name, column.type]));
const namesOf = async (page: Page) => ((await view(page))?.columns ?? []).map((column) => column.name);
/** Polls `read` until `ok` holds, or `timeout`; the last value either way. */
async function until<T>(page: Page, read: (page: Page) => Promise<T>, ok: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await read(page);
    if (ok(value) || Date.now() > end) return value;
    // wait: poll
    await page.waitForTimeout(100);
  }
}

/** The log's entries, oldest first, each as its text. */
const entries = async (page: Page) => (await page.locator('#log li[data-entry]').allTextContents()).map((entry) => entry.replace(/\s+/g, ' ').trim());
async function openLog(page: Page): Promise<void> {
  await panel(page, 'log', true);
  await page.locator('#log [role=tab]', { hasText: 'Log' }).click();
  await page.waitForSelector('#log li[data-entry]', { timeout: STEP });
}

/** Waits until no task runs, nothing is counted or read, and the table
 *  has its viewport. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const w = g.__tychoWorkbench;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      const t = g.__tychoTable;
      const failed = g.__tychoViews?.views.find((v) => v.current)?.error;
      return (
        !!w &&
        w.recovery === 'running' &&
        w.ingest !== 'loading' &&
        g.__tychoViews!.tasks.length === 0 &&
        !/Counting|Filtering|Reading/.test(count) &&
        !/Filtering|Sorting|Reading/.test(w.status ?? '') &&
        (!!failed || (!!t && t.pending === 0))
      );
    },
    null,
    { timeout: LONG, polling: 100 },
  );
  await frames(page);
}
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

/** What the page answers to `line`, sent as typed in the bar
 *  (`answers.ts`). */
const command = (page: Page, line: string): Promise<string> => answerTo(page, line, LONG);

/** A file chosen in the first screen's dialog (`pick`), dropped (`drop`),
 *  or chosen from the bar's "Choose a file" row (`bar`), and read whole. */
type Way = 'pick' | 'drop' | 'bar';
async function open(page: Page, file: string, { wait = true, way = 'pick' as Way } = {}): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  // A file of the same name may be open already: this open's own frame.
  const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
  if (way === 'pick' && (await page.locator('#first [data-action=pick]').isVisible())) {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(file);
  } else if (way === 'bar') {
    await page.keyboard.press(`${MOD}+K`);
    const row = page.locator('#command-bar [data-action=pick]').first();
    await row.waitFor({ timeout: STEP });
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), row.click()]);
    await chooser.setFiles(file);
  } else await drop(page, file);
  if (!wait) return;
  const name = file.split('/').at(-1)!;
  await page.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: LONG });
  await waitProbe(page, `w.state === 'open' && w.name === ${JSON.stringify(name)} && w.ingest !== 'loading'`, LONG);
  await idle(page);
}
/** `file` dropped on the page, as a visitor drops one. */
async function drop(page: Page, file: string): Promise<void> {
  const input = await page.evaluateHandle(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.hidden = true;
    document.body.append(input);
    return input;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    const at = document.querySelector('canvas') ?? document.body;
    for (const type of ['dragenter', 'dragover', 'drop']) at.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
}

/** Row `row` (0-based) of the view brought into view, then what the table
 *  drew of it: each column's exact text, by name. */
async function rowAt(page: Page, row: number): Promise<Record<string, string | null>> {
  const t = await table(page);
  if (!t || row < t.first || row >= t.end - 1) {
    await command(page, `jump ${row + 1}`);
    await until(page, table, (t) => !!t && t.first <= row && row < t.end && t.pending === 0);
  }
  await frames(page);
  return page.evaluate((row) => {
    const g = globalThis as CheckGlobal;
    const columns = g.__tychoTableLayout!.columns;
    const out: Record<string, string | null> = {};
    for (const cell of g.__tychoCells ?? []) if (cell.row === row && columns[cell.column]) out[columns[cell.column]!.name] = cell.exact;
    return out;
  }, row);
}

/** Row `row`'s cells of `names`: those not drawn (past the page's right
 *  edge) read with every other column hidden, then shown again. */
async function cellsAt(page: Page, row: number, names: string[]): Promise<Record<string, string | null>> {
  const drawn = await rowAt(page, row);
  const missing = names.filter((name) => !(name in drawn));
  if (missing.length === 0) return drawn;
  const all = await namesOf(page);
  for (const name of missing) {
    await command(page, JSON.stringify({ hide: all.filter((other) => other !== name) }));
    await idle(page);
    drawn[name] = (await rowAt(page, row))[name] ?? null;
    await command(page, '{"show": "all"}');
    await idle(page);
  }
  return drawn;
}

/** The file's menu's "How it was read", each fact by its label; and
 *  whether it offers "Read it differently…". */
async function facts(page: Page): Promise<{ rows: Record<string, string>; editable: boolean; text: string }> {
  await page.click('#file-menu');
  await page.waitForSelector('[data-read-facts]', { timeout: STEP });
  const read = await page.evaluate(() => {
    const at = document.querySelector('[data-read-facts]')!;
    const rows: Record<string, string> = {};
    for (const row of at.querySelectorAll('[data-fact]')) rows[row.getAttribute('data-fact')!] = row.querySelector('dd')!.textContent!.trim();
    const menu = at.closest('[role=dialog]') as HTMLElement | null;
    return { rows, editable: !!at.querySelector('[data-read-open]'), text: (menu ?? (at as HTMLElement)).innerText.replace(/\s+/g, ' ') };
  });
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-facts]', { state: 'detached', timeout: STEP });
  return read;
}

let nextId = 1 << 22;
/** One value read by hand through `?bench`'s bridge, as its text. */
async function hand(page: Page, sql: string): Promise<string> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: true }).then(
        () => 'it answered',
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('read-hand:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`, nextId++] as const,
  );
  const value = message.match(/read-hand:([\s\S]*?):read-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read by hand: ${message.slice(0, 300)}`);
  return value;
}

/** The schemas of chunk tables DuckDB holds, once there are `count` or
 *  `STEP` has passed: a load replaced drops its own only once the chunk
 *  under way has answered. */
const schemasHeld = (page: Page, count: number) =>
  until(
    page,
    async (page) => (await hand(page, "SELECT string_agg(DISTINCT schema_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_csv'")).split(',').filter(Boolean),
    (schemas) => schemas.length === count,
  );

/** Nothing left held: the open file's one schema of chunk tables (none for
 *  none), every table in `tycho_view` one a view names, and each stored
 *  compressed. */
async function nothingHeld(page: Page, check: Check, when: string): Promise<void> {
  await idle(page).catch(() => undefined);
  const count = (await probe(page)).ingest !== null ? 1 : 0;
  const schemas = await schemasHeld(page, count);
  check(`${when}: one schema of chunk tables, the file's`, schemas.length === count, schemas.join(', ') || 'none');
  const tables = (await hand(page, "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'")).split(',').filter(Boolean);
  const named = await page.evaluate(() =>
    (globalThis as CheckGlobal).__tychoBuilt!.views.flatMap((built) => [built.copy, built.index, built.finished, built.building, built.groups, ...built.waiting]).filter((name): name is string => !!name),
  );
  const strayTables = tables.filter((table) => !named.some((name) => name.split('.').at(-1) === table));
  check(`${when}: no table in tycho_view that no view names`, strayTables.length === 0, strayTables.join(', ') || `${tables.length} held, each named`);
  const { tables: read, loose } = await uncompressed((sql) => hand(page, sql));
  check(`${when}: every table is stored compressed`, loose.length === 0, loose.join(', ') || `${read} read`);
}

// ------------------------------------------------------------ the scenarios

/** A drawn cell's exact text against DuckDB's text of the value: the
 *  same, or, in a column of numbers (`type`), the same number (a float's
 *  shortest text, `7` for `7.0`). A text column is compared exactly, so a
 *  lost leading zero (`02134`) fails. */
const NUMERIC = /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|FLOAT|DOUBLE|DECIMAL)/;
// The table's word for NaN is "NaN", DuckDB's text of it "nan".
const same = (drawn: string | null | undefined, value: string | null, type?: string) =>
  drawn === value ||
  (type === 'DOUBLE' && drawn === 'NaN' && value === 'nan') ||
  (value === null && drawn === 'NULL') ||
  (!!type && NUMERIC.test(type) && drawn !== null && drawn !== undefined && value !== null && Number(drawn) === Number(value));
const rowSaid = (row: number) => row.toLocaleString('en-US');

/** `file` compressed, each case another way in turn: one member, two that
 *  part mid-line, and one under the file's own ending. */
function zippedCase(file: CaseFile, at: number): CaseFile {
  const bytes = readFileSync(file.path);
  const name = file.path.split('/').at(-1)!;
  const [as, gz] = ([[`one-${name}.gz`, gzipSync(bytes)], [`joined-${name}.gz`, joined(bytes)], [`misnamed-${name}`, gzipSync(bytes)]] as const)[at % 3]!;
  writeFileSync(join(scratch, as), gz);
  return { ...file, path: join(scratch, as) };
}

const zippedCases = (page: Page, check: Check) => cases(page, check, true);
async function cases(page: Page, check: Check, zipped = false): Promise<void> {
  const ways: Way[] = ['pick', 'drop', 'bar'];
  for (const [at, { name, files }] of PAGE_CASES.entries()) {
    const expected: Expected = EXPECTED[name]!;
    const plain = caseFile(files);
    const file = zipped ? zippedCase(plain, at) : plain;
    const way = ways[at % ways.length]!;
    await open(page, file.path, { way });
    if (zipped) await noChunkHeld(page, check, file.path.split('/').at(-1)!);
    const where = (row: number) => (row < file.first ? row : row + file.pad);
    const w = await probe(page);
    if (expected.rows !== undefined) check(`${name} (${way}): its rows`, w.rows === expected.rows + file.pad, `${w.rows}, expected ${expected.rows + file.pad}`);
    if (expected.names) check(`${name}: its columns, in order`, JSON.stringify(await namesOf(page)) === JSON.stringify(expected.names), (await namesOf(page)).join(', '));
    const types = await typesOf(page);
    const wrong = Object.entries(expected.types ?? {}).filter(([column, type]) => types[column] !== type);
    check(`${name}: each column's type`, wrong.length === 0, wrong.map(([column, type]) => `${column} ${types[column] ?? 'missing'}, expected ${type}`).join('; ') || 'as the case says');
    const byRow = new Map<number, [string, string | null][]>();
    for (const [key, value] of Object.entries(expected.cells ?? {})) {
      const [row, ...column] = key.split('.');
      const r = where(Number(row));
      byRow.set(r, [...(byRow.get(r) ?? []), [column.join('.'), value]]);
    }
    const misses: string[] = [];
    for (const [row, cells] of [...byRow].sort(([a], [b]) => a - b)) {
      const drawn = await cellsAt(page, row, cells.map(([column]) => column));
      for (const [column, value] of cells) if (!same(drawn[column], value, types[column])) misses.push(`row ${row + 1} ${column}: ${JSON.stringify(drawn[column])}, expected ${JSON.stringify(value)}`);
    }
    check(`${name}: its cells as the case's values`, misses.length === 0, misses.join('; ') || `${Object.keys(expected.cells ?? {}).length} cells`);
    const read = await facts(page);
    check(`${name}: its facts say JSONL, with nothing to correct`, read.rows['Read as'] === 'JSONL, one object on each line' && !read.editable, JSON.stringify(read.rows));
    const size = read.rows['Compressed with gzip'];
    check(`${name}: its unzipped size ${zipped ? 'among its facts' : 'not said'}`, size === (zipped ? `${sizeSaid(statSync(plain.path).size)} unzipped` : undefined), `${size}`);
    if (expected.words) {
      const named = read.rows['Numbers, NaN and Infinity read from text'];
      check(`${name}: its facts name the numbers NaN and Infinity were read into`, named === expected.words.join(', '), JSON.stringify(read.rows));
    }
    for (const [column, row] of expected.late ?? []) {
      const label = Object.keys(read.rows).find((label) => label.startsWith(`First appear`) && label.endsWith(`at row ${rowSaid(where(row) + 1)}`));
      check(`${name}: ${column} said to first appear at its row`, !!label && read.rows[label]!.split(', ').includes(column), JSON.stringify(read.rows));
    }
    for (const [column, type] of expected.widened ?? []) {
      const what = type === 'DOUBLE' ? 'Decimals' : 'Text';
      check(`${name}: ${column} said to be ${what.toLowerCase()} from a row on`, Object.entries(read.rows).some(([label, value]) => label.startsWith(`${what} from row`) && value.split(', ').includes(column)), JSON.stringify(read.rows));
    }
    if (name === 'words') {
      // An infinite date is a value a filter takes, and a group's key.
      const kept = async () => (await idle(page), (await table(page))?.rows);
      const said = await command(page, 'filter until = infinity');
      const filtered = await kept();
      check('an infinite date filtered to: its 2 rows', filtered === 2, `${filtered} rows; ${said}`);
      await command(page, 'clear filters');
      await opensView(page, 'group until');
      const opened = await opensView(page, 'rows infinity');
      const shown = await kept();
      check("and its group's rows opened", shown === 2, `${shown} rows; ${opened}`);
    }
  }
  await nothingHeld(page, check, 'after the cases');
}

async function refusals(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  let registered = 0;
  page.on('console', () => undefined);
  for (const [file, words] of refusalFiles()) {
    const name = file.split('/').at(-1)!;
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(file);
    await waitProbe(page, `(w.notice ?? w.message ?? '').startsWith(${JSON.stringify(name)})`, TIMEOUT).catch(() => null);
    const w = await probe(page);
    const line = w.notice ?? w.message ?? '';
    const drawn = (await page.locator('#first').innerText()).replace(/\s+/g, ' ');
    check(`${name} refused on the first screen in its words`, words.test(line) && drawn.includes(line) && w.state !== 'open', line || `nothing said (${w.state})`);
    registered += Number(await hand(page, "SELECT count(*) FROM duckdb_tables() WHERE database_name = 'tycho_csv'"));
  }
  check('nothing kept of any of them', registered === 0, `${registered} chunk tables`);
}

async function held(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  // Dropped as the page shows its first frame, before DuckDB is locked.
  await waitMark(page, 'gpui:first-frame', 0, TIMEOUT);
  const locked = await page.evaluate(() => performance.getEntriesByName('tycho:engine-locked').length > 0);
  await drop(page, path);
  const w = await until(page, probe, (w) => w.state === 'opening' || w.state === 'open', STEP);
  check('a file dropped before DuckDB is locked is held, shown as opening', !locked && (w.state === 'opening' || w.state === 'open'), `${locked ? 'locked before the drop; ' : ''}${w.state}`);
  await waitProbe(page, `w.state === 'open' && w.ingest !== 'loading'`, LONG);
  await idle(page);
  check('and opens once DuckDB is locked, every row read', (await probe(page)).rows === LOG_ROWS, `${(await probe(page)).rows} rows`);
  check('its error column counts the file\'s', counts.timeout > 0, `${counts.timeout} timeouts written`);
  await nothingHeld(page, check, 'after the held file');
}

/** Where `name`'s header and cells are, in the page's pixels. */
async function place(page: Page, name: string) {
  const l = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    const layout = g.__tychoTableLayout!;
    const scrollX = g.__tychoTable?.scrollX ?? 0;
    return {
      ...layout,
      left: layout.left + canvas.left,
      top: layout.top + canvas.top,
      columns: layout.columns.map((c, at) => ({ ...c, x: c.x - (at < (layout.pinned ?? 0) ? 0 : scrollX) })),
    };
  });
  const at = l.columns.findIndex((c) => c.name === name);
  if (at < 0) throw new Error(`no column ${name} drawn: ${l.columns.map((c) => c.name).join(', ')}`);
  const c = l.columns[at]!;
  return {
    index: at,
    // Past its icon, which opens its menu, as table.ts presses a header.
    header: { x: l.left + c.x + c.width / 2 + 10, y: l.top - l.rowHeight / 2 },
    arrow: c.arrow ? { x: l.left + c.x + c.arrow.x + c.arrow.width / 2 } : null,
    cell: (row: number) => ({ x: l.left + c.x + Math.min(30, c.width / 2), y: l.top + l.rowHeight * (row + 0.5) }),
  };
}
/** Where `aim` says to press, once it says the same two frames apart and
 *  that point is the canvas: just after a file opens, the toolbar's row
 *  moves the canvas down, and a place read before then is the toolbar. */
async function settled(page: Page, aim: () => Promise<{ x: number; y: number }>): Promise<{ x: number; y: number }> {
  for (const end = Date.now() + STEP; Date.now() < end; ) {
    const at = await aim();
    await frames(page);
    const again = await aim();
    if (at.x === again.x && at.y === again.y && (await page.evaluate(([x, y]) => document.elementFromPoint(x!, y!)?.tagName === 'CANVAS', [at.x, at.y]))) return at;
  }
  throw new Error('the place to press never settled on the canvas');
}
/** A press at `at`, once that point is the canvas and the pointer has
 *  rested two frames there (`.claude/rules/perf-harness.md`). */
async function pressAt(page: Page, at: { x: number; y: number }, options: { button?: 'right'; shift?: boolean } = {}): Promise<void> {
  await page.waitForFunction(([x, y]) => document.elementFromPoint(x!, y!)?.tagName === 'CANVAS', [at.x, at.y], { timeout: STEP });
  await page.mouse.move(at.x, at.y);
  await frames(page);
  if (options.shift) await page.keyboard.down('Shift');
  await page.mouse.click(at.x, at.y, { button: options.button ?? 'left' });
  if (options.shift) await page.keyboard.up('Shift');
  // wait: fixed, past the double press's 400 ms, so the next press is a first
  await page.waitForTimeout(450);
}
const slow = (page: Page, ms: number) => page.evaluate((ms) => ((globalThis as CheckGlobal).__checkSlowChunks = ms), ms);
const noticeText = (page: Page) => page.evaluate(() => document.querySelector('[data-notice] [data-notice-text]')?.textContent ?? document.querySelector('[data-notice]')?.textContent ?? '');
/** The Row tab's fields, by name: each one's text. */
const rowFields = (page: Page) =>
  page.evaluate(() =>
    Object.fromEntries(
      [...document.querySelectorAll('#row-view [data-field]')].map((field) => [
        (field.getAttribute('aria-label') ?? '').replace(/, hidden in the table$/, ''),
        (field as HTMLElement).innerText,
      ]),
    ),
  );
/** Why `step` waits while the file loads (`table::still_loading`). */
const loadingWords = (step: string): string => `Still loading. You can ${step} when it's done.`;
/** Each verb that waits, and the step its refusal names. */
const WAITS: [line: string, step: string][] = [
  ['filter label = refund', 'sort and filter'],
  ['sort n', 'sort and filter'],
  ['export jsonl', 'export'],
  ['export csv', 'export'],
  ['sql', 'copy the SQL'],
  ['group label', 'group'],
  ['duplicates label', 'find duplicates'],
  ['nulls n', 'ask about columns'],
  ['distinct label', 'ask about columns'],
  ['top label', 'ask about columns'],
];

async function late(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  // Each chunk held until the steps below are taken.
  await slow(page, 5000);
  await open(page, path, { wait: false });
  await waitProbe(page, "w.state === 'open' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await openLog(page);
  // While it loads: each step refused in its words.
  const others: string[] = [];
  for (const [line, step] of WAITS) {
    const said = await command(page, line);
    if (said !== loadingWords(step)) others.push(`${line}: ${said}`);
  }
  check(`while it loads, each of ${WAITS.length} commands refused, its step named`, others.length === 0, others.join(' | '));
  const viewsBefore = (await views(page)).length;
  // Each press's refusal is a notice of its own: any up is dismissed
  // first, so none lingers from the step before.
  const pressed = async (press: () => Promise<void>): Promise<string> => {
    if (await page.$('[data-notice]')) {
      await page.locator('[data-notice] button[aria-label=Dismiss]').click();
      await page.waitForSelector('[data-notice]', { state: 'detached', timeout: STEP });
    }
    await press();
    return until(page, noticeText, (text) => /Still loading/.test(text));
  };
  const newView = (item: RegExp) => async () => {
    await page.click('section[aria-label=Views] [data-new-view]');
    await page.locator('[data-plus-menu] [role=menuitem]').filter({ hasText: item }).click();
  };
  await panel(page, 'columns', true);
  for (const [what, item] of [['New view of all rows', /^New view of all rows/], ['Duplicate', /^Duplicate/]] as const) {
    const said = await pressed(newView(item));
    check(`and "${what}" pressed`, said.includes(loadingWords('add a view')) && (await views(page)).length === viewsBefore, said);
  }
  const arrowSaid = await pressed(async () => {
    // The first column's, drawn whole with both panels open.
    const { header, arrow } = await place(page, 'id');
    if (!arrow) throw new Error('no sort arrow on "id"');
    await pressAt(page, { x: arrow.x, y: header.y });
  });
  check("and a header's sort arrow pressed", arrowSaid.includes(loadingWords('sort and filter')) && !(await view(page))?.sort, arrowSaid);
  await page.keyboard.press('Escape');
  await page.click('[data-share-open]');
  await page.click('#share [data-share=sql]');
  const sqlLine = await until(page, () => page.textContent('#share [data-share=sql] [data-share-line]').then((t) => t ?? ''), (t) => /still loading/i.test(t)).catch(() => '');
  const sqlSaid = sqlLine || (await noticeText(page));
  check('and "Copy as SQL" pressed, in its own words', /Still loading\. You can copy the SQL when it's done\./.test(sqlSaid), sqlSaid);
  // The refusal's log entry is drawn after Share's line.
  const lastEntry = () => page.evaluate(() => document.querySelector('#log li[data-entry]:last-child')?.textContent ?? '');
  await until(page, lastEntry, (text) => /copy the SQL/.test(text));
  await page.keyboard.press('Escape');
  const read = await command(page, 'read n as text');
  check('`read` on a JSONL file answered in its own words', /read corrects how a CSV is read, and "eval-log\.jsonl" is a JSONL file: JSON writes each value's type, so how it was read is shown under its name, not corrected\./.test(read), read);
  // What a late column meets at the load's end: hidden and pinned
  // columns, a range of columns selected, a popover, the Row tab.
  await command(page, 'hide model');
  await command(page, 'pin id');
  // The Row tab on row 1, a range of columns selected, and a popover open
  // on a cell its column cuts (messages, narrower than its text).
  await pressAt(page, (await place(page, 'id')).cell(0));
  await page.locator('#log [role=tab]', { hasText: 'Row' }).click();
  await page.waitForSelector('#row-view [data-field]', { timeout: STEP });
  const fieldsBefore = Object.keys(await rowFields(page));
  // To messages by the arrow keys (it lies past the page's right edge),
  // then Enter: its text is cut, so the popover opens.
  await pressAt(page, (await place(page, 'id')).cell(0));
  const shownNames = (await namesOf(page)).filter((name) => name !== 'model');
  for (let k = shownNames.indexOf('id'); k < shownNames.indexOf('messages'); k++) await page.keyboard.press('ArrowRight');
  await frames(page);
  await page.keyboard.press('Enter');
  const popoverBefore = JSON.stringify((await until(page, table, (t) => !!t?.popover))?.popover?.cell ?? null);
  const loading = await probe(page);
  check('these steps taken while it still loads', loading.ingest === 'loading', `${loading.ingest} at ${loading.rows} rows: slow the chunks more`);
  await slow(page, 0);
  await waitProbe(page, "w.ingest !== 'loading'", LONG);
  await idle(page);
  // At the load's end.
  const names = await namesOf(page);
  check('the late keys given once, as the last columns, in the order they first appear', names.slice(-2).join(', ') === 'error, tool_calls' && names.filter((n) => n === 'error').length === 1, names.join(', '));
  const notice = await until(page, noticeText, (text) => /appeared after the first lines/.test(text));
  check('one notice naming them', notice === '2 keys appeared after the first lines and were added as columns: error, tool_calls.', notice);
  await openLog(page);
  const log = await entries(page);
  check('one log entry naming them', log.filter((entry) => entry.startsWith('2 columns added: error, tool_calls')).length === 1, log.filter((entry) => /columns? added/.test(entry)).join(' | ') || log.slice(-3).join(' | '));
  check('the decimal among whole numbers said in the log', log.some((entry) => /^"n" is shown as decimalsA value after row [\d,]+ isn't a whole number\./.test(entry)), log.filter((entry) => /^"n" /.test(entry)).join(' | ') || 'none');
  check('a time column falling back to text said in the log', log.some((entry) => /^"when" is shown as textA value after row [\d,]+ isn't a time\./.test(entry)), log.filter((entry) => /^"when" /.test(entry)).join(' | ') || 'none');
  check('a key null through the first chunk said once it has values', log.some((entry) => /^"pending" is read as textThe first lines hold no value of it\./.test(entry)), log.filter((entry) => /^"pending" /.test(entry)).join(' | ') || 'none');
  const after = await view(page);
  check('the hidden column still hidden, the pinned one still pinned', after?.columns.find((c) => c.name === 'model')?.hidden === true && after?.pinned === 1, JSON.stringify({ model: after?.columns.find((c) => c.name === 'model'), pinned: after?.pinned }));
  // As decided ("Scope", 2026-12-20, a late key…): what a CSV's widened
  // column does, once: an open popover closed, the Row tab's row let go.
  check('the popover open on a cut cell closed once at the load\'s end', popoverBefore !== 'null' && (await table(page))?.popover === null, `${popoverBefore} → ${JSON.stringify((await table(page))?.popover?.cell ?? null)}`);
  await pressAt(page, (await place(page, 'id')).cell(0));
  await page.locator('#log [role=tab]', { hasText: 'Row' }).click();
  const fieldsAfter = Object.keys(await until(page, rowFields, (f) => 'error' in f));
  check('the Row tab, a cell pressed again, holds the late fields', fieldsAfter.includes('error') && fieldsAfter.includes('tool_calls') && !fieldsBefore.includes('error'), `${fieldsBefore.join(', ')} → ${fieldsAfter.join(', ')}`);
  const read2 = await facts(page);
  const rows = read2.rows;
  check("the file's facts: JSONL, its nested keys, its times from ISO text, nothing to correct", rows['Read as'] === 'JSONL, one object on each line' && /messages/.test(rows['Nested, kept as JSON'] ?? '') && /tool_calls/.test(rows['Nested, kept as JSON'] ?? '') && rows['Times, read from ISO text'] === 'at' && !read2.editable, JSON.stringify(rows));
  check("the facts: each late key's row", rows[`First appears at row ${rowSaid(counts.firstError)}`] === 'error' && rows[`First appears at row ${rowSaid(counts.firstTools)}`] === 'tool_calls', JSON.stringify(rows));
  check('the facts: the decimals and the text from a row on', Object.entries(rows).some(([l, v]) => /^Decimals from row [\d,]+ on$/.test(l) && v === 'n') && Object.entries(rows).some(([l, v]) => /^Text from row [\d,]+ on$/.test(l) && v.split(', ').includes('when')), JSON.stringify(rows));
  check('the facts head: JSONL', /^eval-log\.jsonl JSONL · 60,000 rows/.test(read2.text), read2.text.slice(0, 80));
  const status = (await page.locator('footer').first().innerText()).replace(/\s+/g, ' ');
  check('the status bar says JSONL', /JSONL · 60,000 rows · 11 columns/.test(status), status);
  // The profile's line for a late column.
  await panel(page, 'columns', true);
  await page.click('#columns button[data-column]:is([aria-label="error"], [aria-label^="error, "])');
  const first = await until(page, () => page.textContent('#columns [data-profile="error"] [data-first]').catch(() => ''), (t) => !!t);
  check("a late column's profile says the row it first appears in", first === `First appears at row ${rowSaid(counts.firstError)}; empty before.`, first ?? '');
  // The Engine tab.
  await page.locator('#log [role=tab]', { hasText: 'Engine' }).click();
  const engine = await until(page, () => page.locator('[data-engine-row]').allInnerTexts(), (rows) => rows.some((row) => /JSONL/.test(row)));
  check('the Engine tab says DuckDB keeps the rows as JSONL', engine.some((row) => /The file's rows, as DuckDB keeps JSONL/.test(row) && /A JSONL file has no index to read by/.test(row)), engine.join(' | '));
  await page.locator('#log [role=tab]', { hasText: 'Log' }).click();
  // Filters on what the file holds once it's in.
  await command(page, 'filter error = timeout');
  await idle(page);
  check('a late column filtered: the rows the file holds', (await table(page))?.rows === counts.timeout, `${(await table(page))?.rows} of ${counts.timeout}`);
  await command(page, 'clear filters');
  await command(page, 'filter pending = p1');
  await idle(page);
  check('a key null through the first chunk filtered once its values come', (await table(page))?.rows === counts.p1, `${(await table(page))?.rows} of ${counts.p1}`);
  await command(page, 'clear filters');
  await command(page, '{"filter": {"column": "at", "period": "day", "op": "=", "value": "2026-01-05"}}');
  await idle(page);
  check('a T-form timestamp filtered by its day', (await table(page))?.rows === counts.day, `${(await table(page))?.rows} of ${counts.day}`);
  await command(page, 'clear filters');
  await opensView(page, 'group at by day');
  check('and grouped by its day', (await table(page))?.rows === counts.days, `${(await table(page))?.rows} groups of ${counts.days}`);
  const said = await heard(page);
  check('the live regions said the late columns', said.some((text) => /appeared after the first lines/.test(text) || /columns? added/.test(text)), said.slice(-5).join(' | '));
  // A range of columns selected while it loads (the Row tab shows none
  // for a range): kept as the late columns are given.
  await slow(page, 5000);
  await open(page, path, { wait: false, way: 'drop' });
  await waitProbe(page, "w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await pressAt(page, await settled(page, async () => (await place(page, 'label')).header));
  await pressAt(page, await settled(page, async () => (await place(page, 'n')).header), { shift: true });
  const range = await until(page, table, (t) => JSON.stringify(t?.selection ?? null).includes('columns'));
  const rangeBefore = JSON.stringify(range?.selection ?? null);
  const stillLoading = (await probe(page)).ingest === 'loading';
  await slow(page, 0);
  await waitProbe(page, "w.ingest !== 'loading'", LONG);
  await idle(page);
  check('a range of columns selected while it loads is cleared once, as the late columns are given (as decided)', stillLoading && rangeBefore.includes('columns') && (await table(page))?.selection == null, `${stillLoading ? '' : 'loaded before the press; '}${rangeBefore} → ${JSON.stringify((await table(page))?.selection ?? null)}`);
  await nothingHeld(page, check, 'after the late columns');
}

const findText = (page: Page) => page.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? '');
/** The selection's readout: each figure's exact value, by its name. */
const readout = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('[data-readout]');
    if (!at) return null;
    const figures: Record<string, string> = {};
    for (const figure of at.querySelectorAll<HTMLElement>('[data-figure]')) figures[figure.dataset.figure!] = figure.getAttribute('title') ?? figure.lastElementChild?.textContent ?? '';
    return { figures, ring: !!at.querySelector('svg.animate-spin'), text: (at as HTMLElement).innerText };
  });
/** The profile drawn in the column list: its top values, its line, and the
 *  line under the values (a list's lengths, with no values over it). */
const profileOf = (page: Page, name: string) =>
  page.evaluate((name) => {
    const at = document.querySelector(`#columns [data-profile="${name}"]`);
    if (!at) return null;
    return { stage: at.getAttribute('data-stage') ?? '', top: [...at.querySelectorAll('[data-top]')].map((span) => span.textContent ?? ''), line: at.querySelector('[data-line]')?.textContent ?? '', topLine: at.querySelector('[data-top-line]')?.textContent ?? '' };
  }, name);
async function profile(page: Page, name: string) {
  await panel(page, 'columns', true);
  await page.click(`#columns button[data-column]:is([aria-label="${name}"], [aria-label^="${name}, "])`);
  return until(page, (p) => profileOf(p, name), (d) => d?.stage === 'exact' && d.topLine !== '' && !/reading/.test(d.line), TIMEOUT);
}
const totals = (page: Page) => page.evaluate(() => [...document.querySelectorAll<HTMLElement>('#totals [data-total]')].map((cell) => cell.dataset.total ?? ''));
async function showView(page: Page, name: string): Promise<void> {
  const target = (await views(page)).find((v) => v.name === name);
  if (!target) throw new Error(`no view "${name}" in ${(await views(page)).map((v) => v.name).join(', ')}`);
  if (!target.current) {
    await panel(page, 'columns', true);
    await page.evaluate(() => delete (globalThis as CheckGlobal).__tychoCells);
    await page.click(`section[aria-label=Views] li[data-view="${target.id}"] [data-view-name]`);
    await until(page, views, (v) => v.some((view) => view.current && view.name === name));
  }
  await idle(page);
}

/** Runs `line`, a step that opens a view of its own, and waits for that
 *  view in front and at rest. */
async function opensView(page: Page, line: string): Promise<string> {
  const before = (await views(page)).length;
  const answer = await command(page, line);
  await until(page, views, (v) => v.length > before && !!v.at(-1)!.current, TIMEOUT);
  await idle(page);
  return answer;
}

async function flat(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  await open(page, path);
  await command(page, 'filter label = refund');
  await idle(page);
  check('a filter on a flat column: the rows the file holds', (await table(page))?.rows === counts.refund, `${(await table(page))?.rows} of ${counts.refund}`);
  await command(page, 'clear filters');
  await command(page, 'sort n desc');
  await idle(page);
  const top = await rowAt(page, 0);
  check('a sort on a flat column', same(top['n'], '999', (await typesOf(page))['n']), JSON.stringify(top['n']));
  await command(page, 'clear sort');
  await idle(page);
  await pressAt(page, (await place(page, 'label')).cell(0));
  await page.keyboard.press(`${MOD}+F`);
  await page.locator('#find input').focus();
  await page.keyboard.type('charged');
  const found = await until(page, findText, (text) => /^[\d,]+ match(es)?$/.test(text), TIMEOUT);
  check('find in a nested column: each cell that holds the word (charged)', found === `${counts.twice.toLocaleString('en-US')} matches`, found);
  await page.keyboard.press('Escape');
  const shown = await profile(page, 'label');
  check("a flat column's profile: its top values", shown?.top.length === 5 && LOG.labels.every((label) => shown.top.includes(label)), JSON.stringify(shown));
  // The selection's summary of a column.
  await pressAt(page, (await place(page, 'n')).header);
  const summary = await until(page, readout, (r) => !!r && !r.ring && Object.values(r.figures).some((v) => Math.abs(Number(v.replaceAll(',', '')) - counts.sum) < 1e-6), TIMEOUT);
  check("the selection's summary of n holds its sum, the decimal among it", !!summary && Object.values(summary.figures).some((v) => Math.abs(Number(v.replaceAll(',', '')) - counts.sum) < 1e-6), JSON.stringify(summary?.figures ?? null));
  await opensView(page, 'group label sum(n)');
  check('a grouping on a flat column: its groups', (await table(page))?.rows === 5, `${(await table(page))?.rows} groups`);
  const sums = await until(page, totals, (cells) => cells.some((cell) => /^All 5 groups$/.test(cell)) && cells.length > 2, TIMEOUT);
  check("the grouping's totals row", sums.some((cell) => Math.abs(Number(cell.replaceAll(',', '')) - counts.sum) < 1e-6) && sums.includes(LOG_ROWS.toLocaleString('en-US')), sums.join(' | '));
  await showView(page, 'All rows');
  await opensView(page, 'group label across pending');
  const columns = await namesOf(page);
  const spread = columns.slice(columns.indexOf('count') + 1);
  check('a pivot across a key null through the first chunk: a column a value and NULL', (await table(page))?.rows === 5 && spread.length === counts.pendings + 1, `${(await table(page))?.rows} rows; ${spread.join(', ')}`);
  await nothingHeld(page, check, 'after the flat columns');
}

const SHOW_CUT = "This group's key is longer than the 10,000 characters Tycho holds of it, so its rows can't be shown from here.";
const COPY_CUT = 'Copied, with a value cut: Tycho holds the first 10,000 characters of a nested value, so a longer one is copied as its start.';
const MOST_CHARS = 10_000;
/** A cell's copy as a spreadsheet takes it: a value holding a quote is
 *  quoted, its quotes doubled. */
const unquoted = (text: string | undefined) => {
  const line = text?.replace(/\r?\n$/, '');
  return line && /^".*"$/s.test(line) ? line.slice(1, -1).replaceAll('""', '"') : line;
};
async function menuText(page: Page): Promise<string> {
  await page.waitForSelector('[data-menu]', { timeout: STEP });
  return (await page.locator('[data-menu]').last().textContent()) ?? '';
}
async function runItem(page: Page, label: RegExp): Promise<void> {
  await page.locator('[data-menu]').last().getByRole('menuitem').filter({ hasText: label }).first().click();
  await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP }).catch(() => undefined);
}
/** Row `row`'s cell of `name` made the active one: row `row`'s first
 *  cell pressed, then the arrow keys to `name`, which scrolls it into
 *  view; where it's drawn then. */
async function activate(page: Page, name: string, row: number): Promise<{ x: number; y: number }> {
  await rowAt(page, row);
  // A column drawn whole in the canvas now, pressed at that row.
  const start = await page.evaluate((row) => {
    const g = globalThis as CheckGlobal;
    const layout = g.__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    const scrollX = g.__tychoTable?.scrollX ?? 0;
    const xOf = (c: { x: number }, at: number) => canvas.left + layout.left + c.x - (at < (layout.pinned ?? 0) ? 0 : scrollX);
    const at = layout.columns.findIndex((c, at) => !c.hidden && c.width > 0 && xOf(c, at) >= canvas.left + layout.left && xOf(c, at) + c.width <= canvas.right - 20);
    const column = layout.columns[at]!;
    return { x: xOf(column, at) + Math.min(30, column.width / 2), y: canvas.top + layout.top + layout.rowHeight * (row - g.__tychoTable!.first + 0.5) };
  }, row);
  await pressAt(page, start);
  const places = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTableLayout!.columns.map((c) => c.name));
  const head = ((await table(page))?.selection as { head?: [number, number] } | null)?.head;
  if (!head) throw new Error(`no active cell after a press at row ${row + 1}`);
  const delta = places.indexOf(name) - head[1];
  for (let k = 0; k < Math.abs(delta); k++) await page.keyboard.press(delta > 0 ? 'ArrowRight' : 'ArrowLeft');
  // Where the active cell is drawn once the table has scrolled to it:
  // the selection's head, in the layout of the same frame.
  const at = await until(
    page,
    () =>
      page.evaluate((row) => {
        const g = globalThis as CheckGlobal;
        const head = (g.__tychoTable?.selection as { head?: [number, number] } | null)?.head;
        const layout = g.__tychoTableLayout!;
        const column = head ? layout.columns[head[1]] : undefined;
        const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
        if (!head || head[0] !== row || !column) return null;
        const scroll = head[1] < (layout.pinned ?? 0) ? 0 : (g.__tychoTable?.scrollX ?? 0);
        const x = canvas.left + layout.left + column.x - scroll + Math.min(30, column.width / 2);
        const top = g.__tychoTable!.first;
        return { name: column.name, x, y: canvas.top + layout.top + layout.rowHeight * (row - top + 0.5), inside: x > canvas.left && x < canvas.right };
      }, row),
    (at) => !!at && at.name === name && at.inside,
  );
  // Read again a frame later until it holds still: the layout is published
  // a frame after the scroll that moved it.
  let settled = at;
  for (let tries = 0; tries < 20 && settled; tries++) {
    await frames(page);
    const again = await page.evaluate((name) => {
      const g = globalThis as CheckGlobal;
      const layout = g.__tychoTableLayout!;
      const at = layout.columns.findIndex((c) => c.name === name);
      const column = layout.columns[at]!;
      const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
      const scroll = at < (layout.pinned ?? 0) ? 0 : (g.__tychoTable?.scrollX ?? 0);
      return canvas.left + layout.left + column.x - scroll + Math.min(30, column.width / 2);
    }, name);
    if (again === settled.x) break;
    settled = { ...settled, x: again };
  }
  if (!at || at.name !== name || !settled) throw new Error(`the active cell isn't ${name}'s: ${JSON.stringify(at)}`);
  return { x: settled.x, y: settled.y };
}
/** Row `row`'s cell of `name` made active, then Enter: its popover, by
 *  the table's probe. */
async function popoverOf(page: Page, name: string, row: number) {
  await activate(page, name, row);
  await page.keyboard.press('Enter');
  const t = await until(page, table, (t) => !!t?.popover);
  await page.keyboard.press('Escape');
  return { popover: t?.popover ?? null };
}

async function nested(page: Page, check: Check): Promise<void> {
  const { path, rows } = nestedFile();
  await open(page, path);
  const types = await typesOf(page);
  check('each nested key kept as JSON, a list of decimals among them', ['deep', 'calls', 'embedding', 'empty', 'prices', 'tags', 'notes'].every((name) => types[name] === 'JSON') && types['long'] === 'VARCHAR', JSON.stringify(types));
  // Each cell's text is the file's own JSON.
  const misses: string[] = [];
  for (let row = 0; row < NESTED_ROWS; row++) {
    const drawn = await cellsAt(page, row, ['deep', 'calls', 'embedding', 'empty', 'prices', 'tags']);
    for (const name of ['deep', 'calls', 'embedding', 'empty', 'prices', 'tags']) {
      const value = (rows[row] as Record<string, unknown>)[name];
      const want = value === null ? null : JSON.stringify(value);
      if (!same(drawn[name], want)) misses.push(`row ${row + 1} ${name}: ${JSON.stringify(drawn[name])?.slice(0, 80)}, expected ${JSON.stringify(want)?.slice(0, 80)}`);
    }
  }
  check("a nested cell's text is the file's JSON: four deep, a list of objects, 768 numbers, an empty list beside a NULL", misses.length === 0, misses.slice(0, 4).join('; ') || `${NESTED_ROWS * 6} cells`);
  const notes = (await cellsAt(page, 2, ['notes']))['notes'] ?? '';
  const whole = JSON.stringify(rows[2]!.notes);
  check('a value past 10,000 characters is cut in its cell, its start kept', notes.length <= MOST_CHARS + 1 && notes.length >= MOST_CHARS && whole.startsWith(notes.slice(0, MOST_CHARS)), `${notes.length} characters`);
  const long = (await cellsAt(page, 0, ['long']))['long'];
  check('a long flat text is carried whole', long?.length === 12_000, `${long?.length}`);
  // Its popover.
  const deep = await popoverOf(page, 'embedding', 0);
  check("a nested cell's popover holds its whole text", !!deep.popover && !deep.popover.cut && deep.popover.chars === JSON.stringify(EMBEDDING).length, JSON.stringify(deep.popover));
  const cut = await popoverOf(page, 'notes', 2);
  check("a cut value's popover is cut where the page cut it", !!cut.popover && cut.popover.cut, JSON.stringify(cut.popover));
  // Its Row tab field.
  await activate(page, 'deep', 0);
  await page.locator('#log [role=tab]', { hasText: 'Row' }).click();
  await page.waitForSelector('#row-view [data-field]', { timeout: STEP });
  // Its values are read whole after the row's own: wait for the trees.
  await page.waitForFunction(() => !document.querySelector('[data-nested-reading]') && document.querySelectorAll('#row-view [data-twist]').length > 0, null, { timeout: STEP });
  // Trees that came late land closed; each own level opened, then each
  // twist inside `deep`, one level at a time.
  for (let left = await page.locator('#row-view [data-twist=own][aria-expanded=false]').count(); left > 0; left--) await page.locator('#row-view [data-twist=own][aria-expanded=false]').first().click();
  const deepField = page.locator('#row-view [data-field][aria-label^=deep]');
  const scrolled = () => page.evaluate(() => document.querySelector('#row-view')!.scrollTop);
  const top = await scrolled();
  for (const key of ['customer', 'plan', 'limits', 'regions']) {
    await deepField.locator('[data-twist]:not([data-twist=own])', { hasText: key }).evaluate((twist) => (twist as HTMLElement).click());
    await page.waitForFunction((key) => [...document.querySelectorAll('#row-view [data-twist][aria-expanded=true]')].some((twist) => twist.textContent!.includes(key)), key, { timeout: STEP });
  }
  const fields = Object.fromEntries(Object.entries(await rowFields(page)).map(([name, text]) => [name, text.replace(/\s+/g, ' ')]));
  check("the Row tab's field is the value's tree, a twist a level, no scroll moved", /customer 1 field plan 1 field limits 2 fields seats 0 regions 2 items 0 "us" 1 "eu"/.test(fields['deep'] ?? '') && (await scrolled()) === top, `${fields['deep']}; scroll ${top} → ${await scrolled()}`);
  check('768 numbers as running text, the first eight and the rest behind a press', new RegExp(`768 numbers ${EMBEDDING.slice(0, 8).join(', ')}, … least .* greatest .* Show all 768`).test(fields['embedding'] ?? ''), (fields['embedding'] ?? '').slice(0, 240));
  // The twists kept on the next row, by their path; the head names the new
  // row while the last one is still drawn, faded.
  await page.click('#log [data-row-step=next]');
  // Its values late, after "Reading…" was drawn, its tree lands closed so
  // nothing moves: pressed open, its inner levels are as they were left.
  await page.waitForFunction(
    () => {
      const field = document.querySelector<HTMLElement>('#row-view [data-field][aria-label^=deep]');
      const landed = !!field?.querySelector('[data-twist=own][aria-expanded=false]') || /seats\s+1\s/.test(field?.innerText ?? '');
      return document.querySelector('[data-row-head]')?.textContent === 'Row 2' && !document.querySelector('[data-nested-reading]') && landed;
    },
    null,
    { timeout: STEP },
  );
  const shut = deepField.locator('[data-twist=own][aria-expanded=false]');
  const late = (await shut.count()) > 0;
  if (late) {
    await shut.click();
    await deepField.locator('[data-twist=own][aria-expanded=true]').waitFor({ timeout: STEP });
  }
  const kept = ((await rowFields(page))['deep'] ?? '').replace(/\s+/g, ' ');
  check("the next row's tree opens where the last one was left", /seats 1 regions 1 item 0 "eu"/.test(kept), `${late ? 'landed late, pressed open; ' : ''}${kept}`);
  // A copy writes what the cell shows.
  const before = (await copied(page)).length;
  await pressAt(page, await activate(page, 'calls', 0), { button: 'right' });
  const callsMenu = await menuText(page);
  check("a nested cell's menu, as any text cell's", /^\{ \}calls · row 1/.test(callsMenu) && /Keep rows with this value/.test(callsMenu), callsMenu.slice(0, 80));
  await runItem(page, /^Copy/);
  const copy = await until(page, copied, (c) => c.length > before && !!c.at(-1));
  check("a nested cell's copy writes its JSON, quoted as a spreadsheet pastes a cell", unquoted(copy.at(-1)) === JSON.stringify(rows[0]!.calls), JSON.stringify(copy.at(-1))?.slice(0, 120));
  // A cut value: no Keep or Leave out, its copy said.
  await pressAt(page, await activate(page, 'notes', 2), { button: 'right' });
  const cutMenu = await menuText(page);
  check("a cut value's menu has no Keep or Leave out", !/Keep|Leave out/.test(cutMenu) && /Copy/.test(cutMenu), cutMenu.slice(0, 120));
  const beforeCut = (await copied(page)).length;
  await runItem(page, /^Copy/);
  const cutCopy = await until(page, copied, (c) => c.length > beforeCut && !!c.at(-1));
  const cutSaid = await until(page, noticeText, (t) => t === COPY_CUT);
  // The table's copy writes the page's text, the character past the cap
  // that marks a cut among it ("Scope", 2026-12-21).
  check("a cut value's copy from the table writes the page's 10,001 characters and says so", unquoted(cutCopy.at(-1))?.length === MOST_CHARS + 1 && cutSaid === COPY_CUT, `${unquoted(cutCopy.at(-1))?.length} characters, ${JSON.stringify(cutCopy.at(-1)?.slice(0, 16))}…${JSON.stringify(cutCopy.at(-1)?.slice(-8))}; ${cutSaid}`);
  // A filter, find, a refused sort, the profile, a grouping, and a pivot on
  // it, with the log in the page: `command` waits for its entry.
  await openLog(page);
  await command(page, 'filter prices contains 2.25');
  await idle(page);
  check('a filter on a list of decimals reads its text', (await table(page))?.rows === 1, `${(await table(page))?.rows} rows`);
  await command(page, 'clear filters');
  await idle(page);
  await activate(page, 'id', 0);
  await page.keyboard.press(`${MOD}+F`);
  await page.locator('#find input').focus();
  await page.keyboard.type('lookup');
  const found = await until(page, findText, (text) => /^[\d,]+ match(es)?$/.test(text), TIMEOUT);
  check('find reads a nested cell\'s text', found === `${NESTED_ROWS} matches`, found);
  await page.keyboard.press('Escape');
  await command(page, 'sort tags');
  await idle(page);
  // From the live regions, as it is heard.
  const refusedSort = await page.evaluate(() => [...document.querySelectorAll('[aria-live], [role=status], [role=alert]')].map((region) => region.textContent ?? '').join(' | '));
  const sortedBy = (await view(page))?.sort ?? null;
  check('a sort on a nested column is refused, and the view stays unsorted', refusedSort.includes('"tags" is kept as JSON: there\'s no order to sort it by.') && sortedBy === null, `${refusedSort} | ${JSON.stringify(sortedBy)}`);
  const shown = await profile(page, 'tags');
  check("a list's profile is its lengths, with no values", !!shown && shown.top.length === 0 && shown.topLine === '0 to 2 items, half have none', JSON.stringify(shown));
  const keys = await profile(page, 'deep');
  check("an object's profile is its keys, each with its share of the rows", !!keys && keys.top.join() === 'customer' && keys.topLine === 'its one key, by the rows that hold it', JSON.stringify(keys));
  await opensView(page, 'group tags');
  const groupKeys: (string | null)[] = [];
  for (let row = 0; row < 3; row++) groupKeys.push((await cellsAt(page, row, ['tags']))['tags'] ?? null);
  check("a grouping's key is the cell's text: each list, an empty list, and NULL apart", (await table(page))?.rows === 3 && groupKeys.includes('["x","y"]') && groupKeys.includes('[]') && groupKeys.some((key) => same(key, null)), JSON.stringify(groupKeys));
  await showView(page, 'All rows');
  await opensView(page, 'group tags across kind');
  check("a pivot keyed by a nested column counts its row keys", (await table(page))?.rows === 3, `${(await table(page))?.rows} rows`);
  // A group's "Show rows" on a cut key.
  await showView(page, 'All rows');
  await opensView(page, 'group notes');
  let cutRow = -1;
  for (let row = 0; row < NESTED_ROWS && cutRow < 0; row++) if (((await cellsAt(page, row, ['notes']))['notes'] ?? '').length >= MOST_CHARS) cutRow = row;
  await pressAt(page, await activate(page, 'notes', cutRow), { button: 'right' });
  const groupMenu = await menuText(page);
  await page.keyboard.press('Escape');
  // Its words are the menu's foot, in the place of "Show N rows".
  check("a group's \"Show rows\" on a cut key answered in words", groupMenu.includes(SHOW_CUT) && !/Show \d+ rows?/.test(groupMenu), groupMenu.slice(-160));
  await nothingHeld(page, check, 'after the nested values');
  // The same values from a Parquet file: DuckDB's own text.
  const parquet = join(DROP, 'nested-lists.parquet');
  await open(page, parquet);
  const objects = (await cellsAt(page, 0, ['objects']))['objects'] ?? '';
  check("a nested Parquet cell is DuckDB's text, beside a JSONL cell's JSON", /^\[\{'role': user, 'content': hi, /.test(objects), objects.slice(0, 80));
  // A grouping holds its key as text, whatever the file's type for it.
  await opensView(page, 'group strings');
  const key = await profile(page, 'strings');
  check("a grouped view's nested Parquet key is profiled as its text", !!key && [...key.top].sort().join('|') === '[]|[a, b]|[c]' && key.topLine === 'all 3 values', JSON.stringify(key));
  await nothingHeld(page, check, 'after the Parquet file');
}

/** DuckDB stopped under a file read to its end, until the file is back or
 *  closed. A file whose first open was slow (`recovery::SLOW_OPEN_MS`), as
 *  any is on a loaded machine, is read again only once the offer is
 *  pressed: whether it was. */
async function stopAndReadAgain(page: Page): Promise<boolean> {
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoStopEngine!());
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await waitProbe(page, "w.recovery === 'stopped' || w.recovery === 'closed' || (w.recovery === 'running' && w.engine === 'ready')", LONG);
  const offered = (await probe(page)).recovery === 'stopped';
  if (offered) await page.click('[data-task-haze] [data-action=read-again]', { timeout: STEP });
  await waitProbe(page, "w.recovery === 'closed' || (w.recovery === 'running' && w.engine === 'ready' && w.state === 'open')", LONG);
  return offered;
}

async function viewsScenario(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  // Another file opened while it loads: only the second file's tables stay.
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await slow(page, 700);
  await open(page, path, { wait: false });
  await waitProbe(page, "w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await slow(page, 0);
  await open(page, nestedFile().path, { way: 'drop' });
  check('another file opened mid-load replaces it', (await probe(page)).name === 'nested-values.jsonl', `${(await probe(page)).name}`);
  await nothingHeld(page, check, 'after a file opened mid-load');
  // DuckDB stopped mid-load: the file closes, in the first screen's words.
  await slow(page, 700);
  await open(page, path, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'eval-log.jsonl' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoStopEngine!());
  await waitProbe(page, "w.recovery === 'closed' || w.state !== 'open'", TIMEOUT);
  await slow(page, 0);
  const closed = await probe(page);
  check('DuckDB stopped mid-load: the file closes, said', closed.state !== 'open' && /DuckDB stopped/.test(`${closed.status ?? ''} ${closed.message ?? ''} ${closed.notice ?? ''}`), JSON.stringify({ state: closed.state, status: closed.status, message: closed.message }));
  // Retry, if the first screen offers it, then the file read whole.
  const retry = page.locator('#first [data-action=retry]');
  if (await retry.isVisible().catch(() => false)) await retry.click();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await waitProbe(page, "w.engine === 'ready'", LONG);
  await open(page, path);
  // Views made, switched, and parked once it's in.
  await command(page, 'filter error = timeout');
  await command(page, 'sort n');
  await idle(page);
  await opensView(page, 'group label');
  await panel(page, 'columns', true);
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.click('[data-plus-menu] [role=menuitem]:has-text("New view of all rows")');
  await until(page, views, (v) => v.length === 3 && v.at(-1)!.current, TIMEOUT);
  await idle(page);
  await showView(page, 'All rows');
  check('views made and switched: All rows back with its filter and sort', (await table(page))?.rows === counts.timeout && (await view(page))?.sort?.column === 'n', `${(await table(page))?.rows} rows, sorted by ${(await view(page))?.sort?.column}`);
  await showView(page, 'by label');
  check('the grouping shown again from its place', (await table(page))?.rows === 5, `${(await table(page))?.rows} groups`);
  await showView(page, 'All rows');
  // DuckDB stopped after the load, with a sorted view, a grouping, and a
  // parked view: each back, nothing arriving late twice.
  const before = (await entries(page)).filter((entry) => /^2 columns added/.test(entry)).length;
  const offered = await stopAndReadAgain(page);
  await idle(page);
  const notice = await until(page, noticeText, (t) => /DuckDB stopped/.test(t));
  check(`DuckDB stopped after the load: back ${offered ? "at the offer's press" : 'by itself'}, said`, notice === 'DuckDB stopped, and was started again.', notice);
  const names = await namesOf(page);
  check('its columns as they were, the late ones once and last', names.slice(-2).join(', ') === 'error, tool_calls' && names.length === 11, names.join(', '));
  check('nothing arrives late twice', (await entries(page)).filter((entry) => /^2 columns added/.test(entry)).length === before, `${before} → ${(await entries(page)).filter((entry) => /^2 columns added/.test(entry)).length}`);
  check('All rows back with its filter and its sort', (await table(page))?.rows === counts.timeout && (await view(page))?.sort?.column === 'n', `${(await table(page))?.rows} rows`);
  await showView(page, 'by label');
  check('the grouping built again', (await table(page))?.rows === 5, `${(await table(page))?.rows} groups`);
  await showView(page, (await views(page)).at(-1)!.name);
  check('the parked view shown again, every row', (await table(page))?.rows === LOG_ROWS, `${(await table(page))?.rows} rows`);
  await nothingHeld(page, check, 'after the stops');
}

// Native DuckDB, which `data/` installs (`just tycho data-deps`).
interface Native {
  run(sql: string): Promise<unknown>;
  runAndReadAll(sql: string): Promise<{ getRows(): unknown[][] }>;
}
let nativeConnection: Native | null = null;
async function native(): Promise<Native> {
  if (nativeConnection) return nativeConnection;
  const require = createRequire(join(DATA, 'package.json'));
  const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<Native> }> } };
  nativeConnection = await (await DuckDBInstance.create(':memory:')).connect();
  await nativeConnection.run("SET threads = 1; SET TimeZone = 'UTC'");
  return nativeConnection;
}
const lit = (text: string) => `'${text.replaceAll("'", "''")}'`;
async function one(sql: string): Promise<unknown> {
  const value = (await (await native()).runAndReadAll(sql)).getRows()[0]?.[0] ?? null;
  return typeof value === 'bigint' ? Number(value) : value;
}

/** `action`'s download, saved in the scratch folder: its path. */
async function download(page: Page, action: () => Promise<unknown>): Promise<string> {
  const [got] = await Promise.all([page.waitForEvent('download', { timeout: LONG }), action()]);
  const path = join(scratch, `${Date.now()}-${got.suggestedFilename()}`);
  await got.saveAs(path);
  return path;
}
async function share(page: Page, item: string): Promise<void> {
  if (!(await page.$('#share'))) await page.click('[data-share-open]');
  await page.waitForSelector(`#share [data-share=${item}]`, { timeout: STEP });
  await page.click(`#share [data-share=${item}]`);
}

/** Share closed. The focus it gives the table may land after the bar opens,
 *  which keeps the keys (`bar.tsx`). */
async function closeShare(page: Page): Promise<void> {
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'hidden', timeout: STEP });
}

async function exportScenario(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  await open(page, path);
  const id = `r-${LOG.tools + ((11 - (LOG.tools % 11)) % 11)}`;
  const tools = JSON.stringify([{ name: 'lookup', arguments: { query: `q${id.slice(2)}` } }]);
  for (const format of ['csv', 'parquet'] as const) {
    const file = await download(page, () => share(page, format));
    const reader = format === 'csv' ? `read_csv(${lit(file)})` : `read_parquet(${lit(file)})`;
    const rows = await one(`SELECT count(*) FROM ${reader}`);
    const timeouts = await one(`SELECT count(*) FROM ${reader} WHERE error = 'timeout'`);
    const value = await one(`SELECT tool_calls::VARCHAR FROM ${reader} WHERE id = ${lit(id)}`);
    check(`exported as ${format.toUpperCase()} and read back: every row, a late column's values, a nested value as its JSON text`, rows === LOG_ROWS && timeouts === counts.timeout && value === tools, JSON.stringify({ rows, timeouts, value }));
    await page.keyboard.press('Escape');
  }
  // "Copy as SQL", run on native DuckDB over the same file.
  await command(page, 'filter error = timeout');
  await idle(page);
  const before = (await copied(page)).length;
  await share(page, 'sql');
  const sql = (await until(page, copied, (c) => c.length > before)).at(-1) ?? '';
  await page.keyboard.press('Escape');
  const onDisk = sql.replace(/read_json\('((?:[^']|'')*)'/g, () => `read_json(${lit(path)}`);
  const copiedRows = await one(`SELECT count(*) FROM (${onDisk})`).catch((error: Error) => error.message);
  check('"Copy as SQL" runs on native DuckDB to the view\'s rows', copiedRows === counts.timeout, `${copiedRows}; ${sql.slice(0, 160)}`);
  // The copied context: the file's kind, a nested column's type.
  const beforeContext = (await copied(page)).length;
  await share(page, 'context');
  const context = (await until(page, copied, (c) => c.length > beforeContext)).at(-1) ?? '';
  await page.keyboard.press('Escape');
  const body = context.slice(context.indexOf('## The file')).split('----------\n')[1] ?? '';
  let parsed: { file?: { kind?: string }; columns?: { name: string; type: string }[] } = {};
  try {
    parsed = JSON.parse(body);
  } catch {
    // Reported below.
  }
  const type = (name: string) => parsed.columns?.find((column) => column.name === name)?.type;
  check("the copied context: the file's kind, a nested column's type as one word", parsed.file?.kind === 'jsonl' && type('tool_calls') === 'json' && type('messages') === 'json', JSON.stringify({ kind: parsed.file?.kind, tool_calls: type('tool_calls'), messages: type('messages') }));
  await nothingHeld(page, check, 'after the exports');
}

async function kept(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  await open(page, path);
  await command(page, 'filter error = timeout');
  await idle(page);
  await opensView(page, 'group label');
  await showView(page, 'All rows');
  await panel(page, 'columns', true);
  const keep = page.locator('[data-keep] [data-keep-switch]').first();
  await keep.click();
  await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
  // A link to the view whose filter names a late column.
  const before = (await copied(page)).length;
  await share(page, 'link');
  const link = (await until(page, copied, (c) => c.length > before)).at(-1) ?? '';
  await page.keyboard.press('Escape');
  check('a link to a view naming a late column', /#.*view=/.test(link), link.slice(0, 80));
  // The views brought back when the file opens again.
  await page.reload();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const row = page.locator('[data-kept-file]').first();
  await row.waitFor({ timeout: TIMEOUT });
  const listed = ((await row.textContent()) ?? '').replace(/\s+/g, ' ');
  check('the first screen lists the kept file', /^eval-log\.jsonl ?2 views/.test(listed), listed);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), row.locator('[data-kept-open]').click()]);
  await chooser.setFiles(path);
  await until(page, views, (v) => v.length === 2, LONG);
  await idle(page);
  await showView(page, 'All rows');
  check('its views back: All rows with its filter on the late column', (await table(page))?.rows === counts.timeout && (await view(page))?.filters?.[0]?.column === 'error', `${(await table(page))?.rows} rows`);
  const news = await until(page, () => page.textContent('[data-kept-news]').then((t) => t ?? ''), (t) => /brought back/.test(t));
  check('said by the kept views\' live region', /2 views brought back from this device/.test(news), news);
  // The link followed in a new page: its file chosen, its view in front.
  const other = await page.context().newPage();
  const at = new URL(link);
  at.search = url.search;
  await other.goto(at.href);
  await other.locator('[data-link-block]').waitFor({ timeout: TIMEOUT });
  const [linkChooser] = await Promise.all([other.waitForEvent('filechooser', { timeout: STEP }), other.click('[data-link-block] [data-action=pick]')]);
  await linkChooser.setFiles(path);
  // The kept All rows, back first, already shows the link's rows: the link
  // switches to it and opens no view, so the log's line says it's in.
  await panel(other, 'log', true);
  const linked = await until(other, entries, (all) => all.some((entry) => /link's view/.test(entry)), TIMEOUT);
  check('the link\'s view said in the log', linked.some((entry) => /link's view/.test(entry)), linked.at(-1) ?? 'no entry');
  await idle(other);
  check("the link's view in front once the file is in, its late column's filter whole", (await table(other))?.rows === counts.timeout && (await view(other))?.filters?.[0]?.column === 'error', `${(await table(other))?.rows} rows`);
  await other.close();
  await nothingHeld(page, check, 'after the kept views');
}

/** Forgets the names of the files read as they are so far: those hold no
 *  bytes, and stay with DuckDB. */
const forgetPlainNames = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__checkNames!.clear());

/** No unzipped chunk is left with DuckDB, whose name keeps its bytes. */
async function noChunkHeld(page: Page, check: Check, when: string): Promise<void> {
  const names = await until(page, (page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkNames!]), (names) => names.length === 0);
  check(`${when}: no chunk's bytes held`, names.length === 0, names.slice(0, 5).join(', ') || 'none');
}

/** DuckDB stopped under a load that had stopped itself: the file closes in
 *  `line`, and DuckDB is started again. */
async function closedAfter(page: Page, check: Check, when: string, line: RegExp): Promise<void> {
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoStopEngine!());
  await waitProbe(page, "w.recovery === 'closed'", TIMEOUT);
  const { status } = await probe(page);
  check(`DuckDB stopped after ${when}: the file closes, saying why`, line.test(status ?? ''), String(status));
  await page.click('#first [data-action=retry]');
  await waitProbe(page, "w.recovery === 'running' && w.engine === 'ready'", LONG);
}

async function gzip(page: Page, check: Check): Promise<void> {
  const { path, counts } = logFile();
  const log = readFileSync(path);
  const write = (name: string, bytes: Buffer) => {
    writeFileSync(join(scratch, name), bytes);
    return join(scratch, name);
  };
  const whole = gzipSync(log);
  const zipped = write('eval-log.jsonl.gz', whole);
  // The second member starts partway through a line.
  const half = log.length >> 1;
  const members = write('eval-log-joined.jsonl.gz', joined(log));
  const misnamed = write('eval-log-misnamed.jsonl', whole);
  // Zeros after its end, as a tape's or a block device's padding; and the
  // log as a browser leaves it that unzipped a download and kept its name.
  const padded = write('eval-log-padded.jsonl.gz', Buffer.concat([whole, Buffer.alloc(4096)]));
  const unzipped = write('eval-log-unzipped.jsonl.gz', log);
  /** What "Copy as SQL" adds for the file: nothing, where its name says it. */
  const ADDS = /compression|^-- Zeros/m;
  const files: [file: string, way: Way, adds: RegExp | null][] = [
    [zipped, 'pick', null],
    [members, 'drop', null],
    [misnamed, 'bar', /compression = 'gzip'/],
    [padded, 'drop', /^-- Zeros follow the compressed data in the file, which DuckDB refuses/m],
    [unzipped, 'bar', /compression = 'uncompressed'/],
  ];
  for (const [file, way, adds] of files) {
    const name = file.split('/').at(-1)!;
    await open(page, file, { way });
    const names = await namesOf(page);
    check(`${name} (${way}): every row, its late columns last`, (await probe(page)).rows === LOG_ROWS && names.slice(-2).join(', ') === 'error, tool_calls' && names.length === 11, `${(await probe(page)).rows} rows; ${names.join(', ')}`);
    await command(page, 'filter error = timeout');
    await idle(page);
    check(`${name}: filtered on one`, (await table(page))?.rows === counts.timeout, `${(await table(page))?.rows}, expected ${counts.timeout}`);
    const size = (await facts(page)).rows['Compressed with gzip'];
    check(`${name}: its unzipped size ${file === unzipped ? 'not said, never compressed' : 'said'}, and nothing wrong with it`, size === (file === unzipped ? undefined : `${sizeSaid(log.length)} unzipped`) && !/checksum|gzip|Stopped/.test(await noticeText(page)), `${size}; ${await noticeText(page)}`);
    const copies = (await copied(page)).length;
    await share(page, 'sql');
    const sql = (await until(page, copied, (all) => all.length > copies)).at(-1) ?? '';
    await closeShare(page);
    check(`${name}: "Copy as SQL" adds ${adds ? 'what DuckDB needs to read it' : 'nothing, its name saying it'}`, sql.includes(`'${name}'`) && (adds ? adds.test(sql) : !ADDS.test(sql)), sql.slice(0, 200));
    if (file === unzipped) await forgetPlainNames(page);
    else await noChunkHeld(page, check, name);
  }
  // An export is named for the file inside.
  await open(page, zipped, { way: 'drop' });
  const saved = await download(page, () => share(page, 'csv'));
  await closeShare(page);
  const savedRows = await one(`SELECT count(*) FROM read_csv(${lit(saved)})`);
  check('an export is named without .jsonl.gz, every row in it', /\/\d+-eval-log-all-rows-\d{4}-\d\d-\d\d-\d{6}\.csv$/.test(saved) && savedRows === LOG_ROWS, `${saved.split('/').at(-1)}, ${savedRows} rows`);
  const accept = await page.locator('input[type=file]').first().getAttribute('accept');
  check("the dialog's filter takes a .gz", !!accept?.split(',').includes('.gz'), accept ?? 'no input');

  // Another file opened while it loads.
  await slow(page, 700);
  await open(page, zipped, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'eval-log.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await slow(page, 0);
  await open(page, members, { way: 'drop' });
  await noChunkHeld(page, check, 'another file opened mid-load');
  await nothingHeld(page, check, 'after a file opened mid-load');

  // A line that isn't JSON, past the first chunk.
  const at = log.indexOf(10, half) + 1;
  const bad = write('bad-line.jsonl.gz', gzipSync(Buffer.concat([log.subarray(0, at), Buffer.from('not json\n'), log.subarray(at)])));
  await open(page, bad, { way: 'drop' });
  check('a line that is not JSON stops it, the rows before it kept', (await probe(page)).ingest === 'stopped' && (await probe(page)).rows! > 0, `${(await probe(page)).ingest}, ${(await probe(page)).rows} rows`);
  await noChunkHeld(page, check, 'a chunk that failed');
  const badRow = rowSaid((await probe(page)).rows!);
  await closedAfter(page, check, 'a line that is not JSON', new RegExp(`^DuckDB stopped, and bad-line\\.jsonl\\.gz closed with it\\. Tycho couldn't read past row ${badRow} of it, so it can't be read again as it was\\. Retry starts DuckDB again\\.$`));

  // DuckDB's memory full partway.
  await slow(page, 300);
  await open(page, zipped, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'eval-log.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkFull = true));
  await waitProbe(page, "w.ingest === 'stopped'", TIMEOUT);
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkFull = false));
  await slow(page, 0);
  await idle(page);
  const full = await probe(page);
  const fullSaid = (await facts(page)).text;
  check('out of memory partway: stopped, the rows before it kept', full.rows! > 0 && full.rows! < LOG_ROWS && /memory/.test(fullSaid), `${full.rows} rows; ${fullSaid}`);
  const fullNotice = await until(page, noticeText, (text) => /DuckDB's memory/.test(text));
  await openLog(page);
  const fullHead = `Stopped reading after row ${rowSaid(full.rows!)}`;
  const fullLogged = (await entries(page)).filter((entry) => entry.startsWith(fullHead));
  check('out of memory partway: said in the notice, and once in the log', fullNotice.startsWith(`${fullHead}: the rows so far take 2.0 GiB of DuckDB's memory`) && fullLogged.length === 1, `${fullNotice}; ${fullLogged.join(' | ') || 'not in the log'}`);
  await noChunkHeld(page, check, 'a load out of memory');
  await closedAfter(page, check, 'a load out of memory', /^DuckDB stopped, and eval-log\.jsonl\.gz closed with it\. It is too large to read whole, and Tycho had read \d+% of it, so it can't be read again as it was\. Retry starts DuckDB again\.$/);

  // DuckDB stopped mid-load: the file closes.
  await slow(page, 700);
  await open(page, zipped, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'eval-log.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoStopEngine!());
  await waitProbe(page, "w.recovery === 'closed'", TIMEOUT);
  await slow(page, 0);
  const closed = await probe(page);
  check('DuckDB stopped mid-load: the file closes, said', closed.state !== 'open' && /DuckDB stopped while eval-log\.jsonl\.gz was being read, at \d+%/.test(closed.status ?? ''), JSON.stringify({ state: closed.state, status: closed.status }));
  await noChunkHeld(page, check, 'DuckDB stopped mid-load');
  await page.click('#first [data-action=retry]');
  await waitProbe(page, "w.recovery === 'running' && w.engine === 'ready'", LONG);

  // DuckDB stopped after the load, whole and cut: read again as it was.
  const cut = write('cut-log.jsonl.gz', whole.subarray(0, Math.floor(whole.length * 0.6)));
  for (const [file, ingest] of [[zipped, 'done'], [cut, 'stopped']] as const) {
    const name = file.split('/').at(-1)!;
    await open(page, file, { way: 'drop' });
    await command(page, 'filter label = refund');
    await idle(page);
    const before = { ...(await probe(page)), shown: (await table(page))?.rows, menu: (await facts(page)).text };
    if (ingest === 'stopped') check(`${name}: the rows before the cut kept, and said`, before.ingest === 'stopped' && before.rows! > 0 && before.rows! < LOG_ROWS && before.menu.includes(`Stopped reading after row ${rowSaid(before.rows!)}: the compressed file ends early.`), `${before.ingest}, ${before.rows} rows; ${before.menu}`);
    await stopAndReadAgain(page);
    const after = await probe(page);
    if (after.state === 'open') await idle(page);
    const back = after.state === 'open' && { ...(await probe(page)), shown: (await table(page))?.rows, menu: (await facts(page)).text };
    check(`${name}: read again after DuckDB stopped, its rows and its words as they were`, !!back && back.ingest === ingest && back.rows === before.rows && back.shown === before.shown && back.menu === before.menu, back ? `${back.ingest}, ${back.rows} rows (${before.rows} before), ${back.shown} filtered; ${back.menu}` : `${after.state}: ${after.status}`);
    await noChunkHeld(page, check, `${name} read again`);
    if (back) await nothingHeld(page, check, `after ${name} read again`);
  }

  // Its views kept and brought back, and a link to one followed.
  await open(page, zipped, { way: 'drop' });
  await command(page, 'filter error = timeout');
  await idle(page);
  await panel(page, 'columns', true);
  const keep = page.locator('[data-keep] [data-keep-switch]').first();
  await keep.click();
  await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
  const copies = (await copied(page)).length;
  await share(page, 'link');
  const link = (await until(page, copied, (c) => c.length > copies)).at(-1) ?? '';
  await page.keyboard.press('Escape');
  await page.reload();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const row = page.locator('[data-kept-file]').first();
  await row.waitFor({ timeout: TIMEOUT });
  check('the first screen lists the kept file by its whole name', /^eval-log\.jsonl\.gz/.test(((await row.textContent()) ?? '').trim()), (await row.textContent()) ?? '');
  const timeouts = async (page: Page) => (await idle(page), (await table(page))?.rows === counts.timeout && (await view(page))?.filters?.[0]?.column === 'error');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), row.locator('[data-kept-open]').click()]);
  await chooser.setFiles(zipped);
  await waitProbe(page, "w.state === 'open' && w.ingest === 'done'", LONG);
  check('its view back with its filter', await until(page, timeouts, (ok) => ok), `${(await table(page))?.rows} rows`);
  const other = await page.context().newPage();
  const to = new URL(link);
  to.search = url.search;
  await other.goto(to.href);
  await other.locator('[data-link-block]').waitFor({ timeout: TIMEOUT });
  const [linkChooser] = await Promise.all([other.waitForEvent('filechooser', { timeout: STEP }), other.click('[data-link-block] [data-action=pick]')]);
  await linkChooser.setFiles(zipped);
  await waitProbe(other, "w.state === 'open' && w.ingest === 'done'", LONG);
  check("a link's view opened over it", await until(other, timeouts, (ok) => ok), `${(await table(other))?.rows} rows`);
  await other.close();
  await noChunkHeld(page, check, 'after the views');
  // The same log unzipped is another file to them.
  await open(page, path, { way: 'drop' });
  await panel(page, 'columns', true);
  const own = await views(page);
  check('its views aren\'t the unzipped file\'s', own.length === 1 && !(await view(page))?.filters?.length && (await table(page))?.rows === LOG_ROWS && (await keep.getAttribute('aria-checked')) === 'false', `${own.map((view) => view.name).join(', ')}; ${(await table(page))?.rows} rows; kept ${await keep.getAttribute('aria-checked')}`);
  await page.reload();
  await row.waitFor({ timeout: TIMEOUT });
  const listed = await page.locator('[data-kept-file]').allTextContents();
  check('and the first screen lists the compressed one alone', listed.length === 1 && listed[0]!.trim().startsWith('eval-log.jsonl.gz'), listed.join(' | '));
}

/** Records the longest gap between two frames, until `longestGap` reads it. */
const watchFrames = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    g.__checkGap = 0;
    let last = performance.now();
    const next = () => {
      const now = performance.now();
      g.__checkGap = Math.max(g.__checkGap!, now - last);
      last = now;
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  });
const longestGap = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const gap = g.__checkGap!;
    g.__checkGap = 0;
    return gap;
  });

/** The most between two frames, in ms, of a page that still answers: not of
 *  one that's smooth. */
const ANSWERS = 1000;
/** The log's first half, whole lines, how many, and the rest. */
function halves(): { before: Buffer; rows: number; rest: Buffer } {
  const log = readFileSync(logFile().path);
  const half = log.indexOf(10, log.length >> 1) + 1;
  const before = log.subarray(0, half);
  return { before, rows: before.toString('latin1').split('\n').length - 1, rest: log.subarray(half) };
}
const writeParts = (name: string, parts: Buffer[]) => {
  writeFileSync(join(scratch, name), Buffer.concat(parts));
  return join(scratch, name);
};

/** Lines that would hold the tab if nothing bounded them. */
async function bounds(page: Page, check: Check): Promise<void> {
  const { before, rows, rest } = halves();
  const long = (mib: number, end: string) => gzipSync(Buffer.concat([before, Buffer.from('{"id":"'), Buffer.alloc(mib << 20, 'x'), Buffer.from(end)]));
  const files: { file: string; why: string; all: boolean }[] = [
    { file: writeParts('bounds-endless.jsonl.gz', [long(80, '')]), why: 'a line after it runs on past 64.0 MiB. The rows before it are shown.', all: true },
    { file: writeParts('bounds-long.jsonl.gz', [long(40, '"}\n'), gzipSync(rest)]), why: 'a line after it is longer than 32 MiB, the most DuckDB reads as one object. The rows before it are shown.', all: false },
  ];
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await watchFrames(page);
  for (const { file, why, all } of files) {
    const name = file.split('/').at(-1)!;
    await longestGap(page);
    await open(page, file, { way: 'drop' });
    const gap = await longestGap(page);
    const w = await probe(page);
    const notice = await until(page, noticeText, (text) => /^Stopped reading/.test(text));
    check(`${name}: stopped in its words, the rows before it kept`, w.ingest === 'stopped' && notice === `Stopped reading after row ${rowSaid(w.rows!)}: ${why}` && (all ? w.rows === rows : w.rows! > 0 && w.rows! <= rows), `${w.rows} rows of ${rows} before it; ${notice}`);
    check(`${name}: the page still answers`, gap < ANSWERS && (await command(page, 'filter label = refund')).length > 0, `${Math.round(gap)} ms between two frames at most`);
    await idle(page);
    await noChunkHeld(page, check, name);
  }
  await nothingHeld(page, check, 'after the bounds');
}

/** 6.4 GB of blank lines after half the log, some 7 MB on the disk: no row
 *  for the load's memory limit to meet, so the limit alone ends it. */
async function past(page: Page, check: Check): Promise<void> {
  const { before, rows } = halves();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await watchFrames(page);
  const blank = gzipSync(Buffer.alloc(64 << 20, '\n'));
  const file = writeParts('bounds-6gb.jsonl.gz', [gzipSync(before), ...Array<Buffer>(95).fill(blank)]);
  await longestGap(page);
  const started = Date.now();
  await open(page, file, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'bounds-6gb.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  const asked = Date.now();
  const answer = await command(page, 'jump 100');
  const answered = Date.now() - asked;
  const during = (await probe(page)).ingest;
  await waitProbe(page, "w.ingest === 'stopped' || w.ingest === 'done'", 2 * LONG);
  const gap = await longestGap(page);
  await idle(page);
  const w = await probe(page);
  const notice = await until(page, noticeText, (text) => /^Stopped reading/.test(text));
  check('a file that unzips past 6 GB: stopped in its words, its rows kept', w.ingest === 'stopped' && w.rows === rows && notice === `Stopped reading after row ${rowSaid(rows)}: the file unzips to more than 6.0 GB, the most Tycho loads. The rows before it are shown.`, `${w.rows} rows of ${rows}, ${Math.round((Date.now() - started) / 1000)} s; ${notice}`);
  check('and the page answers while it loads', during === 'loading' && answered < STEP && gap < ANSWERS, `${during}; the bar in ${answered} ms (${answer}); ${Math.round(gap)} ms between two frames at most`);
  await noChunkHeld(page, check, 'past 6 GB');
  await nothingHeld(page, check, 'after it');
}

/** How each load below ends: what the notice starts with, the log's entry
 *  (its head and reply run together), the status bar's words, and whether
 *  the facts' unzipped size is a stop's. */
async function ends(page: Page, check: Check): Promise<void> {
  const log = readFileSync(logFile().path);
  const write = (name: string, bytes: Buffer) => {
    writeFileSync(join(scratch, name), bytes);
    return join(scratch, name);
  };
  const whole = gzipSync(log);
  const half = log.indexOf(10, log.length >> 1) + 1;
  const small = Buffer.from('{"id":1,"city":"Paris"}\n{"id":2,"city":"Lyon"}\n');
  const zipped = 'the compressed file ends early. It may not have been downloaded whole.';
  const more = "the file goes on with bytes that aren't gzip. Rows may be missing.";
  const line = "a line after it isn't JSON. The rows before it are shown.";
  const damaged = 'the compressed file is damaged from there. The rows before it are shown.';
  const partway = "a checksum partway through the compressed file doesn't match its contents. Some of these rows may be wrong, and the rest aren't read.";
  const loaded = 'loaded, checksum wrong';
  const files: { file: string; why: string | null; status: RegExp; gzip: boolean }[] = [
    { file: write('ends-line.jsonl', Buffer.concat([log.subarray(0, half), Buffer.from('not json\n'), log.subarray(half)])), why: line, status: /stopped at [1-9]?\d%/, gzip: false },
    { file: write('ends-line.jsonl.gz', gzipSync(Buffer.concat([log.subarray(0, half), Buffer.from('not json\n'), log.subarray(half)]))), why: line, status: /stopped at [1-9]?\d%/, gzip: true },
    { file: write('ends-early.jsonl.gz', whole.subarray(0, Math.floor(whole.length * 0.9))), why: zipped, status: /stopped, file ends early/, gzip: true },
    { file: write('ends-more.jsonl.gz', Buffer.concat([whole, Buffer.from('left over')])), why: more, status: /stopped at 99%/, gzip: true },
    { file: write('ends-broken.jsonl.gz', Buffer.concat([gzipSync(log.subarray(0, half)), broken(gzipSync(log.subarray(half)))])), why: damaged, status: /stopped at [1-9]?\d%/, gzip: true },
    { file: write('ends-partway.jsonl.gz', Buffer.concat([wrongChecksum(gzipSync(log.subarray(0, half))), gzipSync(log.subarray(half))])), why: partway, status: /stopped at [1-9]?\d%/, gzip: true },
    { file: write('ends-checksum.jsonl.gz', wrongChecksum(whole)), why: null, status: new RegExp(loaded), gzip: true },
    { file: write('ends-small.jsonl.gz', wrongChecksum(gzipSync(small))), why: null, status: new RegExp(loaded), gzip: true },
    { file: write('ends-small-early.jsonl.gz', gzipSync(small).subarray(0, -8)), why: zipped, status: /stopped, file ends early/, gzip: true },
  ];
  const LATE = / \d keys? appeared after the first lines and (was|were) added as (a column|columns): /;
  for (const { file, why, status, gzip } of files) {
    const name = file.split('/').at(-1)!;
    await open(page, file, { way: 'drop' });
    await openLog(page);
    const rows = (await probe(page)).rows!;
    const checksum = "The file's checksum doesn't match";
    const [notice, head, reply] = why
      ? [`Stopped reading after row ${rowSaid(rows)}: ${why}`, `Stopped reading after row ${rowSaid(rows)}`, `${why[0]!.toUpperCase()}${why.slice(1)}`]
      : [`Read all ${rowSaid(rows)} rows, but the file's checksum doesn't match its contents. Some of these rows may be wrong.`, checksum, `All ${rowSaid(rows)} rows were read. Some of them may be wrong.`];
    const late = (await namesOf(page)).includes('error');
    const shown = await until(page, noticeText, (text) => text.startsWith(notice));
    check(`${name}: the notice says how it ended${late ? ', then its late columns' : ''}`, late ? shown.startsWith(notice) && LATE.test(shown.slice(notice.length)) : shown === notice, shown);
    check(`${name}: as an error`, (await page.locator('[data-notice]').getAttribute('data-notice')) === 'error', (await page.locator('[data-notice]').getAttribute('data-notice')) ?? 'none');
    const all = await entries(page);
    const said = all.filter((entry) => entry.startsWith(head));
    check(`${name}: the log says it once`, said.length === 1 && said[0]!.startsWith(`${head}${reply}`), said.join(' | ') || all.join(' | '));
    const menu = await facts(page);
    check(`${name}: its menu says it, and the load's words`, menu.text.includes(notice) && status.test(menu.text), menu.text);
    const size = menu.rows['Compressed with gzip'] ?? null;
    check(`${name}: the unzipped size among its facts`, gzip ? (why ? /^[\d.]+ [kM]?B unzipped before it stopped$/ : /^[\d.]+ [kM]?B unzipped$/).test(size ?? '') : size === null, `${size}; ${Object.keys(menu.rows).join(', ')}`);
    check(`${name}: the status bar says it`, status.test((await page.locator('footer').first().innerText()).replace(/\s+/g, ' ')), (await page.locator('footer').first().innerText()).replace(/\s+/g, ' '));
    if (why) {
      const answer = await command(page, 'sql');
      check(`${name}: "Copy as SQL" refused, read in part`, /Tycho read only part of this JSONL file/.test(answer), answer);
    } else {
      const copies = (await copied(page)).length;
      await share(page, 'sql');
      const sql = (await until(page, copied, (all) => all.length > copies)).at(-1) ?? '';
      await page.keyboard.press('Escape');
      check(`${name}: "Copy as SQL" stands`, sql.includes(`read_json('${name}'`), sql.slice(0, 160));
    }
  }

  // Whole: nothing said of its end, and its size only once it's in.
  await slow(page, 700);
  const zippedLog = write('ends-whole.jsonl.gz', whole);
  await open(page, zippedLog, { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'ends-whole.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  const loading = await facts(page);
  check('while it loads: a percent, and no unzipped size', /loading \d+% · [\d.]+ MB\/s/.test(loading.text) && !('Compressed with gzip' in loading.rows), loading.text);
  await slow(page, 0);
  await waitProbe(page, "w.ingest === 'done'", LONG);
  await idle(page);
  const done = await facts(page);
  const facted = Object.keys(done.rows);
  check('once whole: its unzipped size, after what it was read as', done.rows['Compressed with gzip'] === `${sizeSaid(log.length)} unzipped` && facted.indexOf('Compressed with gzip') === 1, `${done.rows['Compressed with gzip']}; ${facted.join(', ')}`);
  check('and the late columns alone in the notice', /^\d keys? appeared after the first lines/.test(await noticeText(page)), await noticeText(page));

  // Kept with a filter on a late column, then the same name cut before it.
  const kept = write('ends-kept.jsonl.gz', whole);
  await open(page, kept, { way: 'drop' });
  await command(page, 'filter error = timeout');
  await idle(page);
  await panel(page, 'columns', true);
  const keep = page.locator('[data-keep] [data-keep-switch]').first();
  await keep.click();
  await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
  await page.reload();
  write('ends-kept.jsonl.gz', whole.subarray(0, Math.floor(whole.length * 0.4)));
  await open(page, kept, { way: 'drop' });
  const both = await until(page, noticeText, (text) => /ends early/.test(text) && text.length > 160);
  check("a kept view the cut file doesn't fit: said after how the file ended", new RegExp(`^Stopped reading after row [\\d,]+: ${zipped.replaceAll('.', '\\.')} .*(error|fit)`).test(both), both);

  // A late column, a kept view that doesn't fit (it groups by a key only
  // the first file has), and the file cut, in one notice; "Forget it"
  // takes its own words alone.
  const three = write('ends-three.jsonl.gz', gzipSync(Buffer.concat([log, Buffer.from('{"gone":"x"}\n')])));
  await page.reload();
  await open(page, three, { way: 'drop' });
  await opensView(page, 'group gone');
  await idle(page);
  await keep.click();
  await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
  await page.reload();
  write('ends-three.jsonl.gz', whole.subarray(0, Math.floor(whole.length * 0.9)));
  await open(page, three, { way: 'drop' });
  const all = await until(page, noticeText, (text) => /isn't open/.test(text));
  const inOrder = [/^Stopped reading after row [\d,]+: the compressed file ends early/, LATE, /The kept view .* isn't open/].map((part) => all.search(part));
  const button = page.locator('[data-notice] [data-notice-button]');
  check('the end, the late columns, and a kept view in one notice, in that order', inOrder.every((at, i) => at >= 0 && (i === 0 || at > inOrder[i - 1]!)) && (await button.innerText()) === 'Forget it', all);
  await button.click();
  const forgot = await until(page, noticeText, (text) => !/isn't open/.test(text));
  check('"Forget it" leaves the end and the late columns said', /ends early/.test(forgot) && LATE.test(forgot) && (await button.count()) === 0, forgot || 'no notice');

  // A link offered while the file loads: there once it's cut, and taken.
  await opensView(page, 'group label');
  await idle(page);
  await share(page, 'link');
  const link = new URL((await until(page, copied, (texts) => /#view=/.test(texts.at(-1) ?? ''))).at(-1)!);
  await page.keyboard.press('Escape');
  await slow(page, 700);
  await open(page, join(scratch, 'ends-early.jsonl.gz'), { wait: false, way: 'drop' });
  await waitProbe(page, "w.name === 'ends-early.jsonl.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await page.evaluate((hash) => (location.hash = hash), link.hash);
  const offer = await until(page, noticeText, (text) => /^A link brought the view/.test(text));
  await slow(page, 0);
  await waitProbe(page, "w.ingest === 'stopped'", LONG);
  await idle(page);
  const offered = await until(page, noticeText, (text) => /ends early/.test(text));
  check("a link offered while the file loads: its offer stands beside the end", offered.endsWith(offer) && /^Stopped reading/.test(offered) && LATE.test(offered) && (await button.innerText().catch(() => '')) === 'Open the view', `${offer}; ${offered}`);
  if (await button.count()) await button.click();
  await idle(page);
  const front = (await views(page)).find((view) => view.current)?.name;
  check('and "Open the view" opens it, the end still said', front === 'by label' && /ends early/.test(await noticeText(page)) && !/A link brought/.test(await noticeText(page)), `${front}; ${await noticeText(page)}`);
  await nothingHeld(page, check, 'after the ends');
}

async function phone(page: Page, check: Check): Promise<void> {
  const file = caseFile(['keys.jsonl', 'keys-later.jsonl']);
  await open(page, file.path);
  await page.locator('header button[aria-label^="Views: "]:visible').click();
  await page.waitForSelector('[data-file-head] [data-read-facts]', { timeout: STEP });
  const head = (await page.locator('[data-file-head]').innerText()).replace(/\s+/g, ' ');
  const button = await page.locator('[data-file-head] [data-read-open]').count();
  check("at a phone the facts head the views list, with nothing to correct", /JSONL · /.test(head) && /JSONL, one object on each line/.test(head) && /First appears? at row/.test(head) && button === 0, head.slice(0, 200));
  await page.keyboard.press('Escape');
  const notice = await until(page, noticeText, (t) => /appeared after the first lines/.test(t));
  check('and the late columns\' notice', notice === '2 keys appeared after the first lines and were added as columns: late, second_late.', notice);
}

const SCENARIOS: { name: string; run: (page: Page, check: Check) => Promise<void>; width?: number; needs?: string }[] = [
  { name: 'cases', run: cases },
  { name: 'zipped', run: zippedCases },
  { name: 'refusals', run: refusals },
  { name: 'held', run: held },
  { name: 'late', run: late },
  { name: 'flat', run: flat },
  { name: 'nested', run: nested, needs: join(DROP, 'nested-lists.parquet') },
  { name: 'views', run: viewsScenario },
  { name: 'export', run: exportScenario },
  { name: 'kept', run: kept },
  { name: 'phone', run: phone, width: 390 },
  { name: 'gzip', run: gzip },
  { name: 'ends', run: ends },
  { name: 'bounds', run: bounds },
  { name: 'past', run: past },
];
const unknown = (only ?? []).filter((name) => !SCENARIOS.some((scenario) => scenario.name === name));
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.map((scenario) => scenario.name).join(', ')}; got ${unknown.join(', ')}`);
  process.exit(2);
}

/** Against a release build the page's first-paint set is known: every
 *  other request before `gpui:first-frame` is one too early. Against the
 *  dev server, Vite's own requests start whenever it likes. */
const RELEASE = url.port !== '5173';
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
let failures = 0;
for (const name of browsers) {
  const type = TYPES[name];
  if (!type) {
    console.error(`--browsers takes chromium, firefox, webkit; got ${name}`);
    process.exit(2);
  }
  const browser = await type.launch();
  try {
    for (const scenario of SCENARIOS.filter((scenario) => !only || only.includes(scenario.name))) {
      const outcomes: Outcome[] = [];
      const errors: Array<string | Promise<string>> = [];
      if (scenario.needs && !existsSync(scenario.needs)) {
        failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(9)}FAIL  its file: ${scenario.needs} is missing; build it with \`just tycho nested-files nested-\``);
        continue;
      }
      const width = scenario.width ?? 1440;
      const context = await browser.newContext({ viewport: { width, height: width < 640 ? 844 : 900 }, acceptDownloads: true });
      const away: string[] = [];
      context.on('request', (request: Request) => {
        const at = request.url();
        if (!/^(data|blob):/.test(at) && new URL(at).origin !== url.origin) away.push(at);
      });
      try {
        await context.addInitScript(instrument);
        const page = await context.newPage();
        page.on('pageerror', (error) => errors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') errors.push(said(message));
        });
        await page.goto(url.href);
        await scenario.run(page, (what, ok, detail) => outcomes.push({ what, ok, detail }));
        if (RELEASE && name === 'chromium') {
          const early = await page.evaluate(() => {
            const frame = performance.getEntriesByName('gpui:first-frame', 'mark')[0]?.startTime ?? 0;
            return performance.getEntriesByType('resource').filter((entry) => entry.startTime < frame).map((entry) => entry.name);
          });
          const stray = early.filter((at) => !/^(data|blob):/.test(at) && !firstPaintRequest(at));
          outcomes.push({ what: "no request before the first frame but the page's own", ok: stray.length === 0, detail: stray.slice(0, 3).join(', ') || 'none' });
        }
      } catch (error) {
        const where = error instanceof Error ? (error.stack ?? '').split('\n').filter((line) => line.includes('jsonl.ts:')).slice(0, 3).map((line) => line.trim().replace(/^at /, '').replace(/\(.*jsonl\.ts:(\d+):\d+\)/, 'line $1')).join(' < ') : '';
        outcomes.push({ what: 'the run finished', ok: false, detail: `${error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error)} ${where}` });
      } finally {
        await context.close();
      }
      outcomes.push({ what: 'no request left the origin', ok: away.length === 0, detail: away.slice(0, 3).join(', ') || 'none' });
      for (const error of (await Promise.all(errors)).filter((error) => !EXPECTED_ERRORS.test(error))) outcomes.push({ what: 'no console error', ok: false, detail: error.split('\n')[0]! });
      for (const outcome of outcomes) {
        if (!outcome.ok) failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
      }
    }
  } finally {
    await browser.close();
  }
}
console.log(`\nThe files written here are left in ${scratch}.`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
