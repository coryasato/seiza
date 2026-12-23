// A JSONL file's lines read digit for digit, for the checks that hold an
// export to its view's rows (`export-check.ts`, `perf/export.ts`):
// `JSON.parse` alone makes `1.10` and `1.1` one number.

/** A number's own digits, as a line writes it. */
export class Digits {
  digits: string;
  constructor(digits: string) {
    this.digits = digits;
  }
}
const parseLine = JSON.parse as (text: string, reviver: (key: string, value: unknown, context: { source?: string }) => unknown) => unknown;
/** `text` parsed, each number kept as its digits. */
export const parsed = (text: string): unknown => parseLine(text, (_, value, context) => (typeof value === 'number' ? new Digits(context.source ?? '') : value));

/** DuckDB's text of the values JSON has no form for, as a line writes them. */
export const WORDS: Record<string, string> = { nan: 'NaN', '-nan': 'NaN', inf: 'Infinity', '-inf': '-Infinity' };
/** The types a line writes as a number. */
export const NUMBER = /^(U?(TINY|SMALL|BIG|HUGE)?INT(EGER)?|FLOAT|DOUBLE|DECIMAL\(.*\))$/;
/** DuckDB's text of a number in JSON's digits: `.10` has no zero there. */
export const zeroed = (text: string): string => text.replace(/^(-?)\./, '$10.');
/** DuckDB's text of a time in ISO 8601; one before our era as it is. */
export const iso = (text: string): string => (text.includes('(') ? text : text.replace(/^(\d+-\d\d-\d\d) (\d)/, '$1T$2').replace(/\+00$/, 'Z'));
