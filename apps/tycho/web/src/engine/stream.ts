/**
 * A query's rows handed from DuckDB's worker to another worker, batch by
 * batch, with no file between and none of them on the page: how a view's rows
 * reach the module that writes a workbook (`docs/DECISIONS.md`, "Scope",
 * 2026-12-31, "A saved workbook's rows reach the module in DuckDB's own
 * batches"). A plugin of the engine's (its fragment), and the page's half,
 * `openStream`.
 *
 * **The query is the engine's own,** sent through the bridge as any is, its
 * SQL after the stream's mark (`markOf`): scheduled by the lanes, canceled,
 * and stopped as any. The page's answer holds the schema alone.
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';
import type { Attached } from './worker.ts';

const STREAM_OPEN = '__tychoStreamOpen';
const STREAM_CLOSE = '__tychoStreamClose';
const MARK = '/*tycho:rows ';

/** What a streamed query's SQL starts with. */
export const markOf = (stream: number): string => `${MARK}${stream}*/`;
/** Whether `sql` is a streamed query's. */
export const streamed = (sql: string): boolean => sql.startsWith(MARK);

/** What the other worker hears on its port, in order; it answers each batch
 *  with a message of its own once it's done with it. */
export type Streamed = { schema: Uint8Array } | { batch: Uint8Array } | { end: true };

/** Batches handed over and not yet done with, past which the next waits:
 *  each is 2,048 rows at most. */
export const AHEAD = 32;
/** And their bytes, which nothing counts: DuckDB reads long texts far sooner
 *  than they're written, and 32 batches of rows of 12 kB are 780 MiB of the
 *  tab's memory. Rows of up to half a kilobyte never meet it. */
export const AHEAD_BYTES = 32 * 2 ** 20;

/**
 * The worker's side, run before DuckDB's script. DuckDB-Wasm answers a
 * streamed query's batches one a request; the engine asks for the next as
 * each is answered, and again at once where the answer is null (none ready
 * yet). So:
 *
 * - **A marked query is started as a stream** (its message's third value),
 *   so DuckDB makes its rows as they're asked for and holds none.
 * - **Each batch goes to the stream's port,** and the page's answer is null
 *   in its place, held while `AHEAD` of them, or `AHEAD_BYTES`, are out: the
 *   query waits for the writer, and DuckDB is free meanwhile.
 * - **The end is told on the port** before the page hears it. A failure is
 *   the page's alone, as any query's.
 * - **A stream closed** (`STREAM_CLOSE`) lets a held answer go, and what
 *   comes after is dropped: the page cancels the query.
 */
export const STREAM_SOURCE = `{
const streams = new Map();
const reading = new Map();
const asked = new Map();
const post = self.postMessage.bind(self);
const full = (stream) => stream.out.length >= ${AHEAD} || stream.bytes >= ${AHEAD_BYTES};
const release = (stream) => {
  const held = stream.held;
  stream.held = null;
  if (held) held();
};
self.addEventListener('message', (event) => {
  const data = event.data;
  if (!data) return;
  const open = data[${JSON.stringify(STREAM_OPEN)}];
  if (open) {
    event.stopImmediatePropagation();
    const stream = { port: open.port, out: [], bytes: 0, held: null, closed: false };
    streams.set(open.stream, stream);
    open.port.onmessage = () => {
      // Done with in the order they went.
      stream.bytes -= stream.out.shift();
      if (!full(stream)) release(stream);
    };
    return;
  }
  const close = data[${JSON.stringify(STREAM_CLOSE)}];
  if (close) {
    event.stopImmediatePropagation();
    const stream = streams.get(close.stream);
    streams.delete(close.stream);
    if (!stream) return;
    stream.closed = true;
    stream.port.close();
    release(stream);
    return;
  }
  if (data.type === 'START_PENDING_QUERY') {
    const sql = data.data[1];
    if (!sql.startsWith(${JSON.stringify(MARK)})) return;
    const stream = streams.get(Number.parseInt(sql.slice(${MARK.length}), 10));
    if (!stream) return;
    data.data[2] = true;
    reading.set(data.data[0], stream);
    asked.set(data.messageId, stream);
  } else if (data.type === 'POLL_PENDING_QUERY' || data.type === 'FETCH_QUERY_RESULTS') {
    const stream = reading.get(data.data);
    if (stream) asked.set(data.messageId, stream);
  } else if (data.type === 'DISCONNECT') {
    reading.delete(data.data);
  }
});
self.postMessage = (message, transfer) => {
  const stream = message && asked.get(message.requestId);
  if (!stream) return post(message, transfer);
  asked.delete(message.requestId);
  const bytes = message.data;
  const chunk = message.type === 'QUERY_RESULT_CHUNK';
  if (!bytes || (!chunk && message.type !== 'QUERY_RESULT_HEADER_OR_NULL')) return post(message, transfer);
  if (!chunk) {
    if (!stream.closed) stream.port.postMessage({ schema: bytes.slice() });
    return post(message, transfer);
  }
  if (!bytes.length) {
    if (!stream.closed) stream.port.postMessage({ end: true });
    return post(message, transfer);
  }
  message.data = null;
  if (stream.closed) return post(message, []);
  stream.out.push(bytes.length);
  stream.bytes += bytes.length;
  stream.port.postMessage({ batch: bytes }, [bytes.buffer]);
  if (!full(stream)) post(message, []);
  else stream.held = () => post(message, []);
};
}
`;

let streams = 0;

/** A stream opened in `at`, its batches to go to `port`: its query's mark,
 *  and the way to close it, once its query has ended or is given up. */
export function openStream(at: Attached, port: MessagePort): { mark: string; close(): void } {
  const stream = ++streams;
  at.worker.postMessage({ [STREAM_OPEN]: { stream, port } }, [port]);
  return {
    mark: markOf(stream),
    close() {
      if (!at.ended) at.worker.postMessage({ [STREAM_CLOSE]: { stream } });
    },
  };
}

export const stream: EnginePlugin = { name: 'stream', fragment: STREAM_SOURCE };
