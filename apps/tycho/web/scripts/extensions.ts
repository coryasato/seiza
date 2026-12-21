// Downloads the DuckDB extensions Tycho pins in web/duckdb-extensions.json
// (JSON, for JSON Lines: only Tycho reads it, so its pin is Tycho's and the
// engine's stays Parquet alone) into web/public/duckdb-ext/, beside the
// engine's, from the engine's source. Each file is checked against its
// pinned SHA-256; files already present and matching are kept, so this is a
// no-op after the first run. Fails unless Tycho's pin names the engine's
// DuckDB version: a DuckDB-Wasm bump moves both pins.
//
// Usage: node apps/tycho/web/scripts/extensions.ts

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

interface Pins {
  source?: string;
  duckdbVersion: string;
  extensions: Record<string, Record<string, string>>;
}

const webDir = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (file: string) => JSON.parse(readFileSync(file, 'utf8')) as Pins;
const engine = read(join(webDir, '../../../engines/duckdb/web/duckdb-extensions.json'));
const pins = read(join(webDir, 'duckdb-extensions.json'));
if (pins.duckdbVersion !== engine.duckdbVersion)
  throw new Error(`web/duckdb-extensions.json pins DuckDB ${pins.duckdbVersion}, the engine's ${engine.duckdbVersion}: fetch Tycho's extensions at the engine's version, check them, and pin their SHA-256 (.claude/rules/toolchain.md)`);
// The engine's default `extensionDir`, which Tycho's `createBridge` and
// `duckdb()` take.
const repository = join(webDir, 'public', 'duckdb-ext');
const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');

for (const [name, platforms] of Object.entries(pins.extensions)) {
  for (const [platform, expected] of Object.entries(platforms)) {
    const path = `${pins.duckdbVersion}/${platform}/${name}.duckdb_extension.wasm`;
    const file = join(repository, path);
    try {
      if (sha256(readFileSync(file)) === expected) continue;
    } catch {
      // Not downloaded yet.
    }
    const response = await fetch(`${engine.source}/${path}`);
    if (!response.ok) throw new Error(`${engine.source}/${path}: ${response.status} ${response.statusText}`);
    const bytes = new Uint8Array(await response.arrayBuffer());
    const actual = sha256(bytes);
    if (actual !== expected) throw new Error(`${path}: SHA-256 ${actual}, pinned ${expected}. Update web/duckdb-extensions.json only for a deliberate DuckDB bump.`);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(`${file}.tmp`, bytes);
    renameSync(`${file}.tmp`, file);
    console.log(`duckdb-ext (Tycho's): ${path} (${(bytes.length / 2 ** 20).toFixed(1)} MiB)`);
  }
}
