// Writes the tall table's cell fixture (components/tall-table/fixtures/
// cells.json) from the GPUI contender: the values come from the data file,
// and the budgets and the text from what the contender draws.
//
// 1. Native DuckDB (data/'s) picks rows from each float column of the data
//    file: its smallest and largest values, the longest texts, the smallest
//    magnitudes, a whole number, a NULL, and rows spread through the file.
// 2. The contender's release build, opened with `?measure&cells` (the table
//    probes its cells), jumps to each row and reads what it drew
//    (`__contender.cells`) and how it laid the columns out
//    (`__contender.columns`, the table's `ColumnProbe`s), on a page wide
//    enough to show every column. The budgets are read at DPR 2 and DPR 1
//    and must agree.
// 3. Each drawn value must be DuckDB's (its exact text parses to the same
//    double, or both are NULL), so the fixture pins the file's values.
//
// Then the same for each scenario but Big file (`scenarios`: the wide
// sheet's file on the `wide` build at its default stop, a few of its float
// columns: the ones on screen at the sideways scroll's 0), each section its
// own columns, budgets, and cells. A file of text alone (the admin
// table's, on the base build) is sampled as text: every column, its rows
// picked by their characters, each drawn text DuckDB's to the byte.
//
// The component's native test (`cargo test -p seiza-tall-table`) checks
// the table still draws this text; the TanStack contender's tests check
// its own against it.
//
// Usage: node apps/observatory/perf/cell-fixture.ts [--check]
// --check: compare with the committed fixture instead of writing it. Needs
// `just observatory data`; run `just observatory gpui-build` and
// `gpui-build wide` first.

import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { chromium, type Browser } from '@playwright/test';
import { flag, hideDevicePixelContentBox } from '../../../shared-web/perf/protocol.ts';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { ALL_SCENARIOS, BIG_FILE, type Level } from '../contenders/scenarios.ts';
import { MARKS, dataFile, problems, serveGpui, nativeDuckDB } from './harness.ts';

const PORT = 4313;
/** What each scenario but Big file samples, by its id: the port its
 *  level's build is served on and the float columns picked (`undefined`:
 *  every one), or `null` for one that isn't sampled; `text`, a file of
 *  text alone, every column sampled as text. The wide sheet's are
 *  the float columns on screen at the sideways scroll's 0 (the first
 *  painted ones), so a jump draws them. Market watch isn't: its cells are
 *  its formats', which `cells.json`'s `format` section pins, and the feed
 *  moves them (`perf/market.ts` checks them against the feed's fold). Nor
 *  is live tail: it has no float column, its time's text is
 *  `timestamp_text`'s, and `perf/tail.ts` checks its cells against native
 *  DuckDB's rows through the replay. Nor is the monitoring wall: its
 *  formats are market watch's (`format`). No check of its cells exists yet:
 *  each table's on both sides after a fixed run of ticks is the wall
 *  level's own check script's to do, once both sides build it. */
const SAMPLED: Record<string, { port: number; only?: string[]; text?: true } | null> = {
  'wide-sheet': { port: 4348, only: ['Latitude', 'Jan 1', 'Jan 2', 'Jan 15'] },
  'market-watch': null,
  'live-tail': null,
  'monitoring-wall': null,
  // Its five columns are text; its names hold 18 scripts and its flags
  // regional indicators, which both sides must draw as the file has them.
  'admin-table': { port: PORT, text: true },
};
const fixturePath = fileURLToPath(new URL('../../../components/tall-table/fixtures/cells.json', import.meta.url));
/** The fixture's synthetic values, which this script keeps as they are: no
 *  value in the data file is long enough for its column to round it, so
 *  these exercise the rounding at the same budgets (README.md). */
const kept = existsSync(fixturePath) ? (JSON.parse(readFileSync(fixturePath, 'utf8')) as { rounding?: unknown[]; number_px?: number; resize?: unknown; format?: unknown; dates?: unknown; timestamp_text?: unknown }) : {};
const rounding = kept.rounding ?? [];
if (rounding.length === 0) throw new Error(`no rounding cases in ${fixturePath}: restore them before writing`);
/** GPUI's widest number advance and the widths it gives budgets at
 *  (`resize`), kept as they are too: the budgets drawn here must agree. */
const { number_px: numberPx, resize, format, dates, timestamp_text: timestampText } = kept;
if (numberPx === undefined || resize === undefined) throw new Error(`no number_px or resize section in ${fixturePath}: restore them before writing`);
/** The format's advances and cases (`format`), the table's own: kept as
 *  they are. */
if (format === undefined) throw new Error(`no format section in ${fixturePath}: restore it before writing`);
/** A date column's forms (`dates`, `format`'s), the table's own and run
 *  natively: kept as they are. */
if (dates === undefined) throw new Error(`no dates section in ${fixturePath}: restore it before writing`);
/** A TIMESTAMP's text (`timestamp_text`, live tail's), hand-written: kept as it is. */
if (timestampText === undefined) throw new Error(`no timestamp_text section in ${fixturePath}: restore it before writing`);
const manifest = JSON.parse(readFileSync(new URL('../data/MANIFEST.json', import.meta.url), 'utf8')) as Record<string, { sha256: string }>;

// --- the rows, from native DuckDB ---

const conn = await nativeDuckDB();
const rowsOf = async (sql: string) => (await conn.runAndReadAll(sql)).getRows();

/**
 * A double's exact text as the table writes it (Rust's `{:?}`): the
 * shortest round-trip digits, in scientific notation below 1e-4 or from
 * 1e16 up, plain otherwise, a whole number with `.0`. Only picks rows here;
 * each drawn cell's `exact` is checked against it.
 */
function tableText(value: number): string {
  if (Number.isNaN(value)) return 'NaN';
  if (!Number.isFinite(value)) return value > 0 ? 'inf' : '-inf';
  if (value === 0) return Object.is(value, -0) ? '-0.0' : '0.0';
  const [mantissa = '', exponent = '0'] = value.toExponential().split('e');
  const exp = Number(exponent);
  const sign = value < 0 ? '-' : '';
  const digits = mantissa.replace('-', '').replace('.', '');
  const abs = Math.abs(value);
  if (abs >= 1e16 || abs < 1e-4) return `${sign}${digits[0]}${digits.length > 1 ? `.${digits.slice(1)}` : ''}e${exp}`;
  if (exp < 0) return `${sign}0.${'0'.repeat(-exp - 1)}${digits}`;
  const whole = digits.slice(0, exp + 1).padEnd(exp + 1, '0');
  const fraction = digits.slice(exp + 1);
  return `${sign}${whole}.${fraction || '0'}`;
}

interface ColumnProbe {
  name: string;
  kind: string;
  width: number;
  budget: number;
}
interface CellProbe {
  row: number;
  column: number;
  exact: string;
  shown: string;
}
type Global = { __contender?: { columns?: ColumnProbe[]; cells?: CellProbe[]; replay: { jump(fraction: number): Promise<void> } } };
interface FixtureCell {
  column: string;
  row: number;
  value: string | null;
  exact: string;
  shown: string;
}

/** A text cell's picks: the row's non-ASCII characters by their 128-code-point
 *  block, sorted, so each script (and each mix of them) is one key. */
const blocksOf = (text: string): string =>
  [...new Set([...text].map((ch) => ch.codePointAt(0)!).filter((cp) => cp > 0x7f).map((cp) => cp >> 7))].sort((a, b) => a - b).join(',');

/** What one file's section holds, and what a run found wrong. */
interface Sampled {
  columns: { name: string; kind: string; width: number; budget: number }[];
  cells: FixtureCell[];
  rounded: number;
}

/**
 * One file's section: native DuckDB picks rows of `path`'s float columns
 * (all of them, or `only`), the contender at `level` (its URL's query
 * `query`) draws them, and every drawn value must be DuckDB's.
 * `budgetRule`: check the base's budget rule (`column.rs`) at `number_px`.
 */
async function sample(browser: Browser, spec: { path: string; level: Level; port: number; query: string; only?: string[]; budgetRule: boolean; text?: true }, failures: string[]): Promise<Sampled> {
  const file = `read_parquet('${spec.path.replaceAll("'", "''")}', file_row_number = true)`;
  const count = Number((await rowsOf(`SELECT count(*) FROM ${file}`))[0]![0]);
  const described = await rowsOf(`DESCRIBE SELECT * FROM read_parquet('${spec.path.replaceAll("'", "''")}')`);
  if (spec.text) return sampleText(browser, spec, file, count, described, failures);
  // The fixture's values are f64 (`CellValue::Float`); a FLOAT column's
  // exact text is an f32's, which this script and the native test don't read.
  if (described.some((row) => row[1] === 'FLOAT')) throw new Error(`${spec.path} has a FLOAT column: the cell fixture holds DOUBLEs only`);
  const floats = described.filter((row) => row[1] === 'DOUBLE' && (!spec.only || spec.only.includes(String(row[0])))).map((row) => String(row[0]));
  if (floats.length === 0 || (spec.only && floats.length !== spec.only.length)) throw new Error(`${spec.path}: float columns ${floats.join(', ')}, wanted ${spec.only?.join(', ') ?? 'some'}`);

  /** The row whose value in `column` has the longest table text, and its length. */
  async function longestRow(column: string): Promise<[number, number]> {
    const c = `"${column.replaceAll('"', '""')}"`;
    let best: [number, number] = [-1, -1];
    for (const [row, value] of await rowsOf(`SELECT file_row_number, ${c} FROM ${file} WHERE ${c} IS NOT NULL`)) {
      const length = tableText(Number(value)).length;
      if (length > best[1]) best = [Number(row), length];
    }
    return best;
  }

  /** Rows (file_row_number) whose values in `column` test the formatting. */
  async function rowsFor(column: string): Promise<number[]> {
    const c = `"${column.replaceAll('"', '""')}"`;
    const picks = [
      `SELECT file_row_number FROM ${file} WHERE ${c} IS NOT NULL ORDER BY ${c}, file_row_number LIMIT 2`,
      `SELECT file_row_number FROM ${file} WHERE ${c} IS NOT NULL ORDER BY ${c} DESC, file_row_number LIMIT 2`,
      // DuckDB's text for a double isn't the table's; the longest by the
      // table's text is `longestRow`'s.
      `SELECT file_row_number FROM ${file} WHERE ${c} IS NOT NULL ORDER BY length(${c}::VARCHAR) DESC, file_row_number LIMIT 4`,
      `SELECT file_row_number FROM ${file} WHERE ${c} <> 0 ORDER BY abs(${c}), file_row_number LIMIT 3`,
      `SELECT file_row_number FROM ${file} WHERE ${c} = 0 ORDER BY file_row_number LIMIT 1`,
      `SELECT file_row_number FROM ${file} WHERE ${c} = floor(${c}) AND ${c} <> 0 ORDER BY file_row_number LIMIT 1`,
      `SELECT file_row_number FROM ${file} WHERE ${c} < 0 ORDER BY file_row_number LIMIT 2`,
      `SELECT file_row_number FROM ${file} WHERE ${c} IS NULL ORDER BY file_row_number LIMIT 1`,
      // Spread through the file: every tenth of it, the first value there.
      `SELECT min(file_row_number) FROM ${file} WHERE ${c} IS NOT NULL GROUP BY file_row_number * 10 // ${count} ORDER BY 1`,
    ];
    const [longest, length] = await longestRow(column);
    longestText.set(column, length);
    const rows: number[] = [longest];
    for (const sql of picks) rows.push(...(await rowsOf(sql)).map((row) => Number(row[0])));
    return rows;
  }

  /** Each column's longest table text, over every value in the file. */
  const longestText = new Map<string, number>();
  const wanted = new Set<number>();
  for (const column of floats) for (const row of await rowsFor(column)) wanted.add(row);
  const targets = [...wanted].sort((a, b) => a - b);
  const quoted = floats.map((column) => `"${column.replaceAll('"', '""')}"`).join(', ');
  const values = new Map<number, (number | null)[]>();
  for (const row of await rowsOf(`SELECT file_row_number, ${quoted} FROM ${file} WHERE file_row_number IN (${targets.join(', ')})`)) {
    values.set(Number(row[0]), row.slice(1).map((value) => (value === null ? null : Number(value))));
  }
  console.log(`${spec.path.slice(spec.path.lastIndexOf('/') + 1)}: native DuckDB: ${count} rows; float columns ${floats.join(', ')}; ${targets.length} rows picked; longest table text ${[...longestText].map(([column, length]) => `${column} ${length}`).join(', ')}`);

  // --- what the contender draws ---

  const drawn = (url: string, dpr: number, rows: number[]) => drawnCells(browser, spec, count, floats, url, dpr, rows);

  const server = await serveGpui(spec.port, undefined, spec.level);
  try {
    const atTwo = await drawn(server.url, 2, targets);
    const atOne = await drawn(server.url, 1, []);
    failures.push(...atTwo.problems, ...atOne.problems);
    const budgets = (columns: ColumnProbe[]) => JSON.stringify(columns.map(({ name, kind, budget }) => ({ name, kind, budget })));
    if (budgets(atTwo.columns) !== budgets(atOne.columns)) failures.push(`${spec.level}: the budgets differ by DPR: ${budgets(atTwo.columns)} vs ${budgets(atOne.columns)}`);

    const floatColumns = floats.map((name) => {
      const index = atTwo.columns.findIndex((column) => column.name === name);
      const column = atTwo.columns[index];
      if (!column || column.kind !== 'float') throw new Error(`the contender lays ${name} out as ${column?.kind ?? 'nothing'}`);
      return { index, ...column };
    });
    // The table's budget rule (`column.rs`): a pixel short of the room, at the widest number advance.
    if (spec.budgetRule)
      for (const column of floatColumns) {
        const budget = Math.max(1, Math.floor((column.width - 16 - 1) / numberPx!));
        if (budget !== column.budget) failures.push(`${column.name}: budget ${column.budget} at ${column.width} px, but number_px ${numberPx} gives ${budget}`);
      }
    const seen = new Set<string>();
    const cells: FixtureCell[] = [];
    for (const [position, column] of floatColumns.entries()) {
      for (const cell of atTwo.cells.filter((cell) => cell.column === column.index).sort((a, b) => a.row - b.row)) {
        const value = values.get(cell.row)?.[position];
        if (value === undefined) {
          failures.push(`row ${cell.row} wasn't picked`);
          continue;
        }
        // The contender drew the file's value.
        // Compared as text: NaN never equals itself, and Rust writes `inf`.
        const same = cell.exact === (value === null ? 'NULL' : tableText(value));
        if (!same) failures.push(`${column.name} row ${cell.row}: drawn ${cell.exact}, DuckDB ${value} (${value === null ? 'NULL' : tableText(value)})`);
        const key = `${column.name} ${value === null ? 'null' : String(value)}`;
        if (seen.has(key)) continue;
        seen.add(key);
        cells.push({ column: column.name, row: cell.row, value: value === null ? null : String(value), exact: cell.exact, shown: cell.shown });
      }
    }
    const rounded = cells.filter((cell) => cell.shown !== cell.exact && cell.value !== null).length;
    // Whether anything in the file rounds: its longest text against its budget.
    for (const column of floatColumns) {
      const longest = longestText.get(column.name) ?? 0;
      if (longest > column.budget && rounded === 0) failures.push(`${column.name}: a value of ${longest} characters rounds at ${column.budget}, but no drawn cell did`);
    }
    console.log(`  budgets: ${floatColumns.map((column) => `${column.name} ${column.budget}`).join(', ')} (width ${floatColumns.map((column) => column.width).join('/')} px); ${cells.length} cells, ${rounded} rounded`);
    return { columns: floatColumns.map(({ name, kind, width, budget }) => ({ name, kind, width, budget })), cells, rounded };
  } finally {
    await server.close();
  }
}

/**
 * A file of text alone (the admin table's): every column, the rows picked
 * by their characters (each column's longest and shortest text, the first
 * row of each set of non-ASCII blocks any column holds, so every script
 * and the flags, and every tenth of the file), and every drawn text must
 * be DuckDB's to the byte, exact and shown (no text in it has a line
 * break, the one thing the table rewrites). Its columns: each one's
 * width as laid out by kind, which both sides must match.
 */
async function sampleText(browser: Browser, spec: { path: string; level: Level; port: number; query: string }, file: string, count: number, described: unknown[][], failures: string[]): Promise<Sampled> {
  const names = described.map((row) => String(row[0]));
  const notText = described.filter((row) => row[1] !== 'VARCHAR');
  if (notText.length) throw new Error(`${spec.path}: sampled as text, but ${notText.map((row) => `${row[0]} is ${row[1]}`).join(', ')}`);
  const quoted = names.map((name) => `"${name.replaceAll('"', '""')}"`).join(', ');
  const all = new Map<number, (string | null)[]>();
  for (const row of await rowsOf(`SELECT file_row_number, ${quoted} FROM ${file} ORDER BY file_row_number`)) all.set(Number(row[0]), row.slice(1).map((value) => (value === null ? null : String(value))));
  const wanted = new Set<number>();
  const blocks = new Set<string>();
  const chars = (text: string | null) => (text === null ? -1 : [...text].length);
  for (const [at] of names.entries()) {
    const byLength = [...all].sort(([a, x], [b, y]) => chars(x[at]!) - chars(y[at]!) || a - b);
    wanted.add(byLength[0]![0]);
    wanted.add(byLength.at(-1)![0]);
  }
  for (const [row, values] of all) {
    for (const value of values) {
      const key = blocksOf(value ?? '');
      if (key === '' || blocks.has(key)) continue;
      blocks.add(key);
      wanted.add(row);
    }
    if (row % Math.max(1, Math.floor(count / 10)) === 0) wanted.add(row);
  }
  const targets = [...wanted].sort((a, b) => a - b);
  console.log(`${spec.path.slice(spec.path.lastIndexOf('/') + 1)}: native DuckDB: ${count} rows; text columns ${names.join(', ')}; ${targets.length} rows picked (${blocks.size} sets of non-ASCII blocks)`);

  const server = await serveGpui(spec.port, undefined, spec.level);
  try {
    const atTwo = await drawnCells(browser, spec, count, names, server.url, 2, targets);
    const atOne = await drawnCells(browser, spec, count, names, server.url, 1, []);
    failures.push(...atTwo.problems, ...atOne.problems);
    const layout = (columns: ColumnProbe[]) => JSON.stringify(columns.map(({ name, kind, width, budget }) => ({ name, kind, width, budget })));
    if (layout(atTwo.columns) !== layout(atOne.columns)) failures.push(`${spec.level}: the columns differ by DPR: ${layout(atTwo.columns)} vs ${layout(atOne.columns)}`);
    const columns = names.map((name) => {
      const index = atTwo.columns.findIndex((column) => column.name === name);
      const column = atTwo.columns[index];
      if (!column || column.kind !== 'text') throw new Error(`the contender lays ${name} out as ${column?.kind ?? 'nothing'}`);
      return { index, ...column };
    });
    const cells: FixtureCell[] = [];
    for (const [position, column] of columns.entries()) {
      for (const cell of atTwo.cells.filter((cell) => cell.column === column.index).sort((a, b) => a.row - b.row)) {
        const value = all.get(cell.row)?.[position];
        if (value === undefined) {
          failures.push(`row ${cell.row} wasn't picked`);
          continue;
        }
        const exact = value ?? 'NULL';
        if (cell.exact !== exact || cell.shown !== exact) failures.push(`${column.name} row ${cell.row}: drawn ${JSON.stringify(cell.exact)} (shown ${JSON.stringify(cell.shown)}), DuckDB ${JSON.stringify(value)}`);
        cells.push({ column: column.name, row: cell.row, value, exact: cell.exact, shown: cell.shown });
      }
    }
    const missing = targets.filter((row) => !cells.some((cell) => cell.row === row));
    if (missing.length) failures.push(`rows ${missing.join(', ')}: not drawn`);
    console.log(`  columns: ${columns.map((column) => `${column.name} ${column.width} px`).join(', ')}; ${cells.length} cells`);
    return { columns: columns.map(({ name, kind, width, budget }) => ({ name, kind, width, budget })), cells, rounded: 0 };
  } finally {
    await server.close();
  }
}

/** The contender's columns at `dpr`, and, with `rows`, the cells it drew
 *  in the columns `names` for each (jumped to one at a time). Wide enough
 *  to show every base column. */
async function drawnCells(browser: Browser, spec: { query: string }, count: number, names: string[], url: string, dpr: number, rows: number[]) {
  const context = await browser.newContext({ viewport: { width: 2560, height: 900 }, deviceScaleFactor: dpr });
  if (dpr !== 1) await context.addInitScript(hideDevicePixelContentBox);
  const page = await context.newPage();
  const found = problems(page);
  await page.goto(`${url}?measure&cells${spec.query}`);
  await waitMark(page, MARKS.filled, 0);
  const columns = await page
    .waitForFunction(() => (globalThis as Global).__contender?.columns ?? false, null, { timeout: 60_000 })
    .then(async (handle) => (await handle.jsonValue()) as ColumnProbe[]);
  const indices = names.map((name) => columns.findIndex((column) => column.name === name));
  const missing = names.filter((_, at) => indices[at] === -1);
  if (missing.length) throw new Error(`the contender lays out no ${missing.join(', ')} (its columns: ${columns.map((column) => column.name).join(', ')})`);
  const cells: CellProbe[] = [];
  for (const row of rows) {
    await page.evaluate((fraction) => (globalThis as Global).__contender!.replay.jump(fraction), (row + 0.5) / count);
    // The jump resolves once the view is filled; its frame's cells hold the row.
    const drawnRow = await page
      .waitForFunction(
        ({ row, indices }) => {
          const cells = ((globalThis as Global).__contender?.cells ?? []).filter((cell) => cell.row === row && indices.includes(cell.column));
          return cells.length === indices.length ? cells : false;
        },
        { row, indices },
        { timeout: 30_000, polling: 20 },
      )
      .then(async (handle) => (await handle.jsonValue()) as CellProbe[]);
    cells.push(...drawnRow);
  }
  await context.close();
  return { columns, cells, problems: found };
}

const failures: string[] = [];
const browser = await chromium.launch({ channel: 'chromium' });
let fixture: unknown;
try {
  const base = await sample(browser, { path: dataFile, level: 'base', port: PORT, query: '', budgetRule: true }, failures);
  // Each scenario but Big file (the top section's), at its default stop, as `SAMPLED` says.
  const scenarios: Record<string, unknown> = {};
  for (const scenario of ALL_SCENARIOS.filter((scenario) => scenario.id !== BIG_FILE.id)) {
    if (!Object.hasOwn(SAMPLED, scenario.id)) throw new Error(`${scenario.id}: not in SAMPLED (sampled or not)`);
    const sampled = SAMPLED[scenario.id];
    if (!sampled) continue;
    const stop = scenario.stops.find((stop) => stop.id === scenario.defaultStop)!;
    const path = fileURLToPath(new URL(`../data/${scenario.data}`, import.meta.url));
    const section = await sample(browser, { path, level: scenario.level, port: sampled.port, query: `&scenario=${scenario.id}&stop=${stop.id}`, only: sampled.only, budgetRule: false, text: sampled.text }, failures);
    scenarios[scenario.id] = {
      source: { file: `apps/observatory/data/${scenario.data}`, sha256: manifest[scenario.data]!.sha256, stop: stop.id, contender: `tall-table-gpui at the ${scenario.level} level, release build, Chromium, 2560x900 at DPR 2 (budgets the same at DPR 1)` },
      ...section,
      rounded: undefined,
    };
  }
  fixture = {
    about:
      "Cell text: each float column's budget as the GPUI contender laid it out (its ColumnProbe); values from the data file with the exact text and the shown text the contender drew (cells, written by apps/observatory/perf/cell-fixture.ts); synthetic values the same columns round (rounding, kept by it); with resize, GPUI's widest number advance (number_px) and widths with the budgets they give (resize, both kept by it); with format, the characters' advances and formatted cases (format, kept by it) and a date column's forms (dates, hand-written, kept by it); a TIMESTAMP's text as live tail draws it (timestamp_text, hand-written, kept by it); and each scenario but the asteroids its own columns and cells, drawn at its default stop (scenarios; a file of text alone, every column as text). See README.md.",
    source: { file: 'apps/observatory/data/asteroids.parquet', sha256: manifest['asteroids.parquet']!.sha256, contender: 'tall-table-gpui, release build, Chromium, 2560x900 at DPR 2 (budgets the same at DPR 1)' },
    number_px: numberPx,
    columns: base.columns,
    cells: base.cells,
    rounding,
    resize,
    format,
    dates,
    timestamp_text: timestampText,
    scenarios,
  };
} finally {
  await browser.close();
}

if (failures.length > 0) {
  for (const failure of failures) console.error(`FAIL: ${failure}`);
  process.exit(1);
}
const text = `${JSON.stringify(fixture, null, 2)}\n`;
if (flag('check')) {
  if (readFileSync(fixturePath, 'utf8') !== text) {
    console.error('FAIL: the contender draws other text than components/tall-table/fixtures/cells.json holds');
    process.exit(1);
  }
  console.log('the committed cell fixture matches what the contender draws');
} else {
  writeFileSync(fixturePath, text);
  console.log("wrote components/tall-table/fixtures/cells.json");
}
