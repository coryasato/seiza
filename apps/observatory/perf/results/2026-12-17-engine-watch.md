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

- **2026-12-18, the read counter, a URL's probe, and the storage open moved to Tycho; `Engine::host_call`** (Tycho M36 part D; `engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-18, "The calls as built"): the core's `registerFile` takes a `File`, an address, or a handle, and holds none of the rest, so each contender's worker now runs nothing of a host's at all (the three fragments Part C left are gone: no wrap of `XMLHttpRequest`, `Blob.prototype.slice`, or `FileReaderSync`, and no message listener before DuckDB's). **Each contender's open sends three fewer requests:** the core asks a URL's host nothing, where the probe sent a ranged `HEAD` and two ranged `GET`s (16 bytes and 8) before DuckDB's own; DuckDB's ranged `HEAD` at its first open is unchanged. `FileInfo` is `{ name, size }`, a URL's size null, which neither contender reads. Rust changed too, so the GPUI contender's wasm did: `FileSource::Remote` and its types, `Refusal`, `EngineError::Remote`, `ReadCounter`, and `register_writable` left `seiza-duckdb`, `Engine::host_call` and `HostCallError` came in (no contender calls either), and `open_parquet` answers the summary alone, so the contender's two callers (`host.rs`, `wall.rs`) lost the value they dropped. The TanStack contender's two test fakes of the bridge lost `bytesRead` and `remote` (`test/fixtures.test.ts`, the one observatory file edited besides those two). Each base build as Part C left it (its "after" above, read again byte for byte), then from this tree (brotli at quality 11; Apple M1, macOS 26.6, machine `local`, gpui-kit 1.0.0):

  | | Before | After | Change |
  |---|---|---|---|
  | GPUI contender, the engine's chunk | 209,306 B raw, 43,250 B brotli | 201,099 B, 40,733 B | −8,207 B raw, −2,517 B brotli |
  | TanStack contender, the engine's chunk | 39,770 B raw, 11,261 B brotli | 31,586 B, 8,702 B | −8,184 B raw, −2,559 B brotli |
  | GPUI contender, the wasm (first paint) | 9,234,476 B raw, 2,477,423 B brotli, SHA-256 `eed3186bbe0c3949…` | 9,231,450 B, 2,474,482 B, `6c3d26794f045f0c…` | −3,026 B raw, −2,941 B brotli |
  | GPUI contender, the entry (first paint) | 116,213 B raw, 24,799 B brotli | 115,619 B, 24,670 B | −594 B raw, −129 B brotli |
  | TanStack contender, the entry (first paint) | 297,587 B raw, 79,697 B brotli | 297,587 B, 79,693 B | 0 B raw, −4 B brotli |

  The GPUI contender's entry holds wasm-bindgen's glue, which lost the imports the moved Rust made (the counter's `Atomics.load`, the facts' getters); the TanStack contender's entry changed only in the engine's chunk's name. Named for the re-measure: the three fewer requests at each open (every scenario that times an open or counts requests or bytes), both first-paint sets, and the engine's load. `perf/data-read.ts` reads `bytesRead` through Tycho's `?bench` bridge, which still answers it (Tycho's own call now). `just observatory lint` passed, and the TanStack contender's tests (145 of 145 run); its check was not run.

- **2026-12-18, the view moved to Tycho; the engine's `sort` and `find` features gone** (Tycho M36 part E; `engines/duckdb/docs/DECISIONS.md`, "Table source", 2026-12-18): `view.rs` (`ViewRows`, the filters' indexes, the sorted copies, find) left the engine's crate whole for Tycho's (`apps/tycho/crate/src/view_rows.rs`). Neither contender named any of it, and no JS changed, so the TanStack contender's build is untouched. **The GPUI contender's wasm changed anyway, by one function, with no code of the view's in it before or after:** read with symbol names kept (the release profile with `strip = false` alone), the two builds differ in `<u8 as SlicePartialEq<u8>>::equal_same_length`, a 17-byte shared helper, gone, and `<Option<arrow::Value> as PartialEq>::ne` (`Lockdown::judge`'s comparisons, which the contender links and never runs) one byte longer, the helper inlined into it; every other function and the engine crate's hash are the same. With the view in the crate, its own slice comparisons kept a shared instance of the helper, which the Arrow value's comparison called; without it, the compiler inlined it. Not the line shift of the edited `lib.rs`: the same edit with its two lines put back built the same changed wasm.

  | | Before | After | Change |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint) | 9,231,450 B, SHA-256 `6c3d26794f045f0c…` | 9,231,450 B, `8d24556fcc08105f…` | 0 B; cargo's own output −16 B (12,698,036 to 12,698,020) |
  | GPUI contender, the entry (first paint) | 115,619 B | 115,619 B | the wasm's name, and wasm-bindgen's index of each of the 8 wasm functions it calls by index (40 places), each one lower; nothing else |
  | GPUI contender, the fonts chunk and `index.html` | 2,673 B | 2,673 B | the hashed names alone |
  | GPUI contender, the engine's chunk | `engine-Da-Wbmgy.js` | the same file | none |

  Named for the re-measure: the GPUI contender's first-paint wasm, whose bytes changed and size didn't. Read for the byte check: a change to a crate a contender links can change its wasm through what the compiler shares and inlines, though nothing removed was ever linked, so "nothing of it was called" is never read as "unchanged"; the check names the wasm, and the line says why. `just observatory lint` passed; its check was not run.

- **2026-12-18, the lanes moved to Tycho; a scheduler slot in the core** (Tycho M36 part F; `engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-18, "The scheduler as built"): `lanes.ts` left the engine for Tycho's plugins (`apps/tycho/web/src/engine/lanes.ts`), and a plugin's life may now answer `schedule`, the worker's scheduler; with none, as on both contenders, every query runs at once (`runAtOnce`). **Each contender's queries no longer pass through `Lanes.run`:** no `writesTo` reading each query's SQL, and no lane tested against every other before each slice; `between` resolves at once. Neither contender sends a background query or a write, so what DuckDB is asked, and in what order, is unchanged; what each query costs on the page before its slices is less. One path is new and never taken on either contender: a query its scheduler cuts short between two slices, with no cancel, is canceled in DuckDB and rolled back (the code review's; with no scheduler, `between` never rejects). No Rust changed: the GPUI contender's wasm is Part E's to the byte. Each base build as Part E left it (the engine's chunk Part D's, since Part E changed no JS), then from this tree (brotli at quality 11; Apple M1, macOS 26.6, machine `local`, gpui-kit 1.0.0):

  | | Before | After | Change |
  |---|---|---|---|
  | GPUI contender, the engine's chunk | 201,099 B raw, 40,733 B brotli | 199,499 B, 40,211 B | −1,600 B raw, −522 B brotli |
  | TanStack contender, the engine's chunk | 31,586 B raw, 8,702 B brotli | 29,984 B, 8,073 B | −1,602 B raw, −629 B brotli |
  | GPUI contender, the wasm (first paint) | 9,231,450 B, SHA-256 `8d24556fcc08105f…` | the same file | none |
  | GPUI contender, the entry (first paint) | 115,619 B raw | 115,619 B | the engine's chunk's name alone |
  | TanStack contender, the entry (first paint) | 297,587 B raw | 297,587 B | the engine's chunk's name alone |

  The entries' sizes are read, their contents not diffed: `bridge.ts`, which they hold, changed in a comment and a type export alone, so the chunk's name is what's left to differ. Named for the re-measure: the engine's chunk on both sides, and every query's path on the page (each scenario's page reads). `just observatory lint` passed; its check was not run.

- **2026-12-18, the byte check's list** (Tycho M36 part G; `docs/DECISIONS.md`, "Measurement", 2026-12-18): `perf/bytes.json` holds every file of all ten contender builds from `a0fb54a`, the tree after the split, marked not yet measured. No engine code changed. Its base builds are the line above's "after" to the byte: the GPUI contender's wasm `8d24556fcc08105f…` (9,231,450 B), the engine's chunk 199,499 B and 29,984 B, the entries 115,619 B and 297,587 B. From here `just observatory bytes` names what a change reaches; the re-measure in the observatory's PLAN ("The engine split's catch-up") runs it first, against this list. `just observatory lint` passed.

- **2026-12-20, a list of any type laid out as text** (Tycho M38 part B; Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-20, "Three defects a nested column has today…"): the adapter's `ColumnInfo::tall_table_column` (`engines/duckdb/crate/src/tall_table.rs`) takes a type that ends in `]` (`DECIMAL(18,3)[]`, `TIMESTAMP[]`, a fixed-size array) as `ColumnKind::Text` before it matches `DECIMAL…` and `TIMESTAMP…` by their start, which took such a list for a number or a time. **Code the GPUI contender calls:** it lays out every column through `tall_table_column`, and no column of its data files is a list, so the new arm runs and never matches; what it lays out is unchanged. Nothing else of the core changed: the page SQL (`ParquetFile::page_sql`, `components/tall-table/fixtures/sql.json`), the Arrow reader, and the engine's JS are as they were. Tycho's JSON extension is Tycho's own pin, fetch, and lockdown step, and its nested values' text is Tycho's SQL over the engine's page SQL: neither reaches a contender. `just observatory bytes` (Apple M1, macOS 26.6, machine `local`):

  | | Before (the list, `a0fb54a`) | After | Change |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,231,450 B | 9,231,466 B, 2,475,217 B brotli, SHA-256 `2d180a034c6a8f7b…` | +16 B raw |
  | GPUI contender, the wasm, wide, market, tail, and wall | 9,305,630 B, 9,296,404 B, 9,300,102 B, 9,310,190 B | 9,305,646 B, 9,296,420 B, 9,300,118 B, 9,310,206 B | +16 B raw each |
  | GPUI contender, the entry, the fonts chunk, and `index.html` | | | the wasm's hashed name alone |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's first-paint wasm at each level, which grew 16 bytes by a branch it runs once a column. `just duckdb check` passed; `just observatory fixtures` passed; the observatory's check was not run.

- **2026-12-22, an infinite date or time written as DuckDB's word** (Tycho M40 part C; the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-12-22): the Arrow reader's text of a `Value` (`engines/duckdb/crate/src/arrow.rs`) says `infinity` or `-infinity` for a date or a time stored as its type's greatest number or that number's negative, which it wrote as `5881580-07-11`. **Code the GPUI contender calls:** each date or time it writes as a cell's text is compared with those two first, and its data files hold no infinite one, so what it draws is unchanged. Nothing else of the core changed: the page SQL and the engine's JS are as they were.

  | | Before (2026-12-20's line) | After | Change |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,231,466 B, 2,475,217 B brotli | 9,231,609 B, 2,475,177 B brotli, SHA-256 `ee04bb3ce796a27b…` | +143 B raw, −40 B brotli |
  | GPUI contender, the wasm, wide, market, tail, and wall | 9,305,646 B, 9,296,420 B, 9,300,118 B, 9,310,206 B | 9,305,789 B, 9,296,564 B, 9,300,263 B, 9,310,349 B | +143, +144, +145, and +143 B raw |
  | GPUI contender, the entry, the fonts chunk, and `index.html` | | | the wasm's hashed name alone |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's first-paint wasm at each level, and its cells' text on a file with dates. `just duckdb check` and `just observatory fixtures` passed; the observatory's check was not run.
- **2026-12-23, a value written as DuckDB's cast to text writes it, and an interval read** (Tycho M42 part C; the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-12-23): the Arrow reader's text of a `Value` (`engines/duckdb/crate/src/arrow.rs`) leaves the zeros off a time's fraction, writes a year before 1 as `0044-03-15 (BC)` and bytes as text where they're printable, and an `INTERVAL` decodes where it was a placeholder column. **Code the GPUI contender calls:** the text of each date and time it draws. What it draws is unchanged: its data files hold dates and times of whole seconds within years 1 to 9999, no bytes, and no interval. Nothing else of the core changed: the page SQL and the engine's JS are as they were.

  | | Before (2026-12-22's line) | After | Change |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,231,609 B, 2,475,177 B brotli | 9,232,881 B, 2,477,361 B brotli, SHA-256 `28de6551ad75a9d0…` | +1,272 B raw, +2,184 B brotli |
  | GPUI contender, the wasm, wide, market, tail, and wall | 9,305,789 B, 9,296,564 B, 9,300,263 B, 9,310,349 B | 9,307,058 B, 9,297,816 B, 9,301,513 B, 9,311,596 B | +1,269, +1,252, +1,250, and +1,247 B raw |
  | GPUI contender, the entry, the fonts chunk, and `index.html` | | | the wasm's hashed name alone |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's first-paint wasm at each level, and its cells' text on a file with dates or times. `just duckdb check` and `just observatory fixtures` passed; the observatory's check was not run.
- **2026-12-23, a header's line break drawn as `¶`** (Tycho M42 part C): the tall table draws a column's name on one line, a line break in it as a cell's `¶` (`components/tall-table/src/state.rs`, `header_text`), where the name ended at the break. **Code the GPUI contender calls:** each header drawn is read for a line break first, and its data files' names hold none, so what it draws is unchanged.

  | | Before (the line above) | After | Change |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,232,881 B, 2,477,361 B brotli | 9,233,091 B, 2,475,304 B brotli, SHA-256 `d58db17199ac2bbc…` | +210 B raw, −2,057 B brotli |
  | GPUI contender, the wasm, wide, market, tail, and wall | 9,307,058 B, 9,297,816 B, 9,301,513 B, 9,311,596 B | 9,307,264 B, 9,298,021 B, 9,301,716 B, 9,311,797 B | +206, +205, +203, and +201 B raw |
  | GPUI contender, the entry, the fonts chunk, and `index.html` | | | the wasm's hashed name alone |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's first-paint wasm at each level. `just observatory fixtures` passed; the observatory's check was not run.
- **2026-12-25, the shared bootstrap's fetch given by its page, and a header's own text** (Tycho M42 part E; the root `docs/DECISIONS.md`, "Static placeholder shell", 2026-12-25): `boot` takes a `get` for the font's bytes, `fetch` where left out (`shared-web/src/bootstrap.ts`), and `seizaViteConfig` an `earlyFetch`, off here, so the contenders' preload links stay. **Code the GPUI contender calls:** the same `fetch`, passed as an argument. The tall table's `header-text` is a feature neither contender builds, and leaves the wasm as the line above records it, byte for byte in size.

  | What the observatory builds | Before | After | Difference |
  |---|---|---|---|
  | GPUI contender, the entry (first paint), base | 115,619 B | 115,631 B | +12 B raw |
  | GPUI contender, the entry, wide, market, tail, and wall | 116,443 B, 117,118 B, 117,263 B, 124,657 B | 116,455 B, 117,130 B, 117,275 B, 124,669 B | +12 B raw each |
  | GPUI contender, the wasm, every level | | unchanged since 2026-12-23 | none |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's entry at each level. The observatory's check was not run.
- **2026-12-26, a column's edge held across new columns** (Tycho's open questions; the tall table's `docs/DECISIONS.md`, "Features", 2026-12-26): `set_columns` carries a held `resize` drag on (`components/tall-table/src/state.rs`, `state/resize.rs`). **Code the GPUI contender calls, at the wide sheet's level alone** (the one level with `resize`): a drag keeps the pointer's x at each move, and a pinned column's limit is summed by a function of its own from the columns, the same figure. It never calls `set_columns`, so what a drag there draws is unchanged. At the other levels it calls nothing changed, and only the line numbers of panic sites below the lines added differ.

  | What the observatory builds | Before | After | Difference |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,233,091 B, SHA-256 `d58db17199ac2bbc…` | 9,233,091 B, SHA-256 `f1f94f03483c9585…` | the same size |
  | GPUI contender, the wasm, wide | 9,307,264 B | 9,307,384 B, SHA-256 `e702f9fa40813375…` | +120 B raw |
  | GPUI contender, the wasm, market, tail, and wall | 9,298,021 B, 9,301,716 B, 9,311,797 B | | the same sizes |
  | GPUI contender, the entry, every level | | | the wasm's hashed name alone |
  | TanStack contender, every level | | unchanged | none |

  Named for the re-measure: the GPUI contender's wasm at the wide sheet's level, and its column drag. The observatory's check was not run.
- **2026-12-26, a held column's limit after its order is given back** (Tycho's code review; the tall table's `docs/DECISIONS.md`, "Features", 2026-12-26): a pinned column's limit is summed again when the order changes under a held `resize` drag (`components/tall-table/src/state/resize.rs`, `state/reorder.rs`). **Code the GPUI contender never builds:** it is there only with `reorder`, which no level turns on. The wide sheet's wasm alone moves, at the same size, by the line numbers of the panic sites below the lines added to `resize.rs`.

  | What the observatory builds | Before | After | Difference |
  |---|---|---|---|
  | GPUI contender, the wasm (first paint), base | 9,233,091 B, SHA-256 `f1f94f03483c9585…` | unchanged | none |
  | GPUI contender, the wasm, wide | 9,307,384 B, SHA-256 `e702f9fa40813375…` | 9,307,384 B, SHA-256 `371cba28dadb3825…` | the same size |
  | GPUI contender, the wasm, market, tail, and wall | 9,298,021 B, 9,301,716 B, 9,311,797 B | | the same sizes |
  | TanStack contender, every level | | unchanged | none |

  Nothing new is named for the re-measure. The observatory's check was not run.
- **2026-12-27, DuckDB-Wasm 1.32.0 → 1.33.1-dev136.0** (DuckDB 1.4.3 → 2.0.1; the engine's M2 part B; root `docs/DECISIONS.md`, "Toolchain and build", 2026-12-27): **every file of DuckDB's changes, on both sides alike.** One bundle, `base`, in place of `eh` and `mvp`; `db.open` told `opfs: { disabled: true }` and `spill: false`; the Parquet extension v2.0.1, `wasm_eh` alone. Rust changed by one function the GPUI contender calls: `EngineError::is_read_failure` knows two more of Thrift's words, and asks for the three through `is_misread`. The justfile's `--compressed` lists name `duckdb-base`; no other file of the observatory's was edited. `just observatory bytes`' files (brotli at quality 11; Apple M1, macOS 26.6, machine `local`):

  | What the observatory builds | Before | After | Difference |
  |---|---|---|---|
  | Both, DuckDB's wasm, every level | `duckdb-eh`, `duckdb-mvp` | `duckdb-base`, 33,728,679 B, 5,636 KiB brotli | one file for two |
  | Both, DuckDB's worker, every level | `browser-eh`, `browser-mvp` | `browser-base`, 796,726 B, 158 KiB brotli | one file for two |
  | Both, the Parquet extension, every level | `v1.4.3/wasm_eh`, `wasm_mvp` | `v2.0.1/wasm_eh`, 3,332,851 B, 543 KiB brotli | one file for two |
  | GPUI contender, the engine's chunk, base | 199,499 B | 199,449 B, 40,252 B brotli | −50 B raw |
  | TanStack contender, the engine's chunk, base | 29,984 B | 29,934 B, 8,191 B brotli | −50 B raw |
  | GPUI contender, the wasm (first paint), base | 9,233,091 B, SHA-256 `f1f94f03483c9585…` | 9,233,175 B, 2,476,053 B brotli, SHA-256 `6df2e164650d3bc2…` | +84 B raw |
  | GPUI contender, the wasm, wide, market, tail, and wall | 9,307,384 B, 9,298,021 B, 9,301,716 B, 9,311,797 B | 9,307,469 B, 9,298,100 B, 9,301,798 B, 9,311,879 B | +79 to +85 B raw |

  Named for the re-measure: every scenario, since every page is read through DuckDB. A checkout built before the bump keeps the old extensions in each contender's `public/duckdb/v1.4.3/` (gitignored), which Vite copies into the build; this one's were deleted and every build made again. The observatory's check was not run.
- **2027-01-01, the workspace's lock moved with Tycho's XLSX module** (Tycho M46): `libc` 0.2.189 → 0.2.192 is the one package the GPUI contender builds that changed version; the rest are the module's own or native's (`zbus`). The engine's core, the tall table, `shared/`, and `shared-web/`'s host code are as they were at the line above. **Code the GPUI contender doesn't call through any line of ours.** Its wasm alone moves beyond what the line above lists: base 9,233,175 B to 9,233,139 B (SHA-256 `4362c7ebcb60be29…`), wide 9,307,469 to 9,307,504, market 9,298,100 to 9,298,060, tail 9,301,798 to 9,301,801, wall 9,311,879 to 9,311,871. Which change moved each byte wasn't traced. Named for the re-measure: nothing new, since every scenario is already. The observatory's check was not run.
