// The table Tycho makes of a workbook of `fixtures-src/xlsx/`, from its cells
// by hand (`xlsx-expected.ts`) and the rules decided for them
// (`docs/DECISIONS.md`, "Scope", 2026-12-30): what a column of these cells is,
// what each cell reads as there, and which rows and columns there are. Held to
// by `xlsx-check.ts` on native DuckDB and `perf/xlsx.ts` through the page;
// written apart from the crate's own code, which it judges.

import { cellsOf, EXPECTED, headerOf } from './xlsx-expected.ts';

export interface Table {
  /** The sheet's row, from 1, that names the columns. */
  header: number | null;
  columns: { name: string; type: string }[];
  /** Each cell as DuckDB's text of it; null is an empty one. */
  rows: (string | null)[][];
}

const kind = (cell: string) => cell[0] ?? '';
const value = (cell: string) => cell.slice(2);

/** Where the rule names another row than the hand's (`docs/research/tycho-excel.md`
 *  at the repo root, "The header row"): a header of two merged rows, whose
 *  upper one is taken. */
const RULE: Record<string, number> = { 'merged.xlsx': 0 };

/** Where the hand's cells are of another sheet than the one a workbook opens
 *  at: that one's own. */
const OPENS_AT: Record<string, string[]> = { 'sheets.xlsx': ['t:what', 't:the summary'] };
/** An empty text as Numbers saves a formula's: a cell of a text's type with no
 *  value, which the reader can't tell from no result
 *  (`docs/research/tycho-excel.md` at the repo root). */
const NUMBERS = 'saved-formulas-numbers.xlsx';

/** The type a column of these cells has; one with no value is text. */
function typeOf(cells: string[]): string {
  const kinds = new Set(cells.filter((cell) => cell !== '' && !'ex'.includes(kind(cell))).map((cell) => (value(cell).startsWith('1900-02-29') ? 't' : kind(cell))));
  const only = (letters: string) => [...kinds].every((k) => letters.includes(k));
  if (kinds.size === 0) return 'VARCHAR';
  if (only('n')) {
    const whole = cells.filter((cell) => kind(cell) === 'n').every((cell) => Number.isInteger(Number(value(cell))) && Math.abs(Number(value(cell))) <= 2 ** 53);
    return whole ? 'BIGINT' : 'DOUBLE';
  }
  if (only('d')) return 'DATE';
  if (only('ds')) return 'TIMESTAMP';
  if (only('h')) return 'TIME';
  if (only('l')) return 'INTERVAL';
  if (only('b')) return 'BOOLEAN';
  return 'VARCHAR';
}

/** A cell as its column's type reads it, in DuckDB's text. */
function read(cell: string, type: string): string | null {
  const [k, v] = [kind(cell), value(cell)];
  if (k === '' || k === 'x') return null;
  if (type === 'VARCHAR') return k === 's' ? v.replace(/ 00:00:00$/, '') : v;
  if (k === 'e') return null;
  if (type === 'TIMESTAMP' && k === 'd') return `${v} 00:00:00`;
  return v;
}

export function tableOf(name: string): Table {
  const cells = OPENS_AT[name] ?? EXPECTED[name]!.cells.map((line) => (name === NUMBERS ? line.replace(/t:$/, '') : line));
  const all = cellsOf({ sheets: [], cells });
  const header = RULE[name] ?? headerOf(name);
  const holds = (cell: string | undefined) => cell !== undefined && cell !== '' && cell !== 'x';
  const under = (header === null ? all : all.slice(header + 1)).filter((row) => row.some(holds));
  const names = header === null ? [] : all[header]!;
  const width = Math.max(...all.map((row) => row.length));
  const at = Array.from({ length: width }, (_, x) => x).filter((x) => holds(names[x]) || under.some((row) => holds(row[x])));
  const taken = new Set<string>();
  const columns = at.map((x) => {
    const said = holds(names[x]) ? value(names[x]!) : `column${x}`;
    let given = said;
    for (let n = 1; taken.has(given.toLowerCase()); n++) given = `${said}_${n}`;
    taken.add(given.toLowerCase());
    return { name: given, type: typeOf(under.map((row) => row[x] ?? '')) };
  });
  return { header: header === null ? null : header + 1, columns, rows: under.map((row) => at.map((x, i) => read(row[x] ?? '', columns[i]!.type))) };
}

/** Whether DuckDB's text `got` is the cell `want`: a number by its value,
 *  since a double's digits are written more than one way. */
export function same(got: string | null, want: string | null, type: string): boolean {
  if (got === null || want === null) return got === want;
  if (got === want) return true;
  const number = type === 'BIGINT' || type === 'DOUBLE';
  // A column of text holds a number as the reader writes it: `1e-07`.
  const written = type === 'VARCHAR' && /^-?[\d.]+(e[+-]\d+)?$/.test(got) && /^-?[\d.]+(e\d+)?$/.test(want) && !/^0\d/.test(got);
  return (number || written) && Number(got) === Number(want);
}
