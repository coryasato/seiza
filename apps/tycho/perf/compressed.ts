// Whether what DuckDB keeps is stored compressed, for the checks that read
// it (`read.ts`, `jsonl.ts`, `interplay.ts`). From DuckDB 2.0 on a table is
// several times its size until a `CHECKPOINT`, which Tycho sends after
// every write that makes one (`crate/src/chunked.rs`' `Ingest::settle`,
// `view_rows.rs`' `checkpoint`); one missed wastes memory and says nothing
// (`docs/DECISIONS.md`, "Scope", 2026-12-27), so it's read here.

/** The one value a `SELECT` gives, as text. */
type Read = (sql: string) => Promise<string>;

/** Each table of the file's chunks and of the views with a segment that
 *  isn't `persistent`, as `name n/m`, and how many tables were read. Read
 *  once nothing loads or builds: a turn ends after its checkpoint. */
export async function uncompressed(read: Read): Promise<{ tables: number; loose: string[] }> {
  const names = await read(
    "SELECT string_agg(database_name || '.' || schema_name || '.' || table_name, ',' ORDER BY table_oid) FROM duckdb_tables() WHERE database_name IN ('tycho_csv', 'tycho_view')",
  );
  const tables = names.split(',').filter(Boolean);
  if (tables.length === 0) return { tables: 0, loose: [] };
  const each = tables.map((table) => `SELECT '${table}' AS name, count(*) FILTER (WHERE NOT persistent) AS n, count(*) AS m FROM pragma_storage_info('${table}')`);
  const loose = await read(`SELECT string_agg(name || ' ' || n || '/' || m, ',') FROM (${each.join(' UNION ALL ')}) WHERE n > 0`);
  return { tables: tables.length, loose: loose.split(',').filter(Boolean) };
}
