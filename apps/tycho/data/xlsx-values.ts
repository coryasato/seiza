// The values an `.xlsx`'s writing is tried on (`perf/xlsx-write.ts`), each
// as DuckDB's SQL and what its cell must say, by hand: every type Tycho
// shows, its ordinary value and its odd ones. A cell is spelled as
// `xlsx-expected.ts` spells one. Where a cell can't hold the value, `else`
// is what a file that keeps it whole would say (its text), and `why` what a
// cell can't do: a way that answers neither has changed the value.

export interface Value {
  sql: string;
  /** The cell that is the value, or null where no cell can be. */
  right: string | null;
  /** The value kept as text. */
  else?: string;
  why?: string;
}
const LONG = 'long number';
const DAY = 'no such day in a sheet';
/** The cell's number holds the microsecond; a program shows the millisecond at most. */
const FINE = 'finer than a millisecond';
/** Its text is DuckDB's own, as a CSV holds it. */
const NOT = 'not a number a sheet has';
export const VALUES: Value[] = [
  // Numbers.
  { sql: '1::TINYINT', right: 'n:1' },
  { sql: '-42::INTEGER', right: 'n:-42' },
  { sql: '123456789012345::BIGINT', right: 'n:123456789012345' },
  { sql: '9007199254740993::BIGINT', right: null, else: 't:9007199254740993', why: LONG },
  { sql: '4111111111111111::BIGINT', right: null, else: 't:4111111111111111', why: LONG },
  { sql: '18446744073709551615::UBIGINT', right: null, else: 't:18446744073709551615', why: LONG },
  { sql: '12345678901234567890::HUGEINT', right: null, else: 't:12345678901234567890', why: LONG },
  { sql: '100000000000000000000::HUGEINT', right: 'n:100000000000000000000' },
  { sql: "('1' || repeat('0', 400))::BIGNUM", right: null, else: `t:1${'0'.repeat(400)}`, why: 'past a double' },
  { sql: '1.10::DECIMAL(9,2)', right: 'n:1.1' },
  { sql: '1000000000000000.00::DECIMAL(20,2)', right: 'n:1000000000000000' },
  { sql: '-0.05::DECIMAL(2,2)', right: 'n:-0.05' },
  { sql: '1234567890123.45::DECIMAL(18,2)', right: 'n:1234567890123.45' },
  { sql: '1234567890.123456789::DECIMAL(19,9)', right: null, else: 't:1234567890.123456789', why: LONG },
  { sql: '0.8116034::FLOAT', right: 'n:0.8116034' },
  { sql: '0.1::DOUBLE + 0.2::DOUBLE', right: 'n:0.30000000000000004' },
  { sql: '1e300::DOUBLE', right: 'n:1e300' },
  { sql: '5e-324::DOUBLE', right: 'n:5e-324' },
  { sql: "'nan'::DOUBLE", right: null, else: 't:nan', why: NOT },
  { sql: "'inf'::DOUBLE", right: null, else: 't:inf', why: NOT },
  { sql: "'-inf'::FLOAT", right: null, else: 't:-inf', why: NOT },
  { sql: 'NULL::DOUBLE', right: '' },
  // Yes or no.
  { sql: 'true', right: 'b:true' },
  { sql: 'false', right: 'b:false' },
  { sql: 'NULL::BOOLEAN', right: '' },
  // Dates and times.
  { sql: "DATE '2026-01-05'", right: 'd:2026-01-05' },
  { sql: "DATE '1900-03-01'", right: 'd:1900-03-01' },
  { sql: "DATE '1900-02-28'", right: 'd:1900-02-28', else: 't:1900-02-28', why: DAY },
  { sql: "DATE '1899-12-31'", right: null, else: 't:1899-12-31', why: DAY },
  { sql: "DATE '1776-07-04'", right: null, else: 't:1776-07-04', why: DAY },
  { sql: "DATE '9999-12-31'", right: 'd:9999-12-31' },
  { sql: "TIMESTAMP '9999-12-31 23:59:59.999999'", right: null, else: 't:9999-12-31 23:59:59.999999', why: 'its number rounds to the next day' },
  { sql: "DATE '10000-01-01'", right: null, else: 't:10000-01-01', why: DAY },
  { sql: "'infinity'::DATE", right: null, else: 't:infinity', why: DAY },
  { sql: "TIMESTAMP '2026-01-05 13:46:00'", right: 's:2026-01-05 13:46:00' },
  { sql: "TIMESTAMP '2026-01-05 08:30:00.123'", right: 's:2026-01-05 08:30:00.123000' },
  { sql: "TIMESTAMP '2026-01-05 08:30:00.123456'", right: 's:2026-01-05 08:30:00.123456', else: 't:2026-01-05 08:30:00.123456', why: FINE },
  { sql: "TIMESTAMP '2026-01-05 23:59:59.999999'", right: 's:2026-01-05 23:59:59.999999', else: 't:2026-01-05 23:59:59.999999', why: FINE },
  { sql: "'2026-01-05 08:30:00.5'::TIMESTAMP_MS", right: 's:2026-01-05 08:30:00.500000' },
  { sql: "'2026-01-05 08:30:00.123456789'::TIMESTAMP_NS", right: null, else: 't:2026-01-05 08:30:00.123456789', why: FINE },
  { sql: "TIMESTAMP '0044-03-15 (BC) 10:00:00'", right: null, else: 't:0044-03-15 (BC) 10:00:00', why: DAY },
  { sql: "TIMESTAMPTZ '2026-01-05 08:30:00+02'", right: 's:2026-01-05 06:30:00', else: 't:2026-01-05 06:30:00+00', why: 'the zone is gone: UTC' },
  { sql: "TIME '08:30:00'", right: 'h:08:30:00' },
  { sql: "TIME '24:00:00'", right: null, else: 't:24:00:00', why: 'a sheet shows it as midnight' },
  { sql: "TIME '08:30:00.123456'", right: 'h:08:30:00.123456', else: 't:08:30:00.123456', why: FINE },
  { sql: 'NULL::TIMESTAMP', right: '' },
  // Text.
  { sql: "'plain'", right: 't:plain' },
  { sql: 'NULL::VARCHAR', right: '' },
  { sql: "''", right: 't:', else: '', why: 'an empty text beside NULL' },
  { sql: "'=1+1'", right: 't:=1+1' },
  { sql: "'007'", right: 't:007' },
  { sql: "'2026-01-05'", right: 't:2026-01-05' },
  { sql: "'TRUE'", right: 't:TRUE' },
  { sql: "'  two spaces  '", right: 't:  two spaces  ' },
  { sql: String.raw`'<a href="x">''q''</a> & co'`, right: `t:<a href="x">'q'</a> & co` },
  { sql: "'one' || chr(10) || 'two'", right: 't:one\ntwo' },
  { sql: "'one' || chr(13) || chr(10) || 'two'", right: 't:one\r\ntwo' },
  { sql: "'bell' || chr(7) || 'esc' || chr(27)", right: 't:bell\u0007esc\u001b' },
  { sql: String.raw`'a_x000D_b'`, right: 't:a_x000D_b' },
  { sql: String.raw`'_x0041_x0042_'`, right: 't:_x0041_x0042_' },
  { sql: "'東京 👍🏽'", right: 't:東京 👍🏽' },
  { sql: "repeat('x', 32767)", right: `t:${'x'.repeat(32767)}` },
  { sql: "repeat('x', 32768)", right: null, else: `t:${'x'.repeat(32768)}`, why: 'past a cell’s 32,767 characters' },
  { sql: "repeat('👍', 20000)", right: null, else: `t:${'👍'.repeat(20000)}`, why: 'past it in UTF-16 units, two to an emoji' },
  // The rest, as their text.
  { sql: "'6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11'::UUID", right: 't:6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11' },
  { sql: String.raw`'\xAA\x00Az'::BLOB`, right: String.raw`t:\xAA\x00Az` },
  { sql: 'INTERVAL 3 DAY', right: 't:3 days' },
  { sql: "'a, b'::ENUM('a, b', 'c')", right: 't:a, b' },
  { sql: "['x', NULL, 'y']", right: 't:[x, NULL, y]' },
  { sql: "{'a': 1, 'b': [1.5, 2]}", right: "t:{'a': 1, 'b': [1.5, 2.0]}" },
  { sql: "[TIMESTAMP '2026-01-05 08:30:00']", right: "t:['2026-01-05 08:30:00']" },
  { sql: '[1.10]::DECIMAL(9,2)[]', right: 't:[1.10]' },
  { sql: `'{"a": 1.10}'::JSON`, right: 't:{"a": 1.10}' },
];
