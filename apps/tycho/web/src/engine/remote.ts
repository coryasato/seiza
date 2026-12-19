/**
 * A file from a URL, as Tycho asks its host before the engine registers its
 * address: the probe (`probeRemote`), its refusals, and the fragment that
 * sizes a file in DuckDB's worker where its host answers no ranged `HEAD`
 * (a plugin of the engine's). The engine itself asks a URL's host nothing.
 *
 * **The probe and the fragment ask the same, in the same order,** so what
 * the probe lets through opens in the worker: change the two together, and
 * run `perf/remote-hosts.ts` after (`.claude/rules/tycho/remote.md`).
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';

/** What the probe read of a URL's file as it asked its host. */
export interface RemoteFacts {
  /** The host's `Last-Modified`, as sent, or null where it sends none.
   *  With the size, how Tycho notices a file replaced (both are readable
   *  from any origin; an `ETag` isn't, unless exposed). */
  lastModified: string | null;
  /** The file's first bytes (16, or all of a shorter file) and its last
   *  eight: enough to tell what the file is before DuckDB is asked. */
  head: Uint8Array;
  tail: Uint8Array;
}

/** A URL to read by range, with how long to wait for its host and a way to
 *  give the open up. The address alone is the same with neither. */
export interface RemoteSource {
  url: string;
  /** How long the host may take to answer what the probe asks of it
   *  before the open is refused (`timeout`), in milliseconds, all of its
   *  requests together; `REMOTE_WAIT_MS` by default. */
  waitMs?: number;
  /** Aborted, gives the open up: `registerRemote` rejects with an
   *  `AbortError` and the name is left unregistered, whenever it lands. */
  signal?: AbortSignal;
}

/** How long a URL's host may take to answer the probe, by default. */
export const REMOTE_WAIT_MS = 30_000;

/** How many of a URL's first bytes the probe hands back
 *  (`RemoteFacts.head`), and how many of its last (`tail`: a Parquet file's
 *  footer length and its magic). */
export const REMOTE_HEAD_BYTES = 16;
export const REMOTE_TAIL_BYTES = 8;

/**
 * Why a URL was refused, as far as a page can tell:
 * - `network`: a request threw. The browser gives a page no reason: a host
 *   that isn't there, a network that's down, and a host that allows no
 *   other origin (no `Access-Control-Allow-Origin`, on its own answer or a
 *   redirect's) all read alike, and so does Chromium's refusal of a body
 *   compressed against the range it asked for.
 * - `status`: the host answered, with something other than a byte range
 *   (`status`: a 403, a 404, a 416, a 200 that ignored the range).
 * - `page`: the same, and the answer says it's an HTML page (a hub's page
 *   for a file, a sign-in wall) where a file was asked.
 * - `unsized`: the host answers ranges but gives the file's size neither
 *   way: its ranged `HEAD` isn't a 206, and its `GET`'s `Content-Range`
 *   isn't exposed to other origins.
 * - `timeout`: the host didn't answer within the wait.
 */
export type RemoteRefusalKind = 'network' | 'status' | 'page' | 'unsized' | 'timeout';

/** The name of the error `registerRemote` rejects with when a URL's host
 *  can't be read by range (Rust: `crate/src/sources.rs`, `Refusal`, read
 *  from its `kind` and `status`). Its message is a plain one, and never
 *  holds the address (a signed link's query is a secret). */
export const REMOTE_REFUSED = 'RemoteRefused';

export class RemoteRefused extends Error {
  override name = REMOTE_REFUSED;
  kind: RemoteRefusalKind;
  /** The host's status, for `status` and `page`; else null. */
  status: number | null;
  constructor(kind: RemoteRefusalKind, status: number | null = null) {
    super(REFUSAL_WORDS[kind](status));
    this.kind = kind;
    this.status = status;
  }
}

const REFUSAL_WORDS: Record<RemoteRefusalKind, (status: number | null) => string> = {
  network: () => "the request failed: the file's host can't be reached, or doesn't allow other sites to read it",
  status: (status) => `the file's host answered ${status} where a byte range (206) was asked`,
  page: (status) => `the file's host answered ${status} with an HTML page where a file was asked`,
  unsized: () => "the file's host gives no size: its ranged HEAD isn't a 206 and its Content-Range isn't exposed",
  timeout: () => "the file's host didn't answer in time",
};

export const abortError = () => new DOMException('The open was given up', 'AbortError');

/**
 * Asks a URL's host what DuckDB's worker will ask of it, so a host that
 * can't be read fails here, told apart (`RemoteRefused`), and never at the
 * first query; and reads the file's two ends, which tell what the file
 * is (`crate/src/remote.rs`, `told`). Three requests, each sent with
 * `cache: 'reload'`:
 *
 * - **A ranged `HEAD`** (`Range: bytes=0-`), the worker's own sizing
 *   (the engine's `RANGE_READS_ONLY`): a 206's `Content-Length` is the file's size, as
 *   it lies, and is readable from any origin. An unranged HEAD isn't asked:
 *   its length may be a compressed body's.
 * - **A `GET` of the first bytes,** beside it: the file's head, and, where
 *   the HEAD wasn't a 206 (a host that answers it 200, or refuses HEAD: a
 *   link signed for GET), the size from its `Content-Range`, which the host
 *   must then expose. The worker's wrapper sizes such a host the same way
 *   (`REMOTE_SIZE_SOURCE`), so what registers here opens there. It must be
 *   a 206 either way: anything else is a missing file, a host without range
 *   support, or a page in the file's place (an SPA fallback's `index.html`
 *   among them).
 * - **A `GET` of the last bytes,** once the size is known.
 *
 * `cache: 'reload'` because Chromium answers a range from a whole
 * compressed body it has cached (one the page fetched whole from a host
 * that sent `Content-Encoding`), against the encoded length: the size reads
 * short and a read past it is a 416, the host asked nothing. A `GET` sent
 * this way replaces the entry (`docs/DECISIONS.md`, "The engine's plugins",
 * 2026-12-10).
 *
 * `waitMs` covers the three together; `signal` gives the open up
 * (an `AbortError`).
 */
export async function probeRemote(url: string, waitMs: number, signal: AbortSignal | undefined): Promise<{ size: number; facts: RemoteFacts }> {
  if (signal?.aborted) throw abortError();
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, waitMs);
  const giveUp = () => controller.abort();
  signal?.addEventListener('abort', giveUp, { once: true });
  const ask = async (method: 'HEAD' | 'GET', range: string): Promise<Response> => {
    try {
      return await fetch(url, { method, headers: { Range: range }, cache: 'reload', signal: controller.signal });
    } catch {
      // Cut off, by the caller or the wait; else a TypeError
      // that says only "Failed to fetch" (or "Load failed").
      if (signal?.aborted) throw abortError();
      throw new RemoteRefused(timedOut ? 'timeout' : 'network');
    }
  };
  /** A 206's body, at most `most` bytes of it; any other answer refused. */
  const bytes = async (response: Response, most: number): Promise<Uint8Array> => {
    if (response.status !== 206) {
      void response.body?.cancel();
      const page = response.ok && /^\s*(text\/html|application\/xhtml\+xml)\b/i.test(response.headers.get('Content-Type') ?? '');
      throw new RemoteRefused(page ? 'page' : 'status', response.status);
    }
    try {
      return new Uint8Array(await response.arrayBuffer()).subarray(0, most);
    } catch {
      if (signal?.aborted) throw abortError();
      throw new RemoteRefused(timedOut ? 'timeout' : 'network');
    }
  };
  try {
    // The HEAD's failure is the GET's to tell: a host may refuse HEAD
    // alone, and the GET then sizes the file.
    const [headed, first] = await Promise.all([ask('HEAD', 'bytes=0-').catch((error: unknown) => (error instanceof RemoteRefused ? null : Promise.reject(error))), ask('GET', `bytes=0-${REMOTE_HEAD_BYTES - 1}`)]);
    const head = await bytes(first, REMOTE_HEAD_BYTES);
    const length = headed?.status === 206 ? headed.headers.get('Content-Length') : null;
    const total = length ?? first.headers.get('Content-Range')?.match(/\/(\d+)$/)?.[1];
    if (total == null || !/^\d+$/.test(total)) throw new RemoteRefused('unsized');
    const size = Number(total);
    const tail = size <= REMOTE_HEAD_BYTES ? head.subarray(Math.max(0, head.length - REMOTE_TAIL_BYTES)) : await bytes(await ask('GET', `bytes=${Math.max(0, size - REMOTE_TAIL_BYTES)}-${size - 1}`), REMOTE_TAIL_BYTES);
    const lastModified = (headed?.status === 206 ? headed : first).headers.get('Last-Modified');
    return { size, facts: { lastModified, head, tail } };
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener('abort', giveUp);
    // Whatever is still in flight (a HEAD beside a GET that refused).
    controller.abort();
  }
}

/**
 * The worker's side of a URL's size, run before DuckDB's script, after
 * the read counter's (`reads.ts`, whose wrappers it calls: `plugins.ts`
 * lists it after). DuckDB-Wasm 1.32.0 sizes a
 * URL's file as it opens it with a synchronous ranged `HEAD` (`Range:
 * bytes=0-`), wants a 206 with `Content-Length`, and, with range-only reads
 * (the engine's `RANGE_READS_ONLY`), has no other way: a host that answers that HEAD 200
 * (Hugging Face's `resolve` addresses) or refuses HEAD (a link signed for
 * GET alone) fails every query, "Failed to open file". Where such a HEAD
 * isn't a 206 with a length, or throws, this asks a `GET` of the first byte
 * and, if that is a 206 whose `Content-Range` is readable, answers DuckDB
 * as the HEAD would have: a 206, the range's total as `Content-Length`, the
 * GET's `Last-Modified`. Otherwise the HEAD's own answer stands (or its
 * throw), and the open fails in DuckDB's words. `probeRemote` asks the
 * same of a host before a URL is registered, so one that registers opens.
 */
const REMOTE_SIZE_SOURCE = `{
const open = XMLHttpRequest.prototype.open;
const setRequestHeader = XMLHttpRequest.prototype.setRequestHeader;
const send = XMLHttpRequest.prototype.send;
XMLHttpRequest.prototype.open = function (method, url, ...rest) {
  // Synchronous HEADs alone: DuckDB's.
  this.__seizaHead = String(method).toUpperCase() === 'HEAD' && rest[0] === false ? { url: String(url), ranged: false } : null;
  return open.call(this, method, url, ...rest);
};
XMLHttpRequest.prototype.setRequestHeader = function (name, value) {
  if (this.__seizaHead && String(name).toLowerCase() === 'range') this.__seizaHead.ranged = true;
  return setRequestHeader.call(this, name, value);
};
XMLHttpRequest.prototype.send = function (...args) {
  const head = this.__seizaHead;
  if (!head || !head.ranged) return send.apply(this, args);
  let threw = null;
  try {
    send.apply(this, args);
    if (this.status === 206 && this.getResponseHeader('Content-Length') !== null) return;
  } catch (error) {
    threw = error;
  }
  let total = null;
  const get = new XMLHttpRequest();
  try {
    get.open('GET', head.url, false);
    get.setRequestHeader('Range', 'bytes=0-0');
    get.send(null);
    const range = get.status === 206 ? get.getResponseHeader('Content-Range') : null;
    total = range && /\\/(\\d+)$/.exec(range);
  } catch (error) {
    total = null;
  }
  if (!total) {
    if (threw) throw threw;
    return;
  }
  const answers = { 'content-length': total[1], 'last-modified': get.getResponseHeader('Last-Modified') };
  Object.defineProperty(this, 'status', { configurable: true, value: 206 });
  Object.defineProperty(this, 'getResponseHeader', { configurable: true, value: (name) => answers[String(name).toLowerCase()] ?? null });
};
}
`;
export const remoteSize: EnginePlugin = { name: 'remote-size', fragment: REMOTE_SIZE_SOURCE };
