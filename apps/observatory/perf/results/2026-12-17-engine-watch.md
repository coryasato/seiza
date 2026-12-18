# The engine's `watch` and `loading` options (2026-12-17)

Tycho M35 part E gave the DuckDB engine two more options (`engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-16 and 2026-12-17): `watch`, through which the worker's wrapper reports the worker's own Resource Timing entries and the connection policy's refusals inside the worker, wrapping nothing; and `loading`, DuckDB's wasm's bytes as they arrive, from DuckDB-Wasm's own instantiation progress. Both are off unless a host asks.

**What it changes here.** Nothing the contenders do: neither sets either option, so the wrapper holds none of the watch's source, no port is posted to the worker, and `instantiate` is passed no progress callback. No Rust changed in the engine, so no wasm did; no page SQL and no read changed. By `.claude/rules/comparison-protocol.md` the two sides still differ in the UI alone. What changes is the engine's chunk, which both contenders load after first paint: the options' code is in it whether a host sets them or not.

Its size effect, by building each contender's base level from this tree with the engine's `engine.ts` and `bridge.ts` as they were at `HEAD` (`2a9e068`, which carries the `trustedTypes` option of 2026-12-17's note) and then as they are, the rest of the tree the same; brotli at quality 11 of the engine's chunk (`assets/engine-*.js`); on Apple M1, macOS 26.6, machine `local`, gpui-kit 0.10.0:

| The engine's chunk | Before | After | Change |
|---|---|---|---|
| GPUI contender, base | 212,798 B raw, 44,262 B brotli | 214,017 B, 44,630 B | +1,219 B raw, +368 B brotli |
| TanStack contender, base | 42,873 B raw, 12,045 B brotli | 44,091 B, 12,432 B | +1,218 B raw, +387 B brotli |

The "before" figures are the "after" of `2026-12-17-engine-trusted-types.md`, read again here byte for byte. The first-paint set is unchanged on both sides.

**Not run here:** `just observatory check`. Until Tycho's M35 closes, a change Tycho makes to the engine is recorded here and type-checked by `just observatory lint` (which passes on this tree), never measured by the observatory's check: the owner's, 2026-12-17, since what Tycho needs of the engine should reach the observatory in no way, a question for a session after M35. The observatory's own session runs its check against everything listed below.

## Drift since this note: the engine changed under the contenders

Each change Tycho makes to the engine until M35 closes, one line: what it is, whether a contender sets it, its engine chunk on both base builds, and whether `just observatory lint` passed.

- **2026-12-17, `watch` and `loading`** (above): neither contender sets either; GPUI 44,630 B and TanStack 12,432 B brotli; lint passed.
- **2026-12-17, `watch` skips a request that fetched nothing** (Tycho's code review: a failed request, the network cut, reported as no file): neither contender sets `watch`; GPUI 44,759 B and TanStack 12,571 B brotli (+129 B and +139 B over the line above); lint passed.

**The rule above is carried on from M35's close to the close of Tycho's M36** (the engine split into a core and Tycho's plugins; 2026-12-18, root `docs/DECISIONS.md`, "Repo structure"): each part of it that changes the engine adds its line here and runs `just observatory lint` alone, and the observatory is re-measured once, after the split, in its own session, against every line of this list.

- **2026-12-18, the plugins' slot; the watch and the 0-byte open's cure moved to Tycho** (Tycho M36 part C; `engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-18, "The slot as built"): `createBridge` loses `watch` and gains `plugins`, which neither contender sets, so each contender's worker now runs nothing of the watch's and no wrap of DuckDB-Wasm's `openFile` (a `Proxy` over `HEAPF64` on every open, and a check awaited before `Ready`, both gone from their loads); the read counter's, the remote-size, and the storage fragments still run in both, until the next part. No Rust changed, so no wasm did. Each base build from this tree with the tracked files as at `dd23c5b`, then as they are (brotli at quality 11; Apple M1, macOS 26.6, machine `local`, gpui-kit 1.0.0):

  | | Before | After | Change |
  |---|---|---|---|
  | GPUI contender, the engine's chunk | 213,676 B raw, 44,545 B brotli | 209,306 B, 43,250 B | −4,370 B raw, −1,295 B brotli |
  | TanStack contender, the engine's chunk | 44,177 B raw, 12,506 B brotli | 39,770 B, 11,261 B | −4,407 B raw, −1,245 B brotli |
  | GPUI contender, the entry (first paint) | 116,126 B raw, 24,767 B brotli | 116,213 B, 24,799 B | +87 B raw, +32 B brotli |
  | TanStack contender, the entry (first paint) | 297,507 B raw, 79,673 B brotli | 297,587 B, 79,697 B | +80 B raw, +24 B brotli |

  **The first-paint set changed on both sides, for the first time in this list:** the bridge is in each entry, and it now imports its chunk through a function a host's plugin loader uses too (`importAgain`); the entry also names the engine's chunk by its hash, so it changes with every line here. The "before" figures aren't the line above's: the dependency upgrade of 2026-12 came between. Named for the re-measure: both contenders' first-paint JS and their engine's load. `just observatory lint` passed.
