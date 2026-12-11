# Decisions archived: the DuckDB engine

The decisions [`DECISIONS.md`](DECISIONS.md) no longer holds: each one superseded, moved here whole and as written, under its area and in its order, with a one-line pointer left in its place. History: never edited, and nothing current is decided here (root `docs/DECISIONS.md`, "Repo structure").

## Engine and bridge

- **2026-09-23** · `registerFile(url)` first sends a one-byte range request and requires `206`: it rejects missing files, servers without range support, and SPA fallbacks (Vite answers unknown paths with `index.html`), and reads the real size from `Content-Range` (a compressed HEAD's `Content-Length` isn't the file size). *[M2 code review]*
