# The engine's Trusted Types option (2026-12-17)

Tycho M35 part D gave the DuckDB engine an option, `trustedTypes` (`engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-16): for a host whose page requires Trusted Types for scripts, its two script addresses pass through two named policies, `new Worker` of the `blob:` wrapper on the page and `importScripts` of DuckDB's worker script in the wrapper. The page's policy is kept on the global by its name, since a Retry after a failed chunk imports the engine's module again. Their names are exported from a module of their own (`@seiza/duckdb/trusted-types`).

**What it changes here.** Nothing the contenders do: neither sets the option, so both start the worker as before, its address a plain string, and nothing is made in the wrapper. No Rust changed, so no wasm did; no page SQL and no read changed. By `.claude/rules/comparison-protocol.md` the two sides still differ in the UI alone. What changes is the engine's chunk, which both contenders load after first paint: the option's code is in it whether a host sets it or not.

Its size effect, by building each contender's base level from this tree with the engine's `engine.ts` as it was at `HEAD` and then as it is, the rest of the tree the same; brotli at quality 11 of the engine's chunk (`assets/engine-*.js`); on Apple M1, macOS 26.6, machine `local`, gpui-kit 0.10.0:

| The engine's chunk | Before | After | Change |
|---|---|---|---|
| GPUI contender, base | 212,010 B raw, 43,915 B brotli | 212,798 B, 44,262 B | +788 B raw, +347 B brotli |
| TanStack contender, base | 42,090 B raw, 11,792 B brotli | 42,873 B, 12,045 B | +783 B raw, +253 B brotli |

The other levels' chunks, after, read within 80 bytes of their base's (GPUI 44,186 to 44,260 B brotli; TanStack 12,056 to 12,102 B). The first-paint set is unchanged on both sides.

**`just observatory check` passes on this tree** (2026-12-17): lint, every build, the advisories, `sizes --check` and `tanstack-sizes --check`, each GPUI level's `cold --check` against its baseline, the five levels' checks on both sides, the placeholder, reach, `engine-files --controls`, the TanStack contender's view, contract, and parity, `page --check`, and the fixtures. And the `_headers` every build of it writes are byte for byte those of its builds of 2026-12-12, before the change (`shared-web/` is unchanged; Tycho's own headers are Tycho's alone).
