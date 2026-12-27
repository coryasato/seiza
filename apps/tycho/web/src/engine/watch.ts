/**
 * The watch: what DuckDB's worker fetched (a request that failed is none)
 * and what the page's connection policy refused there, which no page sees:
 * a worker's requests are in the worker's own Resource Timing, never the
 * page's, and a `securitypolicyviolation` fires inside the worker alone; and
 * when DuckDB is opened there. A
 * plugin of the engine's (`@seiza/duckdb`'s `EnginePlugin`): its fragment
 * observes the worker's own timeline (buffered, so nothing before the
 * observer is lost) and listens for refusals, and posts each to the page as
 * a `WorkerReport` through a port of its own; nothing is wrapped, and each
 * worker started again (a restart) does the same. WebKit, the policy
 * enforced, fires no event for a connection refused in a worker, so the
 * page hears none of those there (`.claude/rules/tycho/trust.md`).
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';

/** What DuckDB's worker reported: a request its own timeline lists, by its
 *  address and its body's decoded size (the one size every browser gives
 *  alike; 0 for another origin's that doesn't allow its timing), a
 *  connection its policy refused, with the address as the browser gives it
 *  (whole, text from outside) and the directive that refused it, or that
 *  DuckDB is being opened: its wasm is in, whatever the timeline says of
 *  one the browser had kept. */
export type WorkerReport = { kind: 'opening' } | { kind: 'fetched'; url: string; size: number } | { kind: 'refused'; url: string; directive: string };

/** The message the plugin's `attach` sends the worker, with the port its
 *  reports come back on; the fragment keeps it from DuckDB. */
const WATCH_MESSAGE = '__seizaWatch';

/**
 * The worker's side, run first in the wrapper (the plugin is first in
 * Tycho's list, `plugins.ts`), so its listener is there before any other
 * fragment and before DuckDB's script is imported: each request
 * the worker's own timeline lists (a buffered observer, so the import's
 * own entry, made before it, is heard too) and each connection the
 * policy refuses there, posted to the page as a `WorkerReport` once its
 * port arrives (`WATCH_MESSAGE`, the page's first message), queued until
 * then. Nothing is wrapped. The timeline is cleared as it is read, so a
 * long read of a remote file never fills its buffer. Runs as worker
 * source, so it's plain JS.
 */
const WATCH_SOURCE = `{
const queue = [];
let port = null;
const post = (report) => (port ? port.postMessage(report) : queue.push(report));
self.addEventListener('message', (event) => {
  const given = event.data && event.data[${JSON.stringify(WATCH_MESSAGE)}];
  if (!given) return;
  event.stopImmediatePropagation();
  port = given;
  for (const report of queue.splice(0)) port.postMessage(report);
});
// DuckDB-Wasm asks its worker to open once its wasm has compiled.
self.addEventListener('message', (event) => {
  if (event.data && event.data.type === 'OPEN') post({ kind: 'opening' });
});
self.addEventListener('securitypolicyviolation', (event) =>
  post({ kind: 'refused', url: String(event.blockedURI || ''), directive: String(event.effectiveDirective || event.violatedDirective || '') }),
);
try {
  // A request that failed (the network cut) fetched nothing: its status
  // where the browser gives one, else no body and no bytes over the wire.
  const arrived = (entry) =>
    entry.responseStatus > 0 ? entry.responseStatus < 400 : (entry.decodedBodySize || 0) > 0 || (entry.transferSize || 0) > 0;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) if (arrived(entry)) post({ kind: 'fetched', url: entry.name, size: entry.decodedBodySize || 0 });
    performance.clearResourceTimings();
  }).observe({ type: 'resource', buffered: true });
} catch (error) {
  // No timeline in this worker: nothing to report of it.
}
}
`;

/** The watch as a plugin: `heard` is called on the page with each report,
 *  in the order the worker posted them. Its port is posted as the worker
 *  is made, before any of DuckDB's messages (the engine calls `attach`
 *  then), and the fragment keeps it from DuckDB. */
export function watch(heard: (report: WorkerReport) => void): EnginePlugin {
  return {
    name: 'watch',
    fragment: WATCH_SOURCE,
    attach(worker) {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = ({ data }: MessageEvent<WorkerReport>) => {
        if (data && (data.kind === 'fetched' || data.kind === 'refused' || data.kind === 'opening')) heard(data);
      };
      worker.postMessage({ [WATCH_MESSAGE]: port2 }, [port2]);
    },
  };
}
