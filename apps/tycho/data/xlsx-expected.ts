// What each workbook in `fixtures-src/xlsx/` holds, cell by cell, written by
// hand from what each case is (`xlsx_files.ts`) and what Excel's format says
// a cell means, never from a reader's answer. Right is the value the cell
// stores, with the kind its format gives it (the owner's line, 2026-12-30:
// `docs/research/tycho-excel.md` at the repo root).
//
// A cell is its kind and its value:
//   n:1.5            a number               t:abc        text
//   d:2026-01-05     a date                 s:2026-01-05 13:46:00   a date-time
//   h:08:30:00       a time                 l:30:30:00   a length of time
//   b:true           yes or no              e:#N/A       an error
//   z:00501          a number (501) that its format shows with its zeros
//   x                a formula with no saved result
//   (empty)          no cell, or one with nothing in it

export interface Expected {
  /** The sheets in the workbook's order, `(hidden)` and `(very hidden)` said. */
  sheets: string[];
  /** The sheet read, the first by default. */
  sheet?: string;
  /** Its cells from A1, a line a row, cells apart by ` | `. */
  cells: string[];
  /** What a reader is told of the sheet past its cells, or must refuse. */
  also?: string;
}

const TYPES = [
  't:id | t:customer | t:zip_text | t:zip_number | t:ordered | t:shipped | t:opens | t:discount | t:price | t:paid | t:total',
  'n:1 | t:Ada Finch | t:00501 | z:00501 | d:2026-01-05 | s:2026-01-05 13:46:00 | h:08:30:00 | n:0.25 | n:1200 | b:true | n:900',
  'n:2 | t:Bo Marsh | t:02134 | z:02134 | d:2026-02-28 | s:2026-03-01 00:00:00 | h:12:00:00 | n:0.1 | n:19.99 | b:false | n:17.991',
  'n:3 | t:Cy Vale | t:90210 | z:90210 | d:2023-12-31 | s:2023-12-31 23:59:59 | h:23:59:59 | n:0 | n:5 | b:true | n:5',
];

/** Row `y` of a sheet, from 1, where every row follows one rule. */
const rows = (header: string, count: number, row: (y: number) => string) => [header, ...Array.from({ length: count }, (_, at) => row(at + 2))];
/** 2025-12-09 is day 46000; `days` after it. Written out as a calendar, not as a serial number read. */
const after = (days: number) => new Date(Date.UTC(2025, 11, 9 + days)).toISOString().slice(0, 10);

export const EXPECTED: Record<string, Expected> = {
  'types.xlsx': { sheets: ['Orders'], cells: TYPES },
  'macro.xlsm': { sheets: ['Orders'], cells: TYPES },
  'prefixed.xlsx': { sheets: ['Orders'], cells: TYPES },
  'sheets.xlsx': { sheets: ['Summary', "Q1 & Q2's", '売上', 'Lookup (hidden)', 'Config (very hidden)', 'Notes'], sheet: "Q1 & Q2's", cells: ['t:what', 't:two quarters'] },
  'title.xlsx': {
    sheets: ['Sheet1'],
    cells: ['t:Regional sales report |  | ', 't:Generated | d:2026-12-01 | ', ' |  | ', 't:region | t:account | t:amount', 't:North | t:Ada Finch | n:120.5', 't:South | t:Bo Marsh | n:80', 't:West | t:Cy Vale | n:42.25', 't:Total |  | n:242.75'],
  },
  'blank-row.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:name', 'n:1 | t:one', 'n:2 | t:two', ' | ', 'n:3 | t:three', ' | ', ' | ', 'n:4 | t:four', ' | ', 'n:5 | t:five'] },
  'blank-column.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:name |  | t:amount', 'n:1 | t:one |  | n:10', 'n:2 | t:two |  | n:20'] },
  'offset.xlsx': { sheets: ['Sheet1'], cells: [' |  |  | ', ' |  |  | ', ' |  |  | ', ' |  | t:id | t:name', ' |  | n:1 | t:one', ' |  | n:2 | t:two'] },
  'mixed.xlsx': {
    sheets: ['Sheet1'],
    cells: rows('t:amount | t:due | t:note | t:seen', 2000, (y) =>
      [
        y === 1501 ? 't:n/a' : `n:${y / 4}`,
        y === 1502 ? 't:TBD' : `d:${after(y % 300)}`,
        y === 1503 ? 'd:2026-01-05' : y === 1504 ? 'n:12.5' : `t:note ${y}`,
        // A date's format and a date-time's in one column: each its own kind.
        y % 2 ? 's:2026-01-05 12:00:00' : 'd:2026-01-05',
      ].join(' | '),
    ),
  },
  'first-empty.xlsx': {
    sheets: ['Sheet1'],
    cells: rows('t:id | t:number | t:date | t:text | t:flag', 60, (y) => (y < 42 ? `n:${y} |  |  |  | ` : `n:${y} | n:${y * 1.5} | d:${after(y)} | t:late ${y} | b:${y % 2 === 0}`)),
  },
  'turns.xlsx': {
    sheets: ['Sheet1'],
    cells: rows('t:id | t:whole | t:decimal | t:day | t:seen | t:clock | t:worked | t:paid | t:number_late | t:text_late | ', 160, (y) =>
      [
        `n:${y}`,
        y === 150 ? 't:n/a' : y === 20 ? 'e:#N/A' : `n:${y * 100}`,
        y === 150 ? 't:n/a' : `n:${y / 4}`,
        y === 151 ? 't:TBD' : y === 10 ? 'e:#REF!' : `d:${after(y)}`,
        y === 152 ? 't:soon' : y % 2 ? 's:2026-01-05 12:00:00' : y % 4 ? 'd:2026-01-05' : 's:2026-01-05 00:00:00',
        y === 153 ? 't:noon' : 'h:08:30:00',
        y === 154 ? 't:all week' : 'l:30:30:00',
        y === 155 ? 't:maybe' : `b:${y % 2 === 0}`,
        y === 30 ? 'e:#VALUE!' : y < 120 ? '' : `n:${y + 0.5}`,
        y === 40 ? 'e:#NUM!' : y < 130 ? '' : `t:late ${y}`,
        y === 141 ? 'n:7' : '',
      ].join(' | '),
    ),
  },
  'dates.xlsx': {
    sheets: ['Sheet1'],
    cells: [
      't:case | t:value',
      't:day 1 | d:1900-01-01',
      't:day 59 | d:1900-02-28',
      // Excel shows 2/29/1900, a day no calendar has: any answer but a real date said as such is a guess.
      't:day 60, which never was | d:1900-02-29',
      't:day 61 | d:1900-03-01',
      't:the last day | d:9999-12-31',
      't:a month format | d:2026-01-05',
      't:a long format | d:2026-01-05',
      't:to the millisecond | s:2026-01-05 13:46:00.001',
      't:30 and a half hours | l:30:30:00',
      't:a time | h:08:30:00',
      't:midnight as a time | h:00:00:00',
      // Excel shows ####: the stored number is all there is.
      't:before the first day | n:-1',
      't:past the last day | n:2958466',
      't:a red number | n:46027',
      't:a number of days | n:30',
      't:a plain number | n:46027',
      't:a social security number | z:012-34-5678',
    ],
  },
  'formats.xlsx': { sheets: ['Sheet1'], cells: ['t:francs | t:dollars | t:day | t:slash | t:worked', 'n:120.5 | n:99 | d:2026-01-05 | d:2026-01-05 | n:7.5', 'n:80 | n:-12.25 | d:2026-02-28 | d:2026-02-28 | n:8'] },
  'dates-1904.xlsx': { sheets: ['Sheet1'], cells: ['t:date | t:datetime | t:time', 'd:2026-01-05 | s:2026-01-05 13:46:00 | h:12:00:00', 'd:1904-01-01 | s:1904-01-02 00:00:00 | h:06:00:00'] },
  'formulas.xlsx': {
    sheets: ['Sheet1'],
    cells: ['t:case | t:value', 't:number | n:2', 't:text | t:ab', 't:yes or no | b:true', 't:error | e:#DIV/0!', 't:date | d:2026-01-05', 't:empty text | t:', 't:shared, first | n:8', 't:shared, second | n:9'],
  },
  'no-result.xlsx': { sheets: ['Sheet1'], cells: ['t:a | t:b | t:sum | t:zero | t:some', 'n:2 | n:20 | x | n:0 | n:3', 'n:3 | n:30 | x | n:0 | n:4', 'n:4 | n:40 | x | n:0 | x', 'n:5 | n:50 | x | n:0 | n:6', 'n:6 | n:60 | x | n:0 | n:7'] },
  'errors.xlsx': { sheets: ['Sheet1'], cells: ['t:errors | t:amount', 'e:#N/A | n:10', 'e:#DIV/0! | e:#N/A', 'e:#VALUE! | ', 'e:#REF! | n:40', 'e:#NAME? | n:50', 'e:#NUM! | n:60', 'e:#NULL! | n:70', 't:#N/A | n:80'] },
  'hidden.xlsx': { sheets: ['Sheet1'], cells: ['t:region | t:cost | t:amount', 't:North | n:1 | n:10', 't:South | n:2 | n:20', 't:North | n:3 | n:30', 't:South | n:4 | n:40'], also: 'rows 3 and 5 hidden by a filter, column B hidden' },
  'merged.xlsx': { sheets: ['Sheet1'], cells: ['t:region | t:sales | ', ' | t:units | t:amount', 't:North | n:1 | n:10', ' | n:2 | n:20', ' | n:3 | n:30', 't:South | n:4 | n:40'], also: 'B1:C1, A1:A2, and A3:A5 merged' },
  'digits.xlsx': {
    sheets: ['Sheet1'],
    cells: [
      't:case | t:value',
      // A cell's number is a 64-bit double: the file's 20 digits are that double's, and Excel shows 15 of them.
      't:20 digits, a number | n:12345678901234567000',
      't:20 digits, text | t:12345678901234567890',
      't:2^53 | n:9007199254740992',
      't:2^53 + 1 | n:9007199254740992',
      't:0.1 + 0.2 | n:0.30000000000000004',
      't:tiny | n:0.0000001',
      't:huge | n:1.7976931348623157e308',
      't:17 digits | n:0.12345678901234568',
      't:past 32 bits | n:4294967297',
    ],
  },
  'strings.xlsx': {
    sheets: ['Sheet1'],
    cells: [
      't:case | t:value',
      't:spaces kept | t:  two spaces  ',
      't:line break | t:one\ntwo',
      't:escaped | t:a\rb',
      't:an escape escaped | t:_x000D_',
      't:two runs | t:bold and plain',
      't:a reading | t:東京',
      't:emoji | t:ok 👍🏽',
      't:empty text | t:',
      't:the word NULL | t:NULL',
      't:the word TRUE | t:TRUE',
      't:the word NA | t:N/A',
      't:starts with = | t:=1+1',
      't:a date as text | t:2026-01-05',
      't:a number as text | t:007',
      `t:marks | t:<a href="x">'q'</a> & co`,
      't:inline | t:typed in place',
    ],
  },
  'headers.xlsx': { sheets: ['Sheet1'], cells: ['t:name | t:name | t:Name |  | n:2025 | n:2026 | d:2026-01-05', 't:a | t:b | t:c | t:d | n:1 | n:2 | n:3', 't:e | t:f | t:g | t:h | n:4 | n:5 | n:6'] },
  'no-header.xlsx': { sheets: ['Sheet1'], cells: ['n:1 | t:one | n:10', 'n:2 | t:two | n:20', 'n:3 | t:three | n:30'] },
  'text-only.xlsx': { sheets: ['Sheet1'], cells: ['t:city | t:country', 't:Oslo | t:Norway', 't:Lima | t:Peru'] },
  'chart-sheet.xlsx': { sheets: ['Chart (a chart)', 'Data'], sheet: 'Data', cells: ['t:id | t:name', 'n:1 | t:one'] },
  'ghost-rows.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:when', 'n:1 | d:2026-01-05', 'n:2 | d:2026-01-06', 'n:3 | d:2026-01-07'], also: '496 more rows of styled cells with nothing in them' },
  'wrong-dimension.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:name', 'n:1 | t:one', 'n:2 | t:two'] },
  'ragged.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:name |  | ', 'n:1 | t:one |  | ', 'n:2 | t:two | t:extra | n:9', 'n:3 | t:three |  | '] },
  'bare.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:name', 'n:1 | t:one', 'n:2 | t:two'] },
  'strict.xlsx': { sheets: ['Sheet1'], cells: ['t:id | t:when', 'n:1 | d:2026-01-05', 'n:2 | s:2026-01-05 13:46:00'] },
  'locked.xlsx': { sheets: [], cells: [], also: 'refused, as one with a password' },
  'old.xls': { sheets: ['Orders'], cells: TYPES, also: 'a form DuckDB does not claim to read' },
  'cut-short.xlsx': { sheets: [], cells: [], also: 'refused, as damaged' },
  'not-a-workbook.xlsx': { sheets: [], cells: [], also: 'refused, as no workbook' },
  'a-csv.xlsx': { sheets: [], cells: [], also: 'refused, as no workbook' },
};

// The same workbooks as real programs saved them: the same cells.
for (const program of ['libreoffice', 'numbers', 'google']) {
  for (const name of ['types', 'mixed', 'formulas']) EXPECTED[`saved-${name}-${program}.xlsx`] = EXPECTED[`${name}.xlsx`]!;
}

// Numbers saves a formula that fails with no result at all (`<f>1/0</f>` and
// no value, read in the file's XML): the error isn't in the file to be read.
EXPECTED['saved-formulas-numbers.xlsx'] = { ...EXPECTED['formulas.xlsx']!, cells: EXPECTED['formulas.xlsx']!.cells.map((line) => line.replace('e:#DIV/0!', 'x')) };

// What each workbook's opening says that isn't as the workbook shows it, a
// line each as the log draws it (`crate/src/xlsx.rs`, `Reading::said`),
// written by hand from what each case is: a workbook not listed says nothing.
const ZEROS = ['zip_number is text: its numbers are shown with zeros in front (00501).'];
const MIXED = ['amount is text: 1 of its 2,000 cells isn\'t a number ("n/a", cell A1501).', 'due is text: 1 of its 2,000 cells isn\'t a date ("TBD", cell B1502).'];
const SAID: Record<string, string[]> = {
  'types.xlsx': ZEROS,
  'macro.xlsm': ZEROS,
  'prefixed.xlsx': ZEROS,
  'mixed.xlsx': MIXED,
  'title.xlsx': ['Columns are named from the sheet\'s row 4. 2 rows above it aren\'t shown, the first "Regional sales report".'],
  'blank-row.xlsx': ['4 blank rows are left out.'],
  // One column of every kind is text for all of them; the digits shown with zeros are said.
  'dates.xlsx': ['value is text: its numbers are shown with zeros in front (012-34-5678).'],
  'digits.xlsx': ['value is text: 1 of its 9 cells isn\'t a number ("12345678901234567890", cell B3).'],
  // In its first column, of text, an error is its text.
  'errors.xlsx': ['amount: 1 cell holds an error (#N/A), read as empty.'],
  'hidden.xlsx': ['2 rows hidden in the workbook are shown.', 'cost is hidden in the workbook, and shown.'],
  // The header's rule takes the upper of its two rows (the note, "The header row"), so the lower is a row of text over two columns of numbers.
  'merged.xlsx': ['region has 1 merged block: only its first cell holds its value.', 'sales is text: 1 of its 5 cells isn\'t a number ("units", cell B2).', 'column2 is text: 1 of its 5 cells isn\'t a number ("amount", cell C2).'],
  'no-header.xlsx': ['No row names the columns, so every row is shown as data, its columns column0 on.'],
  'no-result.xlsx': ['sum is empty: its 5 formulas were saved with no result. Open the workbook in a spreadsheet app, save it, then drop it here again.', 'some: 1 formula was saved with no result, read as empty.'],
  // An error before the stray is text in a column of text, and counted as none; `text_late` is text; `number_late` holds numbers.
  'turns.xlsx': [
    'whole is text: 1 of its 159 cells isn\'t a number ("n/a", cell B150).',
    'decimal is text: 1 of its 160 cells isn\'t a number ("n/a", cell C150).',
    'day is text: 1 of its 159 cells isn\'t a date ("TBD", cell D151).',
    'seen is text: 1 of its 160 cells isn\'t a date ("soon", cell E152).',
    'clock is text: 1 of its 160 cells isn\'t a time ("noon", cell F153).',
    'worked is text: 1 of its 160 cells isn\'t a length of time ("all week", cell G154).',
    'paid is text: 1 of its 160 cells isn\'t true or false ("maybe", cell H155).',
    'number_late: 1 cell holds an error (#VALUE!), read as empty.',
  ],
  // Numbers saves `1/0` with no result at all; its empty text is a text's, as the others'.
  'saved-formulas-numbers.xlsx': ['value: 1 formula was saved with no result, read as empty.'],
};
for (const program of ['libreoffice', 'numbers', 'google']) {
  SAID[`saved-types-${program}.xlsx`] = ZEROS;
  SAID[`saved-mixed-${program}.xlsx`] = MIXED;
}
/** What the workbook `name`'s opening says, a line each. */
export const saidOf = (name: string): string[] => SAID[name] ?? [];

/** The sheet's row (0 the first) that holds each case's column names; null where the data has none. */
const HEADER: Record<string, number | null> = { 'title.xlsx': 3, 'offset.xlsx': 3, 'merged.xlsx': 1, 'no-header.xlsx': null };
export const headerOf = (name: string): number | null => (name in HEADER ? HEADER[name]! : 0);

/** One case's cells as an array, each line cut at ` | `. */
export const cellsOf = ({ cells }: Expected): string[][] => cells.map((line) => line.split(' | ').map((cell) => (cell === ' ' ? '' : cell)));
