import { defineConfig } from 'vite';
import { duckdb } from '@seiza/duckdb/vite';
import { seizaViteConfig } from '@seiza/web/vite';

// The bare host is never deployed: no placeholder shell, no base path. The
// engine's extensions are in `public/duckdb-ext/` (`just duckdb extensions`).
export default defineConfig(
  seizaViteConfig(
    {
      // What first paint waits on: the host's wasm and the UI font. DuckDB's
      // bundles load after it and must not be listed here.
      preload: ['duckdb_host_bg.wasm', 'IBMPlexSans-Regular.ttf'],
    },
    { plugins: [duckdb()] },
  ),
);
