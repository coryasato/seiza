// Holds a reader's answer of a workbook to its cells by hand
// (`data/xlsx-expected.ts`), one judge for every way tried: DuckDB's
// extension (`xlsx-read.ts`) and once the Rust reader Tycho took (its own check now, `data/xlsx-check.ts`).
//
// A cell is right when it is the stored value with its kind. In a column
// that holds more than one kind, a value may answer as text, as it does in
// a CSV's: a date must then read as a date (never `46027`), a number as its
// digits. What isn't right is named, so "refused", "said", and "silently
// wrong" are told apart: only the last fails a way.

import { cellsOf, type Expected } from '../data/xlsx-expected.ts';

/** A cell a reader answered, spelled as `xlsx-expected.ts` spells one. */
export type Cell = string;

export interface Verdict {
  right: number;
  /** Each kind of difference: how many cells, and the first few. */
  differs: Record<string, { count: number; first: string[] }>;
}

const kindOf = (cell: Cell) => (cell === '' ? '' : cell[0]!);
const valueOf = (cell: Cell) => cell.slice(2);
/** What a value of any kind reads as once its column is text. */
const asText = (cell: Cell): string[] => {
  const value = valueOf(cell);
  if (kindOf(cell) === 's') return [value, value.replace(/ 00:00:00$/, '')];
  if (kindOf(cell) === 'b') return [value, value.toUpperCase()];
  if (kindOf(cell) === 'n') return [value, String(Number(value))];
  if (kindOf(cell) === 'd') return [value, `${value} 00:00:00`];
  return [value];
};

const name = (x: number, y: number) => `${String.fromCharCode(65 + x)}${y + 1}`;

/** `answer`, whose first line is the sheet's row `from` (0 the first), held
 *  to `expected`. `header` is the row that holds the column names, whose
 *  cells read as text; null where the data has none. */
export function judge(expected: Expected, answer: Cell[][], from: number, header: number | null): Verdict {
  const cells = cellsOf(expected);
  const verdict: Verdict = { right: 0, differs: {} };
  const differs = (what: string, where: string) => {
    const seen = (verdict.differs[what] ??= { count: 0, first: [] });
    seen.count += 1;
    if (seen.first.length < 3) seen.first.push(where);
  };
  const width = Math.max(...cells.map((row) => row.length), ...answer.map((row) => row.length));
  const height = Math.max(cells.length, from + answer.length);
  // The kinds each column holds under the header: more than one, and it may answer as text.
  const mixed = Array.from({ length: width }, (_, x) => {
    const kinds = new Set(cells.slice(header === null ? 0 : header + 1).map((row) => kindOf(row[x] ?? '')));
    kinds.delete('');
    return kinds.size > 1;
  });
  for (let y = from; y < height; y++) {
    const row = answer[y - from];
    if (!row) {
      if (cells[y]?.some((cell) => cell !== '')) differs('row missing', `row ${y + 1}`);
      continue;
    }
    for (let x = 0; x < width; x++) {
      const want = cells[y]?.[x] ?? '';
      const got = row[x];
      const where = `${name(x, y)} is ${want || 'empty'}, answered ${got === undefined ? 'nothing' : got || 'empty'}`;
      if (got === undefined) {
        if (want !== '') differs('column missing', where);
        continue;
      }
      if (y === header) {
        // A header's text is its value's text, however it is made unique.
        if (want === '' || got === want || asText(want).some((text) => valueOf(got) === text || valueOf(got).startsWith(`${text}_`))) verdict.right += 1;
        else differs('name', where);
        continue;
      }
      if (got === want) verdict.right += 1;
      else if (kindOf(want) === 'n' && kindOf(got) === 'n' && Number(valueOf(want)) === Number(valueOf(got))) verdict.right += 1;
      else if (kindOf(want) === 'z' && got === want) verdict.right += 1;
      else if (kindOf(want) === 'z') differs(kindOf(got) === 't' && valueOf(got) === valueOf(want) ? 'zeros shown' : 'zeros lost', where);
      else if (kindOf(want) === 'x') differs(got === '' ? 'no result, unsaid' : 'no result, wrong', where);
      else if (kindOf(want) === 'e') differs(got === '' ? 'error as empty' : kindOf(got) === 't' && valueOf(got) === valueOf(want) ? 'error as its text' : 'error, wrong', where);
      else if (want === 't:' && got === 'x') differs('empty text as no result', where);
      else if (want === 't:' && got === '') differs('empty text as empty', where);
      else if (mixed[x] && kindOf(got) === 't' && asText(want).includes(valueOf(got))) differs('as text, right', where);
      else if (mixed[x] && kindOf(want) === 'n' && kindOf(got) === 't' && Number(valueOf(want)) === Number(valueOf(got))) differs('as text, right', where);
      else if (kindOf(want) === 'n' && kindOf(got) === 't' && Number(valueOf(want)) === Number(valueOf(got))) differs('number as text', where);
      else if (got === '') differs('value as empty', where);
      else if (want === '') differs('empty as a value', where);
      else differs('WRONG', where);
    }
  }
  return verdict;
}

/** What a difference comes to: nothing lost, said by its own look, or silently wrong. */
export const HARMLESS = new Set(['zeros shown', 'as text, right', 'error as its text', 'empty text as empty']);

export function print(verdict: Verdict): string[] {
  const lines = Object.entries(verdict.differs).map(([what, { count, first }]) => `${HARMLESS.has(what) ? ' ' : '!'} ${what} ×${count}: ${first.join('; ')}`.replaceAll('\n', '⏎'));
  return [`${verdict.right} right${lines.length ? '' : ', nothing else'}`, ...lines];
}
