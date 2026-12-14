# Budget notes

`just tycho check` fails when the app wasm (brotli) grows more than 15% over `baseline.json` (`wasmBrotliKiB`), unless a row below accepts the new size. Add one row per accepted increase. The check reads the first two columns: the date (YYYY-MM-DD) and the accepted wasm brotli size in KiB. It takes the largest size among rows dated on or after `baseline.json`'s `date`, so recording a new baseline retires older acceptances.

| Date | Accepted wasm brotli (KiB) | Change | Why it's worth it |
|---|---|---|---|
| 2026-12-13 | 3296 | The export as one machine (`crate/src/export/machine.rs`), carried out by the workbench, its new reads, and its page half's calls caught: 3,295.1 KiB brotli, +16.3 over the last check's 3,278.8 | Every way an export ends is settled once, in one tested type: no task on a stopped engine, no file left under a stop, a save past DuckDB left alone |
