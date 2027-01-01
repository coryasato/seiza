/**
 * Tycho's own calls that reach DuckDB's worker: each posts what its plugin
 * needs there (`reads.ts`, `storage.ts`) or asks a URL's host first
 * (`remote.ts`), then calls the engine's `registerFile`; but for `openRows`,
 * whose query is sent as any is. Rust sends each
 * through the engine's `Engine::host_call` (`crate/src/sources.rs`), which
 * refuses it while the engine is down; under `?bench`, `main.ts` puts them
 * behind the bridge's own `registerFile` for the checks.
 *
 * None starts an engine: each takes the attached worker first
 * (`worker.ts`), and rejects with none.
 */

import type { Bridge } from '@seiza/duckdb/bridge';
import { countReads, fileKey } from './reads.ts';
import { abortError, probeRemote, registering, REMOTE_WAIT_MS, type RemoteFacts, type RemoteSource } from './remote.ts';
import { closeInWorker, openInWorker, storageHandle } from './storage.ts';
import { openStream } from './stream.ts';
import { attached, stopped, untilEnded } from './worker.ts';

export type { RemoteSource } from './remote.ts';

/** What each call answers of the file it registered. */
export interface FileInfo {
  name: string;
  /** Bytes: a `File`'s own, a URL's as its host answered (a host that
   *  gives no size is refused), a storage's file's as it's registered,
   *  before any write. */
  size: number;
  /** A URL's facts; null for any other source. */
  remote: RemoteFacts | null;
  /** Bytes DuckDB has read from it so far, and its reads refused, live: a
   *  shared counter its worker adds to (read with `Atomics.load`). Null for a storage's file,
   *  or without cross-origin isolation. */
  bytesRead: BigInt64Array | null;
}

/** Registers a dropped `File` to read as `name`, its reads counted. */
export async function registerCounted(bridge: Bridge, name: string, file: File): Promise<FileInfo> {
  const bytesRead = countReads(attached(), fileKey(file));
  await bridge.registerFile(name, file);
  return { name, size: file.size, bytesRead, remote: null };
}

/**
 * Registers a URL's file to read as `name`, by range, its reads counted:
 * its host is asked first what DuckDB's worker will ask and for the file's
 * two ends (`probeRemote`), and a host that can't be read by range rejects
 * here with a `RemoteRefused`, never at the first query. `source.signal`,
 * aborted, gives the open up whenever it lands: an `AbortError`, and the
 * name left unregistered. A worker that ends under the probe ends it too.
 */
export async function registerRemote(bridge: Bridge, name: string, source: string | RemoteSource): Promise<FileInfo> {
  const at = attached();
  const remote = typeof source === 'string' ? { url: source } : source;
  const url = new URL(remote.url, location.href).href;
  // Its own signal, so a stopped worker gives the probe up too, with the
  // caller's joined to it by hand: `AbortSignal.any` is newer than the
  // rest of the page asks of a browser (Safari 17.4, Firefox 124).
  const ending = new AbortController();
  const giveUp = () => ending.abort();
  if (remote.signal?.aborted) giveUp();
  else remote.signal?.addEventListener('abort', giveUp, { once: true });
  const probing = probeRemote(url, remote.waitMs ?? REMOTE_WAIT_MS, ending.signal);
  let probed: Awaited<typeof probing>;
  try {
    probed = await untilEnded(at, probing, giveUp);
  } finally {
    remote.signal?.removeEventListener('abort', giveUp);
  }
  const { size, facts } = probed;
  // The worker may have ended as the probe answered: the bridge would
  // start a new engine at the call below.
  if (at.ended) throw stopped();
  const bytesRead = countReads(at, url);
  registering(at, url);
  await bridge.registerFile(name, url);
  if (remote.signal?.aborted) {
    // Given up while DuckDB registered it: nothing is left held.
    await bridge.dropFile(name);
    throw abortError();
  }
  return { name, size, bytesRead, remote: facts };
}

/**
 * Makes a file of the origin's private file system, given by its path from
 * the root (`<dir>/<file>`), writable from SQL as `name`: a `COPY … TO
 * '<name>' (…, USE_TMP_FILE false)` then writes it in place, outside
 * DuckDB's memory (without the option it answers as done and the file
 * stays empty). DuckDB's worker opens the file by its path, exclusively (a
 * sync access handle), and holds it until the bridge's `dropFile(name)`:
 * the page reads the whole file through its own handle after that. A path
 * with an empty, `.`, or `..` part, or with no file there, is refused.
 */
export async function registerWritable(bridge: Bridge, name: string, path: string): Promise<FileInfo> {
  const at = attached();
  const { token, size } = await openInWorker(at, path);
  if (at.ended) throw stopped();
  try {
    await bridge.registerFile(name, { handle: storageHandle(token) });
  } catch (error) {
    closeInWorker(at, token, true);
    throw error;
  }
  // DuckDB holds it now: the fragment only forgets the token.
  closeInWorker(at, token, false);
  return { name, size, bytesRead: null, remote: null };
}

/** A query's rows, to be handed to `port` batch by batch and never to the
 *  page: the mark its SQL starts with, and the way to close it
 *  (`stream.ts`). */
export const openRows = (port: MessagePort): { mark: string; close(): void } => openStream(attached(), port);
