// The two ways a view's rows are written as an `.xlsx`, as SQL, shared by
// their trials (`xlsx-write.ts`, `xlsx-full.ts`): DuckDB's extension, as it
// comes and at its best, and the CSV its rows leave DuckDB as for the Rust
// writer (`xlsx-rust/src/writer.rs`), with each column's kind.

export type Column = [name: string, type: string];
const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`;
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;

/** A column's kind, by `writer.rs`' letters: a whole type's name, since a list of dates is text. */
export const kindOf = (type: string): string =>
  /^(U?(TINY|SMALL|BIG|HUGE)INT|U?INTEGER|DECIMAL\(\d+,\d+\)|BIGNUM)$/.test(type) ? 'n' : /^(FLOAT|DOUBLE)$/.test(type) ? 'f' : type === 'BOOLEAN' ? 'b' : type === 'DATE' ? 'd' : /^TIMESTAMP(_S|_MS|_NS| WITH TIME ZONE)?$/.test(type) ? 's' : type === 'TIME' ? 'h' : 't';
export const kinds = (columns: Column[]) => columns.map(([, type]) => kindOf(type)).join('');

/** The rows as the Rust writer takes them; `limit` a sheet's, past its header. */
export const csvSql = (rows: string, columns: Column[], to: string, limit = 1_048_575) =>
  `COPY (SELECT ${columns.map(([name]) => `${quoted(name)}::VARCHAR AS ${quoted(name)}`).join(', ')} FROM ${rows} LIMIT ${limit}) TO ${literal(to)} (FORMAT csv, HEADER false, FORCE_QUOTE *, USE_TMP_FILE false)`;

export const extensionSql = (rows: string, to: string, select = '*', limit = 1_048_575) => `COPY (SELECT ${select} FROM ${rows} LIMIT ${limit}) TO ${literal(to)} (FORMAT xlsx, HEADER true, USE_TMP_FILE false)`;
/** Whether some value of a column has no cell of its kind, asked before the
 *  write: the extension writes a column as one type, so one such value makes
 *  the whole column text. Null where the type always fits, or never does. */
export function misfit(name: string, type: string): string | null {
  const column = quoted(name);
  const kind = kindOf(type);
  // A whole number too large for a double has few digits and many zeros.
  if (kind === 'n') return `(${column} IS NOT NULL AND TRY_CAST(${column} AS DOUBLE) IS NULL) OR length(rtrim(ltrim(replace(${/^DECIMAL/.test(type) ? `rtrim(${column}::VARCHAR, '0')` : `${column}::VARCHAR`}, '.', ''), '-0'), '0')) > 15`;
  if (kind === 'f') return `NOT isfinite(${column})`;
  if (kind === 'd' || kind === 's') return `NOT (${column}::TIMESTAMP >= '1900-03-01' AND ${column}::TIMESTAMP < '9999-12-31 23:59:59.9999')`; // past it, a double rounds to the next day
  if (kind === 'h') return `${column} >= TIME '24:00:00'`;
  return null;
}
/** A text as a sheet's XML must hold it, which the extension leaves to the
 *  asker: a control character as `_xHHHH_`, the same text typed told from
 *  one, and no more than a cell takes. */
const controls = [...Array(32).keys()].filter((at) => at !== 9 && at !== 10);
/** Cut to what a cell takes, which is counted in UTF-16 units, two to an
 *  emoji; a text with any may lose a few characters more than it must. */
const short = (text: string) => `left(${text}, 32767 - length(regexp_replace(left(${text}, 32767), '[^\\x{10000}-\\x{10FFFF}]', '', 'g')))`;
const escaped = (text: string) =>
  controls.reduce((sql, at) => `replace(${sql}, chr(${at}), '_x${at.toString(16).toUpperCase().padStart(4, '0')}_')`, `regexp_replace(${short(text)}, '_(x[0-9A-Fa-f]{4})', '_x005F_\\1', 'g')`);
/** The select list at its best: a column with a misfit as text, and the rest
 *  as they are but for a float, whose digits a double's cast would change. */
export const bestSelect = (columns: Column[], misfits: boolean[]) =>
  columns.map(([name, type], at) => (misfits[at] || kindOf(type) === 't' ? `${escaped(`${quoted(name)}::VARCHAR`)} AS ${quoted(name)}` : type === 'FLOAT' ? `${quoted(name)}::VARCHAR::DOUBLE AS ${quoted(name)}` : kindOf(type) === 's' ? `${quoted(name)}::TIMESTAMP AS ${quoted(name)}` : quoted(name))).join(', ');
