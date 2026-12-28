// What each JSON Lines test file in `fixtures-src/jsonl/` must read as,
// by hand from the files' own text: each case's rows, columns, types,
// cells as DuckDB's text, late and widened columns, or its refusal's
// words. One home for them: `jsonl-check.ts` holds the crate's reading to
// them on native DuckDB, and `perf/jsonl.ts` holds the page's cells to
// them. A case is named as the crate's `crate/src/jsonl/check.rs` names
// it, which says which files it reads (a `-later` file standing for a
// later chunk).

export interface Expected {
  /** The open refused: its words start with this and hold each of `says`. */
  refused?: string;
  says?: string[];
  rows?: number;
  /** Every column's name, in the table's order. */
  names?: string[];
  /** A column's type as the chunk tables hold it once the file is in. */
  types?: Record<string, string>;
  /** `row.column`: the cell as DuckDB's text, the page's. */
  cells?: Record<string, string | null>;
  /** A column that arrived late, and the row (from 0) it first appears in. */
  late?: [string, number][];
  /** A column widened, and the type it holds from then. */
  widened?: [string, string][];
  /** The columns of numbers the facts say had NaN or an infinity read from
   *  text, in the table's order. */
  words?: string[];
}

const SNIFF_NAMES = ['id', 'name', 'score', 'active', 'day', 'at', 'at_t', 'at_z', 'at_offset', 'clock', 'big', 'exp', 'ratio', 'zip', 'digits', 'none', 'uuid'];
const TYPE_CHANGES = { id: 'BIGINT', mixed: 'JSON', shape: 'JSON', scalar_then_object: 'JSON', int_then_float: 'DOUBLE' };
const WORDS = {
  loss: 'DOUBLE', peak: 'DOUBLE', only_nan: 'DOUBLE', whole: 'JSON', huge: 'JSON', lower: 'JSON', inf: 'JSON', other: 'JSON',
  until: 'DATE', until_upper: 'DATE', forever: 'DATE', day_inf: 'VARCHAR', at: 'TIMESTAMP', nested: 'JSON', plain: 'DOUBLE', count: 'BIGINT',
  day: 'DATE', gone: 'JSON', norm: 'DOUBLE', ids: 'DOUBLE', few: 'DOUBLE',
};
export const EXPECTED: Record<string, Expected> = {
  // Each value's own type. Text of a `T` form, with `Z`, or with an
  // offset is a time at UTC (+02:00's 08:30 is 06:30; -08:00's 17:05:09 is
  // the next day's 01:05:09). An integer past 64 bits is a decimal; a key
  // null in every line is `JSON`, empty, until a value comes.
  types: {
    rows: 3,
    names: SNIFF_NAMES,
    types: { id: 'BIGINT', name: 'VARCHAR', score: 'DOUBLE', active: 'BOOLEAN', day: 'DATE', at: 'TIMESTAMP', at_t: 'TIMESTAMP', at_z: 'TIMESTAMP', at_offset: 'TIMESTAMP', clock: 'TIME', big: 'DOUBLE', exp: 'DOUBLE', ratio: 'DOUBLE', zip: 'VARCHAR', digits: 'VARCHAR', none: 'JSON', uuid: 'UUID' },
    cells: {
      '0.id': '1', '2.name': 'Katherine', '1.score': '7.0', '2.score': '-0.25', '1.active': 'false', '0.day': '2026-01-05',
      '1.at': '2026-02-11 17:05:09', '0.at_t': '2026-01-05 08:30:00', '1.at_z': '2026-02-11 17:05:09',
      '0.at_offset': '2026-01-05 06:30:00', '1.at_offset': '2026-02-12 01:05:09', '2.at_offset': '2026-03-30 00:00:00',
      '0.clock': '08:30:00', '1.big': '2.0', '2.big': '-5.0', '0.exp': '1500.0', '1.exp': '0.02', '0.ratio': '1.0',
      '0.zip': '02134', '2.zip': '00501', '1.digits': '7', '0.none': null, '2.none': null, '0.uuid': '6f1c1f0e-2b7a-4a52-9d4e-0c3f5a1b2c3d',
    },
    late: [],
    widened: [],
  },
  // "next week" in at_t widens it to text: the rows before read as their
  // UTC text, never the file's `T`; the other two times stay times.
  'types, a time back to text': {
    rows: 4,
    names: SNIFF_NAMES,
    types: { at_t: 'VARCHAR', at_z: 'TIMESTAMP', at_offset: 'TIMESTAMP', id: 'BIGINT' },
    cells: { '0.at_t': '2026-01-05 08:30:00', '3.at_t': 'next week', '3.at_z': '2026-04-01 12:00:00', '3.at_offset': '2026-04-01 06:30:00', '3.name': null, '3.id': '4' },
    late: [],
    widened: [['at_t', 'VARCHAR']],
  },
  // A key missing from a line is NULL. `late` first appears in the later
  // chunk's second line (row 5), `second_late` in its third (row 6): last,
  // in that order, empty before.
  keys: {
    rows: 7,
    names: ['a', 'b', 'c', 'late', 'second_late'],
    types: { a: 'BIGINT', b: 'VARCHAR', c: 'BOOLEAN', late: 'VARCHAR', second_late: 'BIGINT' },
    cells: { '0.b': 'x', '1.b': null, '1.c': null, '2.c': 'false', '3.b': null, '3.a': '4', '4.b': 'y', '4.late': null, '0.late': null, '5.late': 'first seen here', '6.late': 'again', '6.second_late': '7', '5.second_late': null, '6.b': null },
    late: [['late', 5], ['second_late', 6]],
    widened: [],
  },
  // "five" among whole numbers: text from there, the numbers before as
  // their text. A key of mixed kinds, or of an object then a list then
  // text, stays JSON, each value as the file wrote it.
  'type changes, text': {
    rows: 6,
    types: { ...TYPE_CHANGES, n: 'VARCHAR' },
    cells: { '0.n': '1', '3.n': '4', '4.n': 'five', '5.n': '6', '0.mixed': '1', '1.mixed': '"two"', '2.mixed': 'true', '3.mixed': '4', '0.shape': '{"k":1}', '1.shape': '[1,2]', '2.shape': '"text"', '1.scalar_then_object': '{"k":6}', '4.scalar_then_object': '9', '1.int_then_float': '2.5', '0.int_then_float': '1.0' },
    late: [],
    widened: [['n', 'VARCHAR']],
  },
  // 7.5 among whole numbers: decimals from there, never rounded to 8.
  'type changes, a decimal': {
    rows: 4,
    types: { ...TYPE_CHANGES, n: 'DOUBLE' },
    cells: { '0.n': '1.0', '3.n': '7.5', '3.int_then_float': '7.0' },
    late: [],
    widened: [['n', 'DOUBLE']],
  },
  // An object among whole numbers: text, the object as its JSON.
  'type changes, an object': {
    rows: 4,
    types: { ...TYPE_CHANGES, n: 'VARCHAR' },
    cells: { '2.n': '3', '3.n': '{"value":8}' },
    late: [],
    widened: [['n', 'VARCHAR']],
  },
  // A nested value is its JSON. `region`, first inside meta in the later
  // chunk, is kept in meta's text: no column of its own.
  'nested deep, a key inside it later': {
    rows: 3,
    names: ['id', 'meta'],
    types: { id: 'BIGINT', meta: 'JSON' },
    cells: {
      '0.meta': '{"customer":{"plan":{"name":"pro","limits":{"seats":5,"regions":["us","eu"]}}},"lang":"en"}',
      '1.meta': '{"customer":{"plan":{"name":"free","limits":{"seats":1,"regions":[]}}},"lang":"de"}',
      '2.meta': '{"customer":{"plan":{"name":"team","limits":{"seats":9,"regions":["ap"]}}},"lang":"ja","region":"ap-1"}',
    },
    late: [],
    widened: [],
  },
  'nested lists': {
    rows: 3,
    types: { id: 'BIGINT', objects: 'JSON', mixed: 'JSON', numbers: 'JSON', strings: 'JSON', lists: 'JSON' },
    cells: {
      '0.objects': '[{"role":"user","content":"hi"},{"role":"assistant","content":"hello","tokens":2}]',
      '1.objects': '[]',
      '0.mixed': '[1,"a",true,null,{"k":1},[2]]',
      '0.numbers': '[1,2.5,3]',
      '2.numbers': '[4]',
      '0.strings': '["a","b"]',
      '0.lists': '[[1,2],[3]]',
      '2.lists': '[[]]',
    },
  },
  // Text that needs care stays the file's: its quotes escaped, its line
  // break and tab as their escapes. A null is NULL, an empty list `[]`.
  'nested text': {
    rows: 3,
    types: { id: 'BIGINT', tags: 'JSON', meta: 'JSON', pairs: 'JSON' },
    cells: {
      '0.tags': '["a b","c,d","e\'f","g\\"h",""]',
      '0.meta': '{"source":"support-queue","note":"it\'s \\"quoted\\", with a comma","n":null,"when":"2026-01-05","nested":{"k":[1,2]}}',
      '0.pairs': '[{"k":"x","v":1},{"k":"y","v":null}]',
      '1.tags': null,
      '1.meta': null,
      '2.tags': '[]',
      '2.meta': '{"source":"","note":"line\\nbreak and tab\\t","n":1.5,"when":null,"nested":{"k":[]}}',
    },
  },
  'nested empty': {
    rows: 2,
    types: { empty_list: 'JSON', empty_object: 'JSON', null_then_list: 'JSON', list_of_empty: 'JSON', object_of_empty: 'JSON' },
    cells: { '0.empty_list': '[]', '0.empty_object': '{}', '0.null_then_list': null, '1.null_then_list': '[1]', '0.list_of_empty': '[{}]', '1.object_of_empty': '{"l":[],"o":{}}' },
  },
  // `error` is null through the first chunk: a column from the start,
  // typed as text by the chunk where "timeout" comes, so it reads as text
  // and not as its JSON in quotes.
  'nulls, then text': {
    rows: 4,
    names: ['id', 'error'],
    types: { id: 'BIGINT', error: 'VARCHAR' },
    cells: { '0.error': null, '1.error': null, '2.error': 'timeout', '3.error': null },
    late: [],
  },
  // A blank line and a line of spaces are no rows.
  'blank lines': {
    rows: 3,
    names: ['a'],
    types: { a: 'BIGINT' },
    cells: { '0.a': '1', '1.a': '2', '2.a': '3' },
  },
  // The third line isn't JSON.
  'not JSON': {
    refused: "lines-not-json.jsonl isn't JSONL. Its line 3 isn't JSON.",
  },
  'not objects': {
    refused: "lines-not-objects.jsonl isn't JSONL. Some of its lines aren't objects.",
  },
  'one object, pretty': {
    refused: "one-object-pretty.json isn't JSONL. Its first line isn't one whole object.",
  },
  'keys by case': {
    refused: 'names-case.jsonl has keys that differ only by their case:',
    says: ['"Name"', '"name"', '"NAME"', "Tycho can't show them all"],
  },
  'an empty key': {
    refused: "names-empty.jsonl has a key that is empty. Tycho can't show it as a column.",
  },
  // "NaN", "Infinity", and "-Infinity", spelled so, are numbers beside
  // decimals and alone (`peak`, `only_nan`); beside whole numbers they leave
  // the column as JSON, every digit kept (`whole`, `huge`), as "nan", "inf",
  // or other text do. An infinite date is a date in any case ("inf" isn't
  // one), and alone its spelling decides: `forever`'s is a date's.
  words: {
    rows: 4,
    types: WORDS,
    cells: {
      '0.loss': '1.5', '1.loss': 'nan', '2.loss': 'inf', '3.loss': null,
      '0.peak': 'inf', '1.peak': '-inf', '2.peak': null, '0.only_nan': 'nan', '1.only_nan': null,
      '1.whole': '"NaN"', '2.whole': '9007199254740993', '0.huge': '123456789012345678901234567890', '1.huge': '"Infinity"',
      '1.lower': '"nan"', '1.inf': '"inf"', '1.other': '"NaN"', '2.other': '"n/a"',
      '0.until': '2026-01-05', '1.until': 'infinity', '2.until': '-infinity', '3.until': 'infinity',
      '0.until_upper': 'infinity', '1.until_upper': '2026-01-05', '2.until_upper': '-infinity', '0.forever': 'infinity',
      '0.day_inf': '2026-01-05', '1.day_inf': 'inf', '0.at': '2026-01-05 08:30:00', '1.at': 'infinity', '2.at': '2026-01-05 06:30:00', '3.at': '-infinity',
      '0.nested': '{"x":"NaN"}', '1.norm': '-inf', '2.norm': '1000.0',
    },
    late: [],
    widened: [],
    words: ['loss', 'peak', 'only_nan', 'norm', 'ids', 'few'],
  },
  // A later chunk: a word in decimals that had none (`plain`), first in a
  // key empty till then (`gone`) and in a late one; among whole numbers, text
  // as before (`count`). Other text widens numbers to text, the words before
  // it as the file wrote them (`only_nan`, `norm`), and "inf" a date's. So
  // does a whole number a double would round after the words alone (`ids`).
  'words, later': {
    rows: 6,
    types: { ...WORDS, only_nan: 'VARCHAR', norm: 'VARCHAR', until_upper: 'VARCHAR', count: 'VARCHAR', ids: 'VARCHAR', gone: 'DOUBLE', late_peak: 'DOUBLE' },
    cells: {
      '4.loss': '-inf', '5.loss': '7.0', '4.peak': '7.5', '5.peak': 'nan',
      '0.only_nan': 'NaN', '1.only_nan': null, '4.only_nan': 'n/a', '5.only_nan': '2.5',
      '0.ids': 'NaN', '1.ids': 'Infinity', '4.ids': '9007199254740993', '5.ids': '123456789012345678901234567890', '1.few': 'inf', '4.few': '5.0', '5.few': '9007199254740992.0',
      '0.norm': '2.25', '1.norm': '-Infinity', '2.norm': '1000.0', '4.norm': 'later', '5.norm': 'NaN',
      '4.until': '2026-01-06', '5.until': '-infinity', '0.until_upper': 'infinity', '1.until_upper': '2026-01-05', '4.until_upper': 'inf',
      '4.forever': '2026-02-01', '5.forever': '-infinity', '4.plain': '4.5', '5.plain': 'nan', '0.count': '1', '5.count': 'NaN',
      '4.day': 'infinity', '5.day': '2026-01-09', '0.gone': null, '5.gone': '-inf', '0.late_peak': null, '4.late_peak': 'inf', '5.late_peak': '2.5',
    },
    late: [['late_peak', 4]],
    words: ['loss', 'peak', 'plain', 'gone', 'few', 'late_peak'],
  },
};
