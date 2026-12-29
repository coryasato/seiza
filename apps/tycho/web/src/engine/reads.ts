/**
 * The read counter: the bytes DuckDB reads from a registered file, and its
 * reads refused, counted in its worker, where the page never sees them. A plugin of the engine's
 * (its fragment), and `countReads`, which `calls.ts` calls before it
 * registers a file.
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';
import type { Attached } from './worker.ts';

/** The message `countReads` sends the worker; the fragment keeps it
 *  from DuckDB. */
const COUNT_MESSAGE = '__duckdbCountReads';

/** How the fragment names a dropped file. The worker gets its own copy of
 *  the `File`, so identity can't match; these fields do. */
export const fileKey = (file: File) => `file:${file.name}\0${file.size}\0${file.lastModified}`;

/**
 * Counts the bytes DuckDB reads from the file registered next under `key`
 * (a URL's address, or `fileKey` of a dropped file), for the status bar's
 * and the perf panel's "read X of Y". DuckDB reads inside its worker, with
 * synchronous XHRs (by byte range) for a URL and `FileReaderSync` on slices
 * for a dropped file. The fragment counts both into a shared counter per
 * file, which Rust reads with `Atomics.load` (`crate/src/sources.rs`,
 * `ReadCounter`), and beside the bytes the reads refused: a range that
 * failed or wasn't answered 206, a slice the browser wouldn't read, whichever
 * query asked it, with the last one's status (0 where none came: DuckDB's
 * own words leave it out where a file couldn't be sized). A size request
 * (a `HEAD`) counts as refused only where it was given up on, silent
 * (`remote.ts`, in WebKit), since no `GET` follows that one; any other's
 * failure is the `GET`'s to tell. Null without
 * cross-origin isolation (no `SharedArrayBuffer`); Tycho's page is always
 * isolated.
 *
 * Posted before the engine's register message, and the worker takes
 * messages in order, so no read goes uncounted.
 */
export function countReads(at: Attached, key: string): BigInt64Array | null {
  if (typeof SharedArrayBuffer === 'undefined') return null;
  const counter = new BigInt64Array(new SharedArrayBuffer(24));
  at.worker.postMessage({ [COUNT_MESSAGE]: { key, counter } });
  return counter;
}

/**
 * The worker's side of `countReads`, run before DuckDB's script. Wraps
 * `XMLHttpRequest` (counting each GET's response body) and `FileReaderSync`
 * (counting each read of a slice of a counted file, and both a refusal: `Blob.prototype.slice` is
 * wrapped to remember a slice's file). Runs as worker source, so it's plain JS.
 */
const COUNT_READS_SOURCE = `{
const counters = new Map();
const roots = new WeakMap();
const fileKey = (file) => 'file:' + file.name + '\\0' + file.size + '\\0' + file.lastModified;
const add = (key, bytes) => {
  const counter = key && counters.get(key);
  if (counter && bytes > 0) Atomics.add(counter, 0, BigInt(bytes));
};
const refused = (key, status) => {
  const counter = key && counters.get(key);
  if (!counter) return;
  Atomics.store(counter, 2, BigInt(status));
  Atomics.add(counter, 1, 1n);
};
self.addEventListener('message', (event) => {
  const message = event.data && event.data[${JSON.stringify(COUNT_MESSAGE)}];
  if (!message) return;
  event.stopImmediatePropagation();
  counters.set(message.key, message.counter);
});
const open = XMLHttpRequest.prototype.open;
XMLHttpRequest.prototype.open = function (method, url, ...rest) {
  const asks = String(method).toUpperCase();
  this.__duckdbCountKey = asks === 'GET' ? String(url) : null;
  this.__duckdbSizeKey = asks === 'HEAD' ? String(url) : null;
  return open.call(this, method, url, ...rest);
};
const send = XMLHttpRequest.prototype.send;
XMLHttpRequest.prototype.send = function (...args) {
  let result;
  try {
    result = send.apply(this, args);
  } catch (error) {
    refused(this.__duckdbCountKey ?? (error.name === 'TimeoutError' ? this.__duckdbSizeKey : null), 0);
    throw error;
  }
  if (this.__duckdbCountKey && this.readyState === 4 && this.status !== 206) refused(this.__duckdbCountKey, this.status);
  if (this.__duckdbCountKey && this.readyState === 4 && this.response) add(this.__duckdbCountKey, this.response.byteLength);
  return result;
};
const slice = Blob.prototype.slice;
Blob.prototype.slice = function (...args) {
  const part = slice.apply(this, args);
  roots.set(part, roots.get(this) ?? this);
  return part;
};
const read = FileReaderSync.prototype.readAsArrayBuffer;
FileReaderSync.prototype.readAsArrayBuffer = function (blob) {
  const root = roots.get(blob) ?? blob;
  let bytes;
  try {
    bytes = read.call(this, blob);
  } catch (error) {
    if (root instanceof File) refused(fileKey(root), 0);
    throw error;
  }
  if (root instanceof File) add(fileKey(root), bytes.byteLength);
  return bytes;
};
}
`;
export const reads: EnginePlugin = { name: 'reads', fragment: COUNT_READS_SOURCE };
