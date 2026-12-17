/**
 * The names of the engine's two Trusted Types policies, for a host whose
 * connection policy requires Trusted Types for scripts
 * (`require-trusted-types-for 'script'`): it names both in its
 * `trusted-types` directive and starts the engine with `trustedTypes: true`
 * (`EngineOptions`). Each passes only an address the engine built itself:
 *
 * - `WORKER`: the page's, around `new Worker` of the `blob:` wrapper the
 *   engine made (`startWorker`); made once a page.
 * - `SCRIPT`: the wrapper's, around `importScripts` of DuckDB's own worker
 *   script; made once in each worker, so a worker started again makes its
 *   own.
 *
 * A module of its own, with no imports, so a host's server (a Worker, a
 * Vite config) can read the names without loading the engine.
 */
export const TRUSTED_TYPES_POLICIES = {
  WORKER: 'seiza-duckdb-worker',
  SCRIPT: 'seiza-duckdb-script',
} as const;
