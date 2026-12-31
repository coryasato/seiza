/**
 * The name of the Trusted Types policy Tycho makes itself, beside the
 * engine's two (`@seiza/duckdb`, `trusted-types.ts`): the page's, around
 * `new Worker` of the `blob:` address of the worker a workbook is read in
 * (`book.ts`), and it passes no other. Named in the page's connection policy
 * (`worker/src/policy.ts`).
 *
 * A module of its own, with no imports, so the Worker and the Vite config read
 * the name without what reads a workbook.
 */
export const XLSX_WORKER_POLICY = 'tycho-xlsx-worker';
