// What each column of the messy file (`messy_files.ts`) must show, by hand
// from the values that script writes, never from the page: its cells, its
// profile, its groups, its place in a sort, how many rows a filter keeps,
// and what a pivot puts in "Other". `messy-check.ts` holds this file to the
// two files on native DuckDB, so a slip of the arithmetic is caught there;
// a value the page shows otherwise is the page's.
//
// Row `i` (from 0) has the id `i + 1`; ids are what `cells`, `asc`, and
// `desc` name. In both files unless `only` says otherwise, and the CSV's
// values are the Parquet file's: what a CSV loses as it is read (an empty
// string, a whole number past 64 bits) is the reading's.
//
// The rules the values follow, where the right answer isn't plain:
// - **A sort puts NULLs last both ways, and ties in the file's order**
//   (`crate/src/view_rows.rs`). Text sorts by its bytes: capitals before
//   small letters, and a letter with its accent apart after one in one.
// - **NaN is last both ways, before the NULLs, and no comparison keeps it**
//   (`docs/DECISIONS.md`, "Scope", 2026-12-23): not DuckDB's order, where it
//   is over infinity.
// - **A value with a space at an end is told apart on screen** where values
//   are listed (the same day): `NY ` from `NY` in a group, a profile, and a
//   filter's checklist.
// - **A filter's `=` and a list tell case and spaces apart; `contains` and
//   `starts` ignore case; `!=` and `not in` keep the NULLs**
//   (`crate/src/filter.rs`, `Filter::sql`).
// - **An end written as a date alone takes in its whole day** in a column of
//   times (the same day): `between`'s second, `<=`'s, and `>`'s, which
//   starts after it.
// - **A group is one text:** `NY`, `ny`, and `NY ` are three. Groups come
//   most rows first, ties by value, NULL after its ties.
// - **A profile leaves NaN and the infinities out of its figures and counts
//   them** (`docs/DECISIONS.md`, "Scope", 2026-11-27). `repeated` is how many
//   values are in more than one row, NULL among them, for text and booleans.
// - **A pivot** (`README.md`, "Pivot limits"): at most 24 values are
//   columns, the most rows first and ties by value; the rest, and a value
//   Tycho can't compare exactly, are "Other"; NULL is a column of its own.
// - **A text value in a list** that is empty or has white space at an end is
//   drawn in quotes (`docs/DECISIONS.md`, "Scope", 2026-12-23): the value
//   itself is what is written here.

/** Longer than any cell or menu: 200 characters. */
export const LONG_NAME = 'a measurement whose name goes on '.repeat(6) + 'to';

type Text = string | null;
export interface Shown {
  /** Its header in the file. */
  name: string;
  /** Its name once read, where that differs. */
  readAs?: string;
  only?: 'csv' | 'parquet';
  /** Its type in the Parquet file, or what the CSV's text means. */
  type: string;
  /** Cells by id. A number's text is compared as the number. */
  cells: Record<number, Text>;
  nulls: number;
  /** Values, NULL, NaN, and the infinities not among them. */
  distinct: number;
  nonfinite?: number;
  repeated?: number;
  /** The least, greatest, middle, and mean of its finite values. */
  lo?: string;
  hi?: string;
  median?: string;
  mean?: string;
  /** Every value's sum, exact, where a summary would add them. */
  sum?: string;
  /** Its groups, or the first of them. */
  groups: [Text, number][];
  /** The first ids of a sort each way. */
  asc: number[];
  desc: number[];
  /** An operator, its value or values, and the rows it keeps. */
  filters: [string, string | string[] | null, number][];
  /** A pivot across it (by month where `month`): the values that are
   *  columns, NULL's rows, and "Other"'s. */
  pivot: { month?: true; columns: number; null: number; other: number };
}

export const EXPECTED: Shown[] = [
  {
    name: 'id', type: 'BIGINT', cells: { 1: '1', 2049: '2049', 6000: '6000' },
    nulls: 0, distinct: 6000, lo: '1', hi: '6000', median: '3000.5', mean: '3000.5', sum: '18003000',
    groups: [['1', 1], ['2', 1]], asc: [1, 2, 3], desc: [6000, 5999, 5998],
    filters: [['=', '4097', 1], ['>', '5990', 10]], pivot: { columns: 24, null: 0, other: 5976 },
  },
  {
    // Alike but for case: DuckDB reads the second as ID_1. The last ten rows
    // repeat the first ten's, so ten values are in twenty rows.
    name: 'ID', readAs: 'ID_1', type: 'VARCHAR', cells: { 1: 'K00000', 5990: 'K05989', 5991: 'K00000', 6000: 'K00009' },
    nulls: 0, distinct: 5990, repeated: 10,
    groups: [['K00000', 2], ['K00001', 2]], asc: [1, 5991, 2], desc: [5990, 5989, 5988],
    filters: [['=', 'K00003', 2], ['contains', 'k0000', 20]],
    // Ten of two rows, then fourteen of one.
    pivot: { columns: 24, null: 0, other: 5966 },
  },
  {
    // No name: DuckDB calls it by its place, from 0, in as many digits as
    // the count of columns has.
    name: '', readAs: 'column02', only: 'csv', type: 'VARCHAR', cells: { 1: 'a', 2: 'b' },
    nulls: 0, distinct: 2, repeated: 2, groups: [['a', 3000], ['b', 3000]], asc: [1, 3, 5], desc: [2, 4, 6],
    filters: [['=', 'a', 3000]], pivot: { columns: 2, null: 0, other: 0 },
  },
  {
    name: 'nothing', type: 'VARCHAR', cells: { 1: null, 6000: null },
    nulls: 6000, distinct: 0, repeated: 1, groups: [[null, 6000]], asc: [1, 2, 3], desc: [1, 2, 3],
    filters: [['is null', null, 6000], ['not null', null, 0]], pivot: { columns: 0, null: 6000, other: 0 },
  },
  {
    name: 'one value', type: 'VARCHAR', cells: { 1: 'same', 6000: 'same' },
    nulls: 0, distinct: 1, repeated: 1, groups: [['same', 6000]], asc: [1, 2, 3], desc: [1, 2, 3],
    filters: [['=', 'same', 6000], ['!=', 'same', 0]], pivot: { columns: 1, null: 0, other: 0 },
  },
  {
    // Ties: 2,000 rows a value, each in the file's order.
    name: 'select', type: 'INTEGER', cells: { 1: '0', 2: '1', 3: '2' },
    nulls: 0, distinct: 3, lo: '0', hi: '2', median: '1', mean: '1', sum: '6000',
    groups: [['0', 2000], ['1', 2000], ['2', 2000]], asc: [1, 4, 7], desc: [3, 6, 9],
    filters: [['>=', '1', 4000]], pivot: { columns: 3, null: 0, other: 0 },
  },
  {
    // NULL, an empty string, and a space are three.
    name: 'note', type: 'VARCHAR', cells: { 1: null, 2: '', 3: 'x', 4: 'x', 5: ' ' },
    nulls: 1200, distinct: 3, repeated: 4, groups: [['x', 2400], ['', 1200], [' ', 1200], [null, 1200]],
    asc: [2, 7, 12], desc: [3, 4, 8],
    filters: [['is null', null, 1200], ['=', '', 1200], ['=', ' ', 1200], ['!=', 'x', 3600]],
    pivot: { columns: 3, null: 1200, other: 0 },
  },
  {
    name: 'city', type: 'VARCHAR', cells: { 1: 'NY', 6: 'ny', 9: 'NY ', 11: 'New York', 12: null },
    nulls: 500, distinct: 4, repeated: 5,
    groups: [['NY', 2500], ['ny', 1500], ['NY ', 1000], ['New York', 500], [null, 500]],
    asc: [1, 2, 3], desc: [6, 7, 8],
    filters: [['=', 'NY', 2500], ['=', 'NY ', 1000], ['contains', 'ny', 5000], ['starts', 'new', 500], ['in', ['NY', 'ny'], 4000], ['!=', 'NY', 3500], ['not in', ['NY', 'NY '], 2500]],
    pivot: { columns: 4, null: 500, other: 0 },
  },
  {
    name: 'say "hi"', type: 'VARCHAR',
    cells: {
      1: 'plain', 2: 'line one\nline two', 3: 'tab\there', 4: '😀 family 👨‍👩‍👧', 5: 'caf\u00e9', 6: 'cafe\u0301', 7: 'שלום', 8: 'مرحبا 123',
      9: 'quote " and , comma', 10: '日本語', 11: 'a\r\nb', 12: "it's", 13: ' leading space', 14: '=1+1', 15: 'NULL', 16: 'NaN',
    },
    nulls: 0, distinct: 16, repeated: 16,
    groups: [
      [' leading space', 375], ['=1+1', 375], ['NULL', 375], ['NaN', 375], ['a\r\nb', 375], ['cafe\u0301', 375], ['caf\u00e9', 375], ["it's", 375],
      ['line one\nline two', 375], ['plain', 375], ['quote " and , comma', 375], ['tab\there', 375], ['שלום', 375], ['مرحبا 123', 375], ['日本語', 375], ['😀 family 👨‍👩‍👧', 375],
    ],
    asc: [13, 29, 45], desc: [4, 20, 36],
    // The text NULL is a value, and the two spellings of é are two.
    filters: [['=', 'NULL', 375], ['is null', null, 0], ['=', 'caf\u00e9', 375], ['=', 'cafe\u0301', 375], ['contains', 'CAF', 750], ['=', 'a\r\nb', 375], ['starts', '=', 375]],
    pivot: { columns: 16, null: 0, other: 0 },
  },
  {
    // One value of 30,000 characters, the rest under 800.
    name: 'story', type: 'VARCHAR',
    cells: {
      1: `Ticket 0:\n\n${'The customer wrote again about the same charge. '.repeat(12)}`,
      2: `Ticket 1: ${'The customer wrote again about the same charge. '.repeat(13)}`,
      100: null, 4322: 'long '.repeat(6000),
    },
    nulls: 60, distinct: 5940, repeated: 1, groups: [[null, 60]],
    // `1000:` before `1:`, and the one small letter last.
    asc: [1, 1001, 1002], desc: [4322],
    filters: [['contains', 'ticket 42:', 1], ['starts', 'long', 1], ['is null', null, 60]],
    pivot: { columns: 24, null: 60, other: 5916 },
  },
  {
    // Neighbors one apart past 2^53, which a double would merge.
    name: 'line\nbreak', type: 'BIGINT',
    cells: { 1: '9007199254740993', 2: '9007199254740994', 101: '9223372036854775807', 3001: '-9223372036854775808', 5001: null },
    nulls: 1, distinct: 5999, lo: '-9223372036854775808', hi: '9223372036854775807', median: '9007199254743992', sum: '54016173930699723920',
    groups: [['-9223372036854775808', 1], ['9007199254740993', 1]], asc: [3001, 1, 2], desc: [101, 6000, 5999],
    filters: [['=', '9007199254740994', 1], ['>', '9007199254746991', 2], ['between', ['9007199254740993', '9007199254741002'], 10]],
    // A whole number that fits 64 bits has a column, whatever its digits.
    pivot: { columns: 24, null: 1, other: 5975 },
  },
  {
    name: 'unsigned', type: 'UBIGINT', cells: { 1: '18446744073709551615', 2: '18446744073709551614', 10: '18446744073709551606' },
    nulls: 0, distinct: 10, lo: '18446744073709551606', hi: '18446744073709551615', sum: '110680464442257309663000',
    groups: [['18446744073709551606', 600], ['18446744073709551607', 600]], asc: [10, 20, 30], desc: [1, 11, 21],
    filters: [['=', '18446744073709551615', 600], ['<', '18446744073709551607', 600]], pivot: { columns: 10, null: 0, other: 0 },
  },
  {
    // 20 digits: a double would keep about 16 of them, so a CSV's column of
    // them is text, and so are its pivot's values.
    name: 'order_no', only: 'csv', type: 'HUGEINT', cells: { 1: '99999999999999990000', 2: '99999999999999990001', 6000: '99999999999999995999' },
    nulls: 0, distinct: 6000, lo: '99999999999999990000', hi: '99999999999999995999',
    groups: [['99999999999999990000', 1], ['99999999999999990001', 1]], asc: [1, 2, 3], desc: [6000, 5999, 5998],
    filters: [['=', '99999999999999990005', 1]], pivot: { columns: 24, null: 0, other: 5976 },
  },
  {
    // 0.00 to 9.99, six rows each.
    name: 'price', type: 'DECIMAL(12,2)', cells: { 1: '0.00', 151: '1.50', 1000: '9.99' },
    nulls: 0, distinct: 1000, lo: '0.00', hi: '9.99', median: '4.995', mean: '4.995', sum: '29970.00',
    groups: [['0.00', 6], ['0.01', 6]], asc: [1, 1001, 2001], desc: [1000, 2000, 3000],
    filters: [['>=', '9.5', 300], ['=', '1.1', 6]], pivot: { columns: 24, null: 0, other: 5856 },
  },
  {
    // Twentieths from 0.1 to 0.95, 300 rows each, 300 NaN, and 300 NULL.
    name: 'score', type: 'DOUBLE', cells: { 1: null, 2: 'NaN', 3: '0.1', 8: '0.35', 20: '0.95' },
    nulls: 300, distinct: 18, nonfinite: 300, lo: '0.1', hi: '0.95', median: '0.525', mean: '0.525',
    groups: [['0.1', 300], ['0.15', 300]], asc: [3, 23, 43], desc: [20, 40, 60],
    filters: [['is null', null, 300], ['<', '0.15', 300], ['>=', '0.9', 600]], pivot: { columns: 18, null: 300, other: 300 },
  },
  {
    // NaN, inf, -inf, -0.0, 0.0, 1e300, -1.5, and 0.1 + 0.2, in turn.
    name: 'last, first', type: 'DOUBLE', cells: { 1: 'NaN', 2: 'inf', 3: '-inf', 4: '-0.0', 5: '0.0', 6: '1e300', 7: '-1.5', 8: '0.30000000000000004' },
    nulls: 0, distinct: 4, nonfinite: 2250, lo: '-1.5', hi: '1e300', median: '0', mean: '2e299',
    // The two zeros are one value.
    groups: [['0', 1500], ['-inf', 750], ['-1.5', 750], ['0.30000000000000004', 750], ['1e300', 750], ['inf', 750], ['NaN', 750]],
    asc: [3, 11, 19], desc: [2, 10, 18],
    filters: [['=', '0', 1500], ['<', '0', 1500], ['>=', '1', 1500]],
    // NaN alone is named among what no literal can be written of.
    pivot: { columns: 6, null: 0, other: 750 },
  },
  {
    // 750 days from 2024-01-01, eight rows each: 25 months, the last of 19 days.
    name: 'day', type: 'DATE', cells: { 1: '2024-01-01', 2: '2024-01-08', 108: '2026-01-19' },
    nulls: 0, distinct: 750, lo: '2024-01-01', hi: '2026-01-19', median: '2025-01-09 12:00:00',
    groups: [['2024-01-01', 8], ['2024-01-02', 8]], asc: [1, 751, 1501], desc: [108, 858, 1608],
    filters: [['between', ['2025-03-01', '2025-03-31'], 248], ['=', '2024-02-29', 8], ['<', '2024-02-01', 248]],
    pivot: { month: true, columns: 24, null: 0, other: 152 },
  },
  {
    name: 'odd day', type: 'DATE', cells: { 1: '0044-03-15 (BC)', 2: '12026-01-01', 3: 'infinity', 4: '-infinity', 5: '2025-03-01', 6: null },
    nulls: 1000, distinct: 3, nonfinite: 2000, lo: '0044-03-15 (BC)', hi: '12026-01-01', median: '2025-03-01 00:00:00',
    groups: [['-infinity', 1000], ['0044-03-15 (BC)', 1000], ['2025-03-01', 1000], ['12026-01-01', 1000], ['infinity', 1000], [null, 1000]],
    asc: [4, 10, 16], desc: [3, 9, 15],
    filters: [['=', 'infinity', 1000], ['>', '2025-01-01', 3000], ['<', '2025-01-01', 2000], ['is null', null, 1000]],
    // The dates before year 1 and past 9999.
    pivot: { columns: 3, null: 1000, other: 2000 },
  },
  {
    // An hour a row, whatever offset the CSV writes it with; shown in UTC.
    name: 'at', type: 'TIMESTAMP WITH TIME ZONE', cells: { 1: '2025-01-01 00:30:00 UTC', 2: '2025-01-01 01:30:00 UTC', 6000: '2025-09-07 23:30:00 UTC' },
    nulls: 0, distinct: 6000, lo: '2025-01-01 00:30:00+00', hi: '2025-09-07 23:30:00+00', median: '2025-05-06 00:00:00+00',
    groups: [['2025-01-01 00:30:00 UTC', 1], ['2025-01-01 01:30:00 UTC', 1]], asc: [1, 2, 3], desc: [6000, 5999, 5998],
    // An end that is a date alone takes in its whole day; its midnight
    // written out doesn't.
    filters: [
      ['between', ['2025-03-01', '2025-03-31'], 744], ['between', ['2025-03-01', '2025-03-31T23:59'], 744], ['between', ['2025-03-01', '2025-03-31 00:00'], 720],
      ['<=', '2025-01-02', 48], ['<=', '2025-01-02 00:00', 24], ['>', '2025-09-06', 24], ['<', '2025-01-02', 24], ['>=', '2025-09-07', 24],
    ], pivot: { month: true, columns: 9, null: 0, other: 0 },
  },
  {
    // Seven, two, and one in ten blocks of 20 rows.
    name: 'label', type: 'VARCHAR', cells: { 1: 'good', 141: 'bad', 181: null },
    nulls: 600, distinct: 2, repeated: 3, groups: [['good', 4200], ['bad', 1200], [null, 600]], asc: [141, 142, 143], desc: [1, 2, 3],
    filters: [['=', 'bad', 1200], ['!=', 'good', 1800]], pivot: { columns: 2, null: 600, other: 0 },
  },
  {
    name: 'category', type: 'VARCHAR', cells: { 1: 'timeout', 11: 'refusal', 16: 'format', 19: null },
    nulls: 600, distinct: 3, repeated: 4, groups: [['timeout', 3000], ['refusal', 1500], ['format', 900], [null, 600]], asc: [16, 17, 18], desc: [1, 2, 3],
    filters: [['=', 'refusal', 1500], ['is null', null, 600]], pivot: { columns: 3, null: 600, other: 0 },
  },
  {
    name: LONG_NAME, type: 'INTEGER', cells: { 1: '0', 50: '49' },
    nulls: 0, distinct: 50, lo: '0', hi: '49', median: '24.5', mean: '24.5', sum: '147000',
    groups: [['0', 120], ['1', 120]], asc: [1, 51, 101], desc: [50, 100, 150], filters: [['=', '7', 120]], pivot: { columns: 24, null: 0, other: 3120 },
  },
  {
    // A nanosecond apart, and one alone. The middle row's value is the
    // median: DuckDB's own `median` works it out through a double and gives
    // one no row holds (.123456768).
    name: 'nanos', only: 'parquet', type: 'TIMESTAMP_NS',
    cells: { 1: '2025-03-01 08:30:00.123456789', 2: '2025-03-01 08:30:00.123456788', 3: '2025-03-01 08:30:00.000000001', 4: null },
    nulls: 1500, distinct: 3, lo: '2025-03-01 08:30:00.000000001', hi: '2025-03-01 08:30:00.123456789', median: '2025-03-01 08:30:00.123456788',
    groups: [['2025-03-01 08:30:00.000000001', 1500], ['2025-03-01 08:30:00.123456788', 1500], ['2025-03-01 08:30:00.123456789', 1500], [null, 1500]],
    asc: [3, 7, 11], desc: [1, 5, 9], filters: [['=', '2025-03-01 08:30:00.123456789', 1500]], pivot: { columns: 0, null: 1500, other: 4500 },
  },
  {
    // Half past each hour and half a second.
    name: 'clock', only: 'parquet', type: 'TIME', cells: { 1: '00:30:00.5', 9: '08:30:00.5', 24: '23:30:00.5' },
    nulls: 0, distinct: 24, repeated: 24, groups: [['00:30:00.5', 250], ['01:30:00.5', 250]], asc: [1, 25, 49], desc: [24, 48, 72],
    filters: [['=', '08:30:00.5', 250]], pivot: { columns: 24, null: 0, other: 0 },
  },
  {
    // Two texts DuckDB calls equal: a month is 30 days when it compares.
    name: 'span', only: 'parquet', type: 'INTERVAL', cells: { 1: '1 month', 2: '30 days', 3: '1 month 2 days 03:04:05', 4: null },
    nulls: 1500, distinct: 3, repeated: 4, groups: [['1 month', 1500], ['30 days', 1500], ['1 month 2 days 03:04:05', 1500], [null, 1500]],
    asc: [1, 2, 5], desc: [3, 7, 11], filters: [['=', '30 days', 1500], ['=', '1 month', 1500]], pivot: { columns: 3, null: 1500, other: 0 },
  },
  {
    name: 'uuid', only: 'parquet', type: 'UUID', cells: { 1: '00000000-0000-4000-8000-000000000000', 6000: '00000000-0000-4000-8000-00000000176f' },
    nulls: 0, distinct: 6000, repeated: 0, groups: [['00000000-0000-4000-8000-000000000000', 1]], asc: [1, 2, 3], desc: [6000, 5999, 5998],
    filters: [['=', '00000000-0000-4000-8000-00000000000a', 1]], pivot: { columns: 24, null: 0, other: 5976 },
  },
  {
    name: 'bytes', only: 'parquet', type: 'BLOB', cells: { 1: '\\x00\\xFF', 2: 'abc', 3: '', 4: null },
    nulls: 1500, distinct: 3, repeated: 4, groups: [['', 1500], ['\\x00\\xFF', 1500], ['abc', 1500], [null, 1500]], asc: [3, 7, 11], desc: [2, 6, 10],
    filters: [['=', 'abc', 1500], ['=', '\\x00\\xFF', 1500]], pivot: { columns: 3, null: 1500, other: 0 },
  },
  {
    name: 'flag', only: 'parquet', type: 'BOOLEAN', cells: { 1: 'true', 2: 'false', 3: null },
    nulls: 2000, distinct: 2, repeated: 3, groups: [['false', 2000], ['true', 2000], [null, 2000]], asc: [2, 5, 8], desc: [1, 4, 7],
    filters: [['=', 'true', 2000], ['!=', 'true', 4000]], pivot: { columns: 2, null: 2000, other: 0 },
  },
];

/** The ML engineer's jobs over several columns: the `bad` rows by category,
 *  and the first of them by score, lowest first (their 60 NaN and 60 NULLs
 *  last). */
export const FAILURES = {
  rows: 1200,
  byCategory: [['timeout', 600], ['refusal', 300], ['format', 180], [null, 120]] as [Text, number][],
  worst: [143, 163, 343],
};
