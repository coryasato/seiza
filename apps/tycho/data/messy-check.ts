// The messy file's values by hand (`messy-expected.ts`) held to the two
// files themselves on native DuckDB, with SQL written here: it checks the
// hand's arithmetic and the files, never the app, whose SQL it doesn't run.
// The CSV is read whole as text, an empty string kept apart from NULL, and
// cast to the type its text means, so nothing is lost to a sniffer's guess.
//
// Usage: node apps/tycho/data/messy-check.ts (run by `just tycho messy-files`)

import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';
import { EXPECTED, FAILURES, type Shown } from './messy-expected.ts';

const DROP = join(import.meta.dirname, 'drop');
const db = await (await DuckDBInstance.create(':memory:', { threads: '1' })).connect();
await db.run("SET TimeZone = 'UTC'");
const rows = async (sql: string) => (await db.runAndReadAll(sql)).getRowsJson() as unknown[][];
const lit = (text: string) => `'${text.replaceAll("'", "''")}'`;

let checked = 0;
let failed = 0;
const said = (value: unknown) => JSON.stringify(value)?.slice(0, 300);
function check(name: string, got: unknown, want: unknown): void {
  checked++;
  if (JSON.stringify(got) === JSON.stringify(want)) return;
  failed++;
  console.log(`FAIL  ${name}: the file gives ${said(got)}, by hand ${said(want)}`);
}

const FLOAT = /^DOUBLE$/;
/** A value's text in one spelling, by its column's type; `-0.0` a value of
 *  its own where `apart`, a cell's, and zero in a group. */
function plain(text: unknown, type: string, apart = false): string | null {
  if (text === null || text === undefined) return null;
  const value = String(text);
  if (FLOAT.test(type)) {
    const number = Number(value.replace(/^(-?)inf$/, '$1Infinity'));
    return Object.is(number, -0) && apart ? '-0' : String(number);
  }
  if (type.startsWith('TIMESTAMP WITH')) return value.replace(/(\+00| UTC)$/, ' UTC');
  return value;
}
/** Two figures, a number's within a double's last digits. */
const close = (got: unknown, want: string | undefined) =>
  want === undefined || got === want || (/^-?[\d.e+]+$/.test(want) && Math.abs(Number(got) - Number(want)) <= Math.abs(Number(want)) * 1e-12) ? want : got;

/** A filter as its rule says it: `!=` and `not in` keep NULLs, `contains`
 *  and `starts` ignore case. A type that isn't a number's or a time's is
 *  compared as text. */
function where([op, value]: Shown['filters'][number], type: string): string {
  const typed = /^(BIGINT|UBIGINT|HUGEINT|INTEGER|DECIMAL.*|DOUBLE|DATE|TIMESTAMP.*|BOOLEAN)$/.test(type);
  const v = typed ? 'v' : 'v::VARCHAR';
  const of = (text: string) => (typed ? `${lit(text)}::${type}` : lit(text));
  const list = Array.isArray(value) ? value : [];
  const one = Array.isArray(value) || value === null ? '' : value;
  if (op === 'is null') return 'v IS NULL';
  if (op === 'not null') return 'v IS NOT NULL';
  if (op === 'contains') return `contains(lower(${v}), lower(${lit(one)}))`;
  if (op === 'starts') return `starts_with(lower(${v}), lower(${lit(one)}))`;
  if (op === '!=') return `${v} IS DISTINCT FROM ${of(one)}`;
  if (op === 'in') return `${v} IN (${list.map(of).join(', ')})`;
  if (op === 'not in') return `v IS NULL OR ${v} NOT IN (${list.map(of).join(', ')})`;
  // An end that is a date alone, over times, takes in its whole day.
  const day = (text: string) => type.startsWith('TIMESTAMP') && /^\d{4}-\d\d-\d\d$/.test(text);
  const after = (text: string) => `(${lit(text)}::DATE + 1)::${type}`;
  if (op === 'between' && day(list[1]!)) return `v >= ${of(list[0]!)} AND v < ${after(list[1]!)}`;
  if (op === '<=' && day(one)) return `v < ${after(one)}`;
  if (op === '>' && day(one)) return `v >= ${after(one)}`;
  if (op === 'between') return `${v} BETWEEN ${of(list[0]!)} AND ${of(list[1]!)}`;
  // No comparison keeps NaN, which DuckDB counts over every number.
  return `${v} ${op} ${of(one)}${type === 'DOUBLE' ? ' AND NOT isnan(v)' : ''}`;
}

for (const kind of ['csv', 'parquet'] as const) {
  const columns = EXPECTED.filter((column) => !column.only || column.only === kind);
  const file = lit(join(DROP, `messy.${kind}`));
  if (kind === 'parquet') await db.run(`CREATE OR REPLACE VIEW raw AS SELECT * FROM read_parquet(${file})`);
  else await db.run(`CREATE OR REPLACE VIEW raw AS SELECT * FROM read_csv(${file}, header = true, all_varchar = true, allow_quoted_nulls = false, delim = ',', quote = '"', escape = '"')`);
  const names = (await rows('DESCRIBE raw')).map((row) => String(row[0]));
  check(`${kind}: its columns`, names, columns.map((column) => column.readAs ?? column.name));
  check(`${kind}: its rows`, String((await rows('SELECT count(*) FROM raw'))[0]![0]), '6000');
  if (kind === 'parquet') {
    const types = (await rows('DESCRIBE raw')).map((row) => String(row[1]));
    check('parquet: its types', types, columns.map((column) => column.type));
    const groups = (await rows(`SELECT DISTINCT row_group_id, row_group_num_rows::VARCHAR FROM parquet_metadata(${file}) ORDER BY 1`)).map((row) => row[1]);
    check('parquet: its row groups', groups, ['2048', '2048', '1904']);
  }
  for (const [at, column] of columns.entries()) {
    const { type } = column;
    const label = `${kind} ${JSON.stringify(column.name.slice(0, 20))}`;
    await db.run(`CREATE OR REPLACE TABLE c AS SELECT id::BIGINT AS id, "${names[at]!.replaceAll('"', '""')}"::${type} AS v FROM raw`);
    for (const [id, text] of Object.entries(column.cells))
      check(`${label}, row ${id}`, plain((await rows(`SELECT v::VARCHAR FROM c WHERE id = ${id}`))[0]![0], type, true), plain(text, type, true));

    const number = /^(BIGINT|UBIGINT|HUGEINT|INTEGER|DECIMAL.*|DOUBLE)$/.test(type);
    const time = /^(DATE|TIMESTAMP.*)$/.test(type);
    // An interval is told apart by its text, as every value is by its own.
    const key = type === 'INTERVAL' ? 'v::VARCHAR' : 'v';
    const finite = type === 'DOUBLE' || type === 'DATE' ? 'v IS NOT NULL AND isfinite(v)' : 'v IS NOT NULL';
    const [figures] = await rows(
      `SELECT count(*) - count(v), count(DISTINCT ${key}) FILTER (${finite}), count(*) FILTER (v IS NOT NULL AND NOT (${finite})) FROM c`,
    );
    check(`${label}: nulls, distinct, not finite`, figures!.map(Number), [column.nulls, column.distinct, column.nonfinite ?? 0]);
    if (!number && !time) check(`${label}: repeated`, Number((await rows(`SELECT count(*) FROM (SELECT ${key} FROM c GROUP BY 1 HAVING count(*) > 1)`))[0]![0]), column.repeated);
    if (number || time) {
      const wide = number && type !== 'DOUBLE' ? 'v::DOUBLE' : 'v';
      const [span] = await rows(`SELECT min(v)::VARCHAR, max(v)::VARCHAR, ${type === 'TIMESTAMP_NS' ? 'quantile_disc(v, 0.5)' : `median(${wide})`}::VARCHAR, ${number ? 'avg(v::DOUBLE)::VARCHAR' : 'NULL'} FROM c WHERE ${finite}`);
      const want = [column.lo, column.hi, column.median, column.mean];
      check(`${label}: least, greatest, middle, mean`, want.map((figure, i) => (type === 'DOUBLE' || i > 1 ? close(span![i], figure) : figure && span![i])), want);
      if (column.sum) check(`${label}: sum`, (await rows(`SELECT sum(v)::VARCHAR FROM c WHERE ${finite}`))[0]![0], column.sum);
    }
    const groups = await rows(`SELECT ${key === 'v' ? 'any_value(v)::VARCHAR' : key}, count(*)::INTEGER FROM c GROUP BY ${key} ORDER BY 2 DESC, ${key === 'v' ? 'v' : 'any_value(v)'} NULLS LAST LIMIT ${column.groups.length}`);
    const set = (all: unknown[][]) => all.map(([value, n]) => [plain(value, type), n]);
    // Two intervals DuckDB calls equal tie in either order.
    const order = (all: unknown[][]) => (type === 'INTERVAL' ? all.map((group) => JSON.stringify(group)).sort() : all);
    check(`${label}: groups`, order(set(groups)), order(set(column.groups)));
    for (const way of ['asc', 'desc'] as const) {
      const ids = await rows(`SELECT id::INTEGER FROM c ORDER BY v IS NULL, ${type === 'DOUBLE' ? 'isnan(v), ' : ''}v ${way}, id LIMIT ${column[way].length}`);
      check(`${label}: ${way}`, ids.map((row) => row[0]), column[way]);
    }
    for (const filter of column.filters)
      check(`${label}: ${filter[0]} ${said(filter[1])}`, Number((await rows(`SELECT count(*) FROM c WHERE ${where(filter, type)}`))[0]![0]), filter[2]);

    // The pivot's limits, by README.md's words.
    const { month, ...pivot } = column.pivot;
    const value = month ? "CAST(date_trunc('month', v) AS DATE)" : key;
    const literal = month
      ? 'true'
      : type === 'DOUBLE'
        ? 'NOT isnan(s)'
        : type === 'DATE'
          ? 'NOT isfinite(s) OR year(s) BETWEEN 1 AND 9999'
          : type === 'TIMESTAMP_NS'
            ? 'epoch_ns(s) % 1000 = 0'
            : number
              ? type === 'HUGEINT' // Read as text.
                ? 'true'
                : 'length(regexp_replace(s::VARCHAR, \'\\D\', \'\', \'g\')) <= 15 OR (s = trunc(s) AND s BETWEEN -9223372036854775808 AND 18446744073709551615)'
              : 'true';
    const [spread] = await rows(
      `WITH g AS (SELECT ${value} AS s, count(*) AS n FROM c GROUP BY 1), p AS (SELECT s, n FROM g WHERE s IS NOT NULL AND (${literal}) ORDER BY n DESC, s LIMIT 24)
       SELECT (SELECT count(*) FROM p), (SELECT coalesce(sum(n), 0) FROM g WHERE s IS NULL), (SELECT coalesce(sum(n), 0) FROM g WHERE s IS NOT NULL) - (SELECT coalesce(sum(n), 0) FROM p)`,
    );
    check(`${label}: a pivot across it`, spread!.map(Number), [pivot.columns, pivot.null, pivot.other]);
  }
  const bad = await rows("SELECT category, count(*)::INTEGER FROM raw WHERE label = 'bad' GROUP BY 1 ORDER BY 2 DESC");
  check(`${kind}: the failures by category`, bad, FAILURES.byCategory);
  check(`${kind}: the failures`, bad.reduce((all, row) => all + Number(row[1]), 0), FAILURES.rows);
  const worst = await rows("SELECT id::INTEGER FROM raw WHERE label = 'bad' ORDER BY score IS NULL, isnan(score::DOUBLE), score::DOUBLE, id::BIGINT LIMIT 3");
  check(`${kind}: the failures, the lowest score first`, worst.map((row) => row[0]), FAILURES.worst);
}
console.log(failed ? `${failed} of ${checked} FAILED` : `ok  messy-expected.ts: ${checked} values by hand are the files'`);
if (failed) process.exitCode = 1;
