// The core imports nothing outside itself: every import of `@seiza/duckdb`'s
// own files (`src/`, `scripts/`) is a file of the package, DuckDB-Wasm, Node,
// or the host's Vite (types alone, for the plugin). A host's code reaches the
// core through its plugins (`EngineOptions.plugins`), never the other way:
// an import of an app's, `shared-web/`'s, or a component's file would ship
// to every consumer, so it fails here (`just duckdb lint`).
//
// Usage: node engines/duckdb/web/scripts/imports.ts

import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const PACKAGE = fileURLToPath(new URL('..', import.meta.url));
/** What a file of the package may import that isn't one of its own. */
const OUTSIDE = [/^@duckdb\/duckdb-wasm(\/|$)/, /^node:/, /^vite$/];
/** A `from`, a bare `import`, and a dynamic `import(…)` of a literal: an
 *  address built at run time (the bridge's retry of its own chunk) is none. */
const IMPORT = /(?:\bfrom\s*|\bimport\s*\(?\s*)(['"])([^'"\n]+)\1/g;

const files = ['src', 'scripts'].flatMap((dir) =>
  readdirSync(join(PACKAGE, dir), { recursive: true, encoding: 'utf8' })
    .filter((name) => name.endsWith('.ts'))
    .map((name) => join(PACKAGE, dir, name)),
);

const strays: string[] = [];
let imports = 0;
for (const file of files) {
  const source = readFileSync(file, 'utf8');
  for (const [, , specifier] of source.matchAll(IMPORT)) {
    imports += 1;
    const inside = specifier!.startsWith('.') ? !relative(PACKAGE, resolve(dirname(file), specifier!.split('?')[0]!)).startsWith(`..${sep}`) : OUTSIDE.some((allowed) => allowed.test(specifier!));
    if (!inside) strays.push(`${relative(PACKAGE, file)} imports ${specifier}`);
  }
}

if (!imports) {
  console.error('imports: no import found in the package, so nothing was checked');
  process.exit(2);
}
for (const stray of strays) console.error(`imports: ${stray}`);
console.log(strays.length ? `FAIL: ${strays.length} import(s) from outside @seiza/duckdb` : `imports: ${imports} in ${files.length} files, none from outside the package`);
process.exit(strays.length ? 1 : 0);
