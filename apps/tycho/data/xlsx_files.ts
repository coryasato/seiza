// The workbooks an `.xlsx`'s reading is tried on, into
// `data/fixtures-src/xlsx/` (committed: small, made-up data, one case a
// file). Written here as XML in a zip, never through a spreadsheet library,
// so a case is exactly what this file says: which cell has a style, which
// formula has no saved result, which row isn't there. **What each cell must
// read as is written by hand** in `xlsx-expected.ts`, never from here.
//
// Not written here, and kept as they are: `locked.xlsx` (encrypted, its
// salt random) and the files real programs saved (`saved-*`), each with its
// line in `KEPT` below.
//
// Usage: node apps/tycho/data/xlsx_files.ts   (writes MANIFEST.json's entries too)

import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { crc32, deflateRawSync } from 'node:zlib';

const OUT = join(import.meta.dirname, 'fixtures-src/xlsx');
const MANIFEST = join(import.meta.dirname, 'MANIFEST.json');

// ───────────────────────── a zip ─────────────────────────

/** `files` as a zip, deflated, every date 1980-01-01, so a rerun writes the same bytes. */
export function zip(files: [string, string | Uint8Array][]): Buffer {
  const parts: Buffer[] = [];
  const central: Buffer[] = [];
  let at = 0;
  for (const [name, content] of files) {
    const raw = Buffer.from(content);
    const data = deflateRawSync(raw, { level: 9 });
    const path = Buffer.from(name);
    const fields = Buffer.alloc(26);
    fields.writeUInt16LE(20, 0);
    fields.writeUInt16LE(0x0800, 2); // UTF-8 names
    fields.writeUInt16LE(8, 4);
    fields.writeUInt16LE(0x21, 8);
    fields.writeUInt32LE(crc32(raw), 10);
    fields.writeUInt32LE(data.length, 14);
    fields.writeUInt32LE(raw.length, 18);
    fields.writeUInt16LE(path.length, 22);
    const local = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), fields, path, data]);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(at, 10);
    central.push(Buffer.concat([Buffer.from('PK\x01\x02\x14\x00', 'latin1'), fields, rest, path]));
    parts.push(local);
    at += local.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(files.length, 4);
  end.writeUInt16LE(files.length, 6);
  end.writeUInt32LE(directory.length, 8);
  end.writeUInt32LE(at, 12);
  return Buffer.concat([...parts, directory, Buffer.from('PK\x05\x06', 'latin1'), end]);
}

// ───────────────────────── cells ─────────────────────────

/** The styles every workbook here carries, by the name a cell gives. */
const FORMATS: [string, number, string?][] = [
  ['general', 0],
  ['date', 14],
  ['datetime', 22],
  ['time', 21],
  ['zeros', 164, '00000'],
  ['percent', 10],
  ['currency', 165, '"$"#,##0.00'],
  ['iso', 166, 'yyyy\\-mm\\-dd'],
  ['hours', 46],
  ['text', 49],
  ['two', 2],
  // Letters a date's format has, in a number's: a color, and quoted words.
  ['red', 167, '[Red]0.00;[Red]\\-0.00'],
  ['days', 168, '0" days"'],
  ['ssn', 169, '000\\-00\\-0000'],
  ['long', 170, '[$-409]mmmm\\ d\\,\\ yyyy;@'],
  ['stamp', 171, 'yyyy\\-mm\\-dd\\ hh:mm:ss.000'],
  ['month', 17],
  // Formats Excel's own menus write: Swiss francs, an accountant's dollars, a day and a month, hours worked.
  ['francs', 172, '[$CHF] #,##0.00'],
  ['accounts', 173, '_("$"* #,##0.00_);_("$"* \\(#,##0.00\\);_("$"* "-"??_);_(@_)'],
  ['day', 174, '[$-409]d\\-mmm;@'],
  ['slash', 175, 'm/d;@'],
  ['worked', 176, '0.0" hrs"'],
];
type Style = (typeof FORMATS)[number][0];
const styleIndex = (name: Style) => FORMATS.findIndex(([known]) => known === name);

const xml = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const space = (text: string) => (/^\s|\s$|\n/.test(text) ? ' xml:space="preserve"' : '');

/** A cell: its attributes past `r` and `s`, and what is inside it. */
interface Cell {
  type?: string;
  style?: Style;
  inside: string;
  /** A shared string's own XML, given its index when the sheet is written. */
  shared?: string;
}
export const num = (value: number | string, style?: Style): Cell => ({ style, inside: `<v>${value}</v>` });
const text = (value: string, style?: Style): Cell => ({ type: 's', style, inside: '', shared: `<t${space(value)}>${xml(value)}</t>` });
const shared = (inside: string): Cell => ({ type: 's', inside: '', shared: inside });
const inline = (value: string): Cell => ({ type: 'inlineStr', inside: `<is><t${space(value)}>${xml(value)}</t></is>` });
const bool = (value: boolean): Cell => ({ type: 'b', inside: `<v>${value ? 1 : 0}</v>` });
export const error = (code: string): Cell => ({ type: 'e', inside: `<v>${code}</v>` });
/** A formula and its saved result, of `type`; none saved without `value`. */
const formula = (source: string, value?: number | string, type?: 'str' | 'b' | 'e', style?: Style): Cell => ({ type, style, inside: `<f>${xml(source)}</f>${value === undefined ? '' : `<v>${xml(String(value))}</v>`}` });
/** A cell with a style and nothing in it. */
const styled = (style: Style): Cell => ({ style, inside: '' });
type Given = Cell | string | number | null;
const asCell = (given: Given): Cell | null => (given === null ? null : typeof given === 'string' ? text(given) : typeof given === 'number' ? num(given) : given);

const letters = (column: number): string => (column < 26 ? '' : letters(Math.floor(column / 26) - 1)) + String.fromCharCode(65 + (column % 26));

interface Sheet {
  name: string;
  /** Each row's cells from column A; null is a row that isn't in the file. */
  rows?: (Given[] | null)[];
  state?: 'hidden' | 'veryHidden';
  /** Rows hidden, from 1. */
  hiddenRows?: number[];
  /** XML before and after the cells (`cols`, `autoFilter`, `mergeCells`). */
  before?: string;
  after?: string;
  /** The dimension said, right or wrong; none by default. */
  dimension?: string;
  /** Cells and rows with no `r`. */
  noRefs?: boolean;
  /** Its file's number in `xl/worksheets/`, its place by default. */
  file?: number;
  /** A chart sheet: no cells. */
  chart?: boolean;
}

const MAIN = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE = 'http://schemas.openxmlformats.org/package/2006';
const HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';

interface Options {
  date1904?: boolean;
  macro?: boolean;
  /** No styles and no shared strings: every text inline. */
  bare?: boolean;
  /** Every element of the sheets, the workbook, and the strings under `x:`. */
  prefixed?: boolean;
  /** The ISO "Strict" namespaces. */
  strict?: boolean;
  /** The relationships' targets from the zip's root (`/xl/…`). */
  absolute?: boolean;
}

export function workbook(sheets: Sheet[], options: Options = {}): Buffer {
  const strings: string[] = [];
  const known = new Map<string, number>();
  const main = options.strict ? 'http://purl.oclc.org/ooxml/spreadsheetml/main' : MAIN;
  const office = options.strict ? 'http://purl.oclc.org/ooxml/officeDocument/relationships' : OFFICE;
  const prefix = (body: string) => (options.prefixed ? body.replaceAll(/<(\/?)([A-Za-z])/g, '<$1x:$2').replaceAll('xmlns=', 'xmlns:x=') : body);
  const cellXml = (cell: Cell, ref: string): string => {
    let { inside } = cell;
    if (cell.shared !== undefined) {
      let index = known.get(cell.shared);
      if (index === undefined) {
        index = strings.push(cell.shared) - 1;
        known.set(cell.shared, index);
      }
      inside = `<v>${index}</v>`;
    }
    const style = cell.style ? ` s="${styleIndex(cell.style)}"` : '';
    return `<c${ref ? ` r="${ref}"` : ''}${style}${cell.type ? ` t="${cell.type}"` : ''}${inside ? `>${inside}</c>` : '/>'}`;
  };
  const files: [string, string][] = [];
  const types: string[] = [];
  const relations: string[] = [];
  const entries: string[] = [];
  sheets.forEach((sheet, at) => {
    const number = sheet.file ?? at + 1;
    const folder = sheet.chart ? 'chartsheets' : 'worksheets';
    const path = `${folder}/sheet${number}.xml`;
    const rows = (sheet.rows ?? []).map((row, y) => {
      if (row === null) return '';
      const cells = row.map((given, x) => {
        const cell = asCell(given);
        return cell ? cellXml(cell, sheet.noRefs ? '' : `${letters(x)}${y + 1}`) : '';
      });
      return `<row${sheet.noRefs ? '' : ` r="${y + 1}"`}${sheet.hiddenRows?.includes(y + 1) ? ' hidden="1"' : ''}>${cells.join('')}</row>`;
    });
    const body = sheet.chart
      ? `<chartsheet xmlns="${main}"><sheetViews><sheetView workbookViewId="0"/></sheetViews></chartsheet>`
      : `<worksheet xmlns="${main}">${sheet.dimension ? `<dimension ref="${sheet.dimension}"/>` : ''}${sheet.before ?? ''}<sheetData>${rows.join('')}</sheetData>${sheet.after ?? ''}</worksheet>`;
    files.push([`xl/${path}`, HEAD + prefix(body)]);
    types.push(`<Override PartName="/xl/${path}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.${sheet.chart ? 'chartsheet' : 'worksheet'}+xml"/>`);
    relations.push(`<Relationship Id="rId${at + 1}" Type="${office}/${sheet.chart ? 'chartsheet' : 'worksheet'}" Target="${options.absolute ? '/xl/' : ''}${path}"/>`);
    entries.push(`<sheet name="${xml(sheet.name)}" sheetId="${number}"${sheet.state ? ` state="${sheet.state}"` : ''} r:id="rId${at + 1}"/>`);
  });
  const book = `<workbook xmlns="${main}" xmlns:r="${office}"><workbookPr${options.date1904 ? ' date1904="1"' : ''}/><sheets>${entries.join('')}</sheets></workbook>`;
  const kind = options.macro ? 'application/vnd.ms-excel.sheet.macroEnabled.main+xml' : 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml';
  types.unshift(`<Override PartName="/xl/workbook.xml" ContentType="${kind}"/>`);
  if (!options.bare) {
    const custom = FORMATS.filter(([, , code]) => code !== undefined);
    const styles =
      `<styleSheet xmlns="${main}"><numFmts count="${custom.length}">${custom.map(([, id, code]) => `<numFmt numFmtId="${id}" formatCode="${xml(code!)}"/>`).join('')}</numFmts>` +
      '<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders>' +
      '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>' +
      `<cellXfs count="${FORMATS.length}">${FORMATS.map(([, id]) => `<xf numFmtId="${id}" fontId="0" fillId="0" borderId="0" xfId="0"${id ? ' applyNumberFormat="1"' : ''}/>`).join('')}</cellXfs></styleSheet>`;
    files.push(['xl/styles.xml', HEAD + styles]);
    files.push(['xl/sharedStrings.xml', HEAD + prefix(`<sst xmlns="${main}" uniqueCount="${strings.length}">${strings.map((inside) => `<si>${inside}</si>`).join('')}</sst>`)]);
    types.push('<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>');
    types.push('<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>');
    relations.push(`<Relationship Id="rId90" Type="${office}/styles" Target="styles.xml"/>`);
    relations.push(`<Relationship Id="rId91" Type="${office}/sharedStrings" Target="sharedStrings.xml"/>`);
  } else if (strings.length) throw new Error('a bare workbook has a shared string');
  return zip([
    ['[Content_Types].xml', `${HEAD}<Types xmlns="${PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${types.join('')}</Types>`],
    ['_rels/.rels', `${HEAD}<Relationships xmlns="${PACKAGE}/relationships"><Relationship Id="rId1" Type="${office}/officeDocument" Target="xl/workbook.xml"/></Relationships>`],
    ['xl/workbook.xml', HEAD + prefix(book)],
    ['xl/_rels/workbook.xml.rels', `${HEAD}<Relationships xmlns="${PACKAGE}/relationships">${relations.join('')}</Relationships>`],
    ...files,
  ]);
}

// ───────────────────────── the cases ─────────────────────────

/** Rows of a long column: its value at each row of the sheet, from row 2. */
const long = (header: string[], rows: number, row: (y: number) => Given[]): Given[][] => [header, ...Array.from({ length: rows }, (_, at) => row(at + 2))];
const one = (rows: (Given[] | null)[], more: Partial<Sheet> = {}): Sheet[] => [{ name: 'Sheet1', rows, ...more }];
const typesRows = (): Given[][] => [
  ['id', 'customer', 'zip_text', 'zip_number', 'ordered', 'shipped', 'opens', 'discount', 'price', 'paid', 'total'],
  [1, 'Ada Finch', '00501', num(501, 'zeros'), num(46027, 'date'), num(46027.573611111111, 'datetime'), num(0.35416666666666669, 'time'), num(0.25, 'percent'), num(1200, 'currency'), bool(true), formula('I2*(1-H2)', 900)],
  [2, 'Bo Marsh', '02134', num(2134, 'zeros'), num(46081, 'date'), num(46082, 'datetime'), num(0.5, 'time'), num(0.1, 'percent'), num(19.99, 'currency'), bool(false), formula('I3*(1-H3)', 17.991)],
  [3, 'Cy Vale', '90210', num(90210, 'zeros'), num(45291, 'iso'), num(45291.999988425923, 'datetime'), num(0.99998842592592596, 'time'), num(0, 'percent'), num(5, 'currency'), bool(true), formula('I4*(1-H4)', 5)],
];

const CASES: Record<string, [string, () => Buffer]> = {
  'types.xlsx': ['each kind of cell: whole numbers, text, a zip code as text and as a number shown 00000, a date, a date-time, a time, a percent, a currency, a yes or no, a formula with its result', () => workbook([{ name: 'Orders', rows: typesRows(), dimension: 'A1:K4' }])],
  'sheets.xlsx': [
    'six sheets: their files in another order than their names, one hidden, one very hidden, one empty, a name with & and an apostrophe, a name in Japanese',
    () =>
      workbook([
        { name: 'Summary', rows: [['what'], ['the summary']], file: 4 },
        { name: "Q1 & Q2's", rows: [['what'], ['two quarters']], file: 1 },
        { name: '売上', rows: [['what'], ['sales']], file: 6 },
        { name: 'Lookup', rows: [['what'], ['hidden']], state: 'hidden', file: 2 },
        { name: 'Config', rows: [['what'], ['very hidden']], state: 'veryHidden', file: 3 },
        { name: 'Notes', rows: [], file: 5 },
      ]),
  ],
  'title.xlsx': [
    'two title lines and an empty one above the header, and a total under the data',
    () => workbook(one([['Regional sales report'], ['Generated', num(46357, 'date')], null, ['region', 'account', 'amount'], ['North', 'Ada Finch', 120.5], ['South', 'Bo Marsh', 80], ['West', 'Cy Vale', 42.25], ['Total', null, formula('SUM(C5:C7)', 242.75)]])),
  ],
  'blank-row.xlsx': [
    'an empty row in the data that is in the file, two that are not, and a row whose cells have a style alone',
    () => workbook(one([['id', 'name'], [1, 'one'], [2, 'two'], [], [3, 'three'], null, null, [4, 'four'], [styled('date'), styled('text')], [5, 'five']])),
  ],
  'blank-column.xlsx': ['a column with no header and no cells in the middle', () => workbook(one([['id', 'name', null, 'amount'], [1, 'one', null, 10], [2, 'two', null, 20]]))],
  'offset.xlsx': ['a table that starts at C4, nothing above it or to its left', () => workbook(one([null, null, null, [null, null, 'id', 'name'], [null, null, 1, 'one'], [null, null, 2, 'two']]))],
  'mixed.xlsx': [
    '2,000 rows: a column of numbers with text at row 1,501, a column of dates with text at row 1,502, a column of text with a date and a number in it, a column of dates and date-times',
    () =>
      workbook(
        one(
          long(['amount', 'due', 'note', 'seen'], 2000, (y) => [
            y === 1501 ? 'n/a' : y / 4,
            y === 1502 ? 'TBD' : num(46000 + (y % 300), 'date'),
            y === 1503 ? num(46027, 'date') : y === 1504 ? 12.5 : `note ${y}`,
            y % 2 ? num(46027.5, 'datetime') : num(46027, 'date'),
          ]),
        ),
      ),
  ],
  'first-empty.xlsx': [
    '60 rows whose first 40 cells are empty in four columns: then numbers, dates, text, and yes or no',
    () => workbook(one(long(['id', 'number', 'date', 'text', 'flag'], 60, (y) => (y < 42 ? [y] : [y, y * 1.5, num(46000 + y, 'date'), `late ${y}`, bool(y % 2 === 0)])))),
  ],
  'turns.xlsx': [
    '160 rows whose columns turn to text long after the first rows, one of each kind, errors early in some; two columns with no value until late, an error in each before; and a column with no name whose one value is in row 141',
    () =>
      workbook(
        one(
          long(['id', 'whole', 'decimal', 'day', 'seen', 'clock', 'worked', 'paid', 'number_late', 'text_late'], 160, (y) => [
            y,
            y === 150 ? 'n/a' : y === 20 ? error('#N/A') : y * 100,
            y === 150 ? 'n/a' : y / 4,
            y === 151 ? 'TBD' : y === 10 ? error('#REF!') : num(46000 + y, 'date'),
            y === 152 ? 'soon' : num(y % 2 ? 46027.5 : 46027, y % 4 ? (y % 2 ? 'datetime' : 'date') : 'datetime'),
            y === 153 ? 'noon' : num(0.35416666666666669, 'time'),
            y === 154 ? 'all week' : num(1.2708333333333333, 'hours'),
            y === 155 ? 'maybe' : bool(y % 2 === 0),
            y === 30 ? error('#VALUE!') : y < 120 ? null : y + 0.5,
            y === 40 ? error('#NUM!') : y < 130 ? null : `late ${y}`,
            y === 141 ? 7 : null,
          ]),
        ),
      ),
  ],
  'dates.xlsx': [
    'dates at the edges of the 1900 system, times, a length over 24 hours, formats with letters a date has that are not dates, a number that could be a date and is not',
    () =>
      workbook(
        one([
          ['case', 'value'],
          ['day 1', num(1, 'date')],
          ['day 59', num(59, 'date')],
          ['day 60, which never was', num(60, 'date')],
          ['day 61', num(61, 'date')],
          ['the last day', num(2958465, 'date')],
          ['a month format', num(46027, 'month')],
          ['a long format', num(46027, 'long')],
          ['to the millisecond', num(46027.573611122688, 'stamp')],
          ['30 and a half hours', num(1.2708333333333333, 'hours')],
          ['a time', num(0.35416666666666669, 'time')],
          ['midnight as a time', num(0, 'time')],
          ['before the first day', num(-1, 'date')],
          ['past the last day', num(2958466, 'date')],
          ['a red number', num(46027, 'red')],
          ['a number of days', num(30, 'days')],
          ['a plain number', num(46027)],
          ['a social security number', num(12345678, 'ssn')],
        ]),
      ),
  ],
  'formats.xlsx': [
    "formats Excel's own menus write, a column each: Swiss francs, an accountant's dollars, a day and month, month/day, hours worked",
    () => workbook(one([['francs', 'dollars', 'day', 'slash', 'worked'], [num(120.5, 'francs'), num(99, 'accounts'), num(46027, 'day'), num(46027, 'slash'), num(7.5, 'worked')], [num(80, 'francs'), num(-12.25, 'accounts'), num(46081, 'day'), num(46081, 'slash'), num(8, 'worked')]])),
  ],
  'dates-1904.xlsx': ['the 1904 date system: a date, a date-time, a time', () => workbook(one([['date', 'datetime', 'time'], [num(44565, 'date'), num(44565.573611111111, 'datetime'), num(0.5, 'time')], [num(0, 'date'), num(1, 'datetime'), num(0.25, 'time')]]), { date1904: true })],
  'formulas.xlsx': [
    'formulas with their saved results: a number, text, yes, an error, a date, an empty text, a shared formula',
    () =>
      workbook(
        one([
          ['case', 'value'],
          ['number', formula('1+1', 2)],
          ['text', formula('"a"&"b"', 'ab', 'str')],
          ['yes or no', formula('1=1', 1, 'b')],
          ['error', formula('1/0', '#DIV/0!', 'e')],
          ['date', formula('DATE(2026,1,5)', 46027, undefined, 'date')],
          ['empty text', { type: 'str', inside: '<f>""</f><v></v>' }],
          ['shared, first', { inside: '<f t="shared" ref="B8:B9" si="0">ROW()</f><v>8</v>' }],
          ['shared, second', { inside: '<f t="shared" si="0"/><v>9</v>' }],
        ]),
      ),
  ],
  'no-result.xlsx': [
    'a whole column of formulas with no saved result, as a report script writes, beside one saved as 0 and one with one result missing',
    () => workbook(one([['a', 'b', 'sum', 'zero', 'some'], ...[2, 3, 4, 5, 6].map((y): Given[] => [y, y * 10, formula(`A${y}+B${y}`), formula(`A${y}*0`, 0), y === 4 ? formula(`A${y}+1`) : formula(`A${y}+1`, y + 1)])])),
  ],
  'errors.xlsx': [
    'every error, in a column of its own and in a column of numbers beside an empty cell',
    () =>
      workbook(
        one([
          ['errors', 'amount'],
          [error('#N/A'), 10],
          [error('#DIV/0!'), error('#N/A')],
          [error('#VALUE!'), null],
          [error('#REF!'), 40],
          [error('#NAME?'), 50],
          [error('#NUM!'), 60],
          [error('#NULL!'), 70],
          ['#N/A', 80],
        ]),
      ),
  ],
  'hidden.xlsx': [
    'rows hidden by a filter, a hidden column',
    () => workbook(one([['region', 'cost', 'amount'], ['North', 1, 10], ['South', 2, 20], ['North', 3, 30], ['South', 4, 40]], { hiddenRows: [3, 5], before: '<cols><col min="2" max="2" width="9" hidden="1" customWidth="1"/></cols>', after: '<autoFilter ref="A1:C5"><filterColumn colId="0"><filters><filter val="North"/></filters></filterColumn></autoFilter>' })),
  ],
  'merged.xlsx': [
    'a merged header over two columns, a region merged down three rows',
    () =>
      workbook(
        one([['region', 'sales', null], [null, 'units', 'amount'], ['North', 1, 10], [null, 2, 20], [null, 3, 30], ['South', 4, 40]], {
          after: '<mergeCells count="3"><mergeCell ref="B1:C1"/><mergeCell ref="A1:A2"/><mergeCell ref="A3:A5"/></mergeCells>',
        }),
      ),
  ],
  'digits.xlsx': [
    'long numbers: 20 digits as a number and as text, 2^53 and the next, a sum that is not round, tiny, huge, a decimal of 17 digits, whole numbers past 32 bits',
    () => workbook(one([['case', 'value'], ['20 digits, a number', num('12345678901234567890')], ['20 digits, text', '12345678901234567890'], ['2^53', num('9007199254740992')], ['2^53 + 1', num('9007199254740993')], ['0.1 + 0.2', num('0.30000000000000004')], ['tiny', num('1E-7')], ['huge', num('1.7976931348623157E+308')], ['17 digits', num('0.12345678901234568')], ['past 32 bits', num('4294967297')]])),
  ],
  'strings.xlsx': [
    'text that needs care: spaces kept and not, a line break, an escaped carriage return, two runs, a reading over Japanese, an emoji, an empty text, words that look like values, inline text',
    () =>
      workbook(
        one([
          ['case', 'value'],
          ['spaces kept', '  two spaces  '],
          ['line break', 'one\ntwo'],
          ['escaped', shared('<t>a_x000D_b</t>')],
          ['an escape escaped', shared('<t>_x005F_x000D_</t>')],
          ['two runs', shared('<r><rPr><b/></rPr><t>bold</t></r><r><t xml:space="preserve"> and plain</t></r>')],
          ['a reading', shared('<t>東京</t><rPh sb="0" eb="2"><t>トウキョウ</t></rPh>')],
          ['emoji', 'ok 👍🏽'],
          ['empty text', shared('<t></t>')],
          ['the word NULL', 'NULL'],
          ['the word TRUE', 'TRUE'],
          ['the word NA', 'N/A'],
          ['starts with =', '=1+1'],
          ['a date as text', '2026-01-05'],
          ['a number as text', '007'],
          ['marks', `<a href="x">'q'</a> & co`],
          ['inline', inline('typed in place')],
        ]),
      ),
  ],
  'headers.xlsx': ['headers that repeat, differ by case, are empty, are numbers, are a date', () => workbook(one([['name', 'name', 'Name', null, 2025, 2026, num(46027, 'date')], ['a', 'b', 'c', 'd', 1, 2, 3], ['e', 'f', 'g', 'h', 4, 5, 6]]))],
  'no-header.xlsx': ['data with no header', () => workbook(one([[1, 'one', 10], [2, 'two', 20], [3, 'three', 30]]))],
  'text-only.xlsx': ['a header and data that are all text', () => workbook(one([['city', 'country'], ['Oslo', 'Norway'], ['Lima', 'Peru']]))],
  'chart-sheet.xlsx': ['a chart sheet first, then the data', () => workbook([{ name: 'Chart', chart: true }, { name: 'Data', rows: [['id', 'name'], [1, 'one']] }])],
  'ghost-rows.xlsx': [
    'three rows of data, then styled cells with nothing in them to row 500, and a dimension that says the whole sheet',
    () => workbook(one([['id', 'when'], [1, num(46027, 'date')], [2, num(46028, 'date')], [3, num(46029, 'date')], ...Array.from({ length: 496 }, (): Given[] => [styled('general'), styled('date')])], { dimension: 'A1:XFD1048576' })),
  ],
  'wrong-dimension.xlsx': ['a dimension that says one cell over a sheet of three rows', () => workbook(one([['id', 'name'], [1, 'one'], [2, 'two']], { dimension: 'A1' }))],
  'ragged.xlsx': ['rows longer than the header', () => workbook(one([['id', 'name'], [1, 'one'], [2, 'two', 'extra', 9], [3, 'three']]))],
  'bare.xlsx': ['as small programs write: no styles, no shared strings, no cell addresses, its paths from the root of the zip', () => workbook(one([[inline('id'), inline('name')], [1, inline('one')], [2, inline('two')]], { noRefs: true }), { bare: true, absolute: true })],
  'prefixed.xlsx': ["every element under a prefix, as Microsoft's own library writes", () => workbook([{ name: 'Orders', rows: typesRows() }], { prefixed: true })],
  'strict.xlsx': ["the ISO's Strict form, its dates written as text", () => workbook(one([['id', 'when'], [1, { type: 'd', style: 'date', inside: '<v>2026-01-05</v>' }], [2, { type: 'd', style: 'datetime', inside: '<v>2026-01-05T13:46:00</v>' }]]), { strict: true })],
  'macro.xlsm': ['a workbook that may hold macros, by its content type', () => workbook([{ name: 'Orders', rows: typesRows() }], { macro: true })],
  'cut-short.xlsx': ['types.xlsx, its last third missing', () => { const whole = CASES['types.xlsx']![1](); return whole.subarray(0, Math.floor((whole.length * 2) / 3)); }],
  'not-a-workbook.xlsx': ['a zip that holds no workbook', () => zip([['word/document.xml', `${HEAD}<document/>`], ['readme.txt', 'not a workbook']])],
  'a-csv.xlsx': ["a CSV under a workbook's name", () => Buffer.from('id,name\n1,one\n2,two\n')],
};

/** Files kept as they were made, and what made them. */
const KEPT: Record<string, string> = {
  'locked.xlsx': 'types.xlsx encrypted by msoffcrypto-tool 6.1.2 (agile encryption); nothing here opens it, only its refusal is tried',
  'old.xls': 'types.xlsx saved as Excel 97-2003 by LibreOffice',
  'saved-types-libreoffice.xlsx': 'types.xlsx opened and saved by LibreOffice',
  'saved-mixed-libreoffice.xlsx': 'mixed.xlsx opened and saved by LibreOffice',
  'saved-formulas-libreoffice.xlsx': 'formulas.xlsx opened and saved by LibreOffice',
  'saved-types-numbers.xlsx': 'types.xlsx opened in Numbers and exported to Excel',
  'saved-mixed-numbers.xlsx': 'mixed.xlsx opened in Numbers and exported to Excel',
  'saved-formulas-numbers.xlsx': 'formulas.xlsx opened in Numbers and exported to Excel',
  'saved-types-google.xlsx': 'types.xlsx opened in Google Sheets and downloaded',
  'saved-mixed-google.xlsx': 'mixed.xlsx opened in Google Sheets and downloaded',
  'saved-formulas-google.xlsx': 'formulas.xlsx opened in Google Sheets and downloaded',
};

if (import.meta.main) {
  const manifest = JSON.parse(readFileSync(MANIFEST, 'utf8')) as Record<string, unknown>;
  const note = (name: string, source: string) => {
    const bytes = readFileSync(join(OUT, name));
    manifest[`fixtures-src/xlsx/${name}`] = { bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), source };
  };
  for (const [name, [what, build]] of Object.entries(CASES)) {
    writeFileSync(join(OUT, name), build());
    note(name, `written by xlsx_files.ts: ${what}`);
  }
  for (const [name, what] of Object.entries(KEPT)) if (existsSync(join(OUT, name))) note(name, `kept as made: ${what}`);
  for (const name of readdirSync(OUT)) if (!CASES[name] && !KEPT[name] && !/^(\.|~\$)/.test(name)) throw new Error(`fixtures-src/xlsx/${name} has no line here`);
  writeFileSync(MANIFEST, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`${Object.keys(CASES).length} workbooks written, ${Object.keys(KEPT).filter((name) => existsSync(join(OUT, name))).length} kept`);
}
