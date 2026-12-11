# The engine's probe for a file on any origin (2026-12-10)

Tycho M28 part B rebuilt how the DuckDB engine registers a URL (`engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-10, both entries): `registerFile` asks the file's host a ranged `HEAD` and two small ranged `GET`s (the file's first 16 bytes and last 8), each sent with `cache: 'reload'`, where it asked one one-byte `GET`; the worker's wrapper sizes a file whose host answers no ranged `HEAD`; a refusal is a kind (`EngineError::Remote`); `FileSource` gained `Remote`, and `FileInfo` a URL's facts.

**What it changes here.** Both contenders register their file by its address on the observatory's own origin, through this code (`FileSource::Url` in the GPUI contender, `bridge.registerFile(name, url)` in the TanStack one), so **each open now sends three requests before DuckDB registers the file where it sent one, alike on both sides,** two of them in parallel. No page SQL changed and no read's path did: the worker's own `HEAD` and its range reads are as they were (the observatory's server answers a ranged `HEAD` with a 206, so the wrapper's fallback never runs). By `.claude/rules/comparison-protocol.md` the two sides still differ in the UI alone. **Nothing was measured again:** the scenarios that time an open ("time to data") now include two more same-origin round trips on each side, not yet read; decided with the full check below.

Its size effect, read against the last sizes recorded here ([`2026-12-09-engine-file-calls.md`](2026-12-09-engine-file-calls.md)), not by an A/B build: the GPUI contender's wasm, release, wasm-opt with the apps' flags, brotli 11, on Apple M1, machine `local`, gpui-kit 0.10.0, built by `just observatory builds` on 2026-12-10:

| Level | 2026-12-09 | 2026-12-10 | Change |
|---|---|---|---|
| Base | 2,783.8 KiB brotli | 2,783.6 KiB | −0.2 KiB |
| Wide | 2,808.9 KiB | 2,810.7 KiB | +1.8 KiB |
| Market watch | 2,805.0 KiB | 2,806.7 KiB | +1.7 KiB |
| Live tail | 2,805.3 KiB | 2,806.3 KiB | +1.0 KiB |
| The monitoring wall | 2,811.7 KiB | 2,812.3 KiB | +0.6 KiB |

The Rust side added the refusal's kinds and a URL's facts to every `register_file` (the `Remote` source and its `GiveUp` have no caller here). The TanStack contender's data layer is unchanged at every level (34.7 KiB at base, 39.1 wide, 40.9 market, 39.1 tail, 43.3 wall, each under its limit); the probe is in the engine chunk both contenders load after first paint (11.5 KiB brotli in the TanStack build; its size before wasn't recorded). `perf/sizes.ts --check` and `perf/tanstack-sizes.ts --check` at every level pass.

**`just observatory lint` passes again:** the TanStack contender's two test stubs of a `Bridge` (`contenders/tall-table/tanstack/web/test/fixtures.test.ts`) gained `dropFile` and `readFile`, the known bug of 2026-12-09, and answer a `FileInfo` as the engine now types it (`size` a number, `remote: null`); its tests pass.

**Not run: the rest of `just observatory check`** (each level's cold time to first paint against its baseline, the scenarios' checks, the reach, the engine's files, the fixtures): a long run, left by the owner to a session of its own.
