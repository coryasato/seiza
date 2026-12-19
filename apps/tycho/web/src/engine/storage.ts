/**
 * A file of the browser's storage registered for a query to write, by its
 * path: DuckDB's worker opens it there itself, since Safari won't post a
 * `FileSystemFileHandle` to a worker. A plugin of the engine's (its
 * fragment), and the page's half: `openInWorker` and `closeInWorker`, which
 * `calls.ts` calls around the engine's `registerFile` of a handle. The
 * engine passes that handle on as it is; here it is a token, which the
 * fragment swaps for the handle it opened.
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';
import { untilEnded, type Attached } from './worker.ts';

/** The messages `openInWorker` and `closeInWorker` send the fragment
 *  (`STORAGE_SOURCE`), which keeps them from DuckDB; and the key of
 *  the token DuckDB's register message carries in place of a handle. */
const STORAGE_OPEN = '__seizaStorageOpen';
const STORAGE_CLOSE = '__seizaStorageClose';
const STORAGE_TOKEN = '__seizaStorageToken';

/**
 * The worker's side of a file registered to write, run before DuckDB's
 * script. Safari 26.6 won't post a `FileSystemFileHandle` to a worker
 * ("The object can not be cloned"), so the worker opens the file itself,
 * by its path in the origin's private file system (`docs/DECISIONS.md`,
 * "The engine's plugins", 2026-12-10):
 *
 * - **The open** (`STORAGE_OPEN`, with a path, a token, and a port): walks
 *   `navigator.storage.getDirectory()` to the file, creating nothing, takes
 *   a sync access handle, keeps it under the token, and answers its size or
 *   the error's words.
 * - **The swap:** DuckDB-Wasm's own `REGISTER_FILE_HANDLE` message then
 *   arrives with `{ [STORAGE_TOKEN]: token }` as its handle; this listener,
 *   added before DuckDB's `onmessage`, puts the handle in its place, which
 *   DuckDB takes as it is (a `FileSystemSyncAccessHandle`). Synchronous, so
 *   DuckDB's messages keep their order. A token with no handle becomes
 *   null, which DuckDB refuses.
 * - **The close** (`STORAGE_CLOSE`), once the register has settled: the
 *   token is forgotten, and the handle closed if DuckDB refused it, as the
 *   page says (DuckDB's own record of what it holds is private).
 */
const STORAGE_SOURCE = `{
const opened = new Map();
const words = (error) => (error && error.name ? error.name + ': ' + error.message : String(error));
self.addEventListener('message', (event) => {
  const data = event.data;
  const open = data && data[${JSON.stringify(STORAGE_OPEN)}];
  if (open) {
    event.stopImmediatePropagation();
    (async () => {
      const parts = open.path.split('/');
      if (parts.some((part) => part === '' || part === '.' || part === '..')) throw new Error('not a path in the storage: "' + open.path + '"');
      let directory = await navigator.storage.getDirectory();
      for (const part of parts.slice(0, -1)) directory = await directory.getDirectoryHandle(part);
      const file = await directory.getFileHandle(parts[parts.length - 1]);
      const handle = await file.createSyncAccessHandle();
      let size;
      try {
        size = handle.getSize();
      } catch (error) {
        // Nothing would close it after a failed open.
        handle.close();
        throw error;
      }
      opened.set(open.token, handle);
      return size;
    })().then(
      (size) => open.port.postMessage({ size }),
      (error) => open.port.postMessage({ error: words(error) }),
    );
    return;
  }
  const close = data && data[${JSON.stringify(STORAGE_CLOSE)}];
  if (close) {
    event.stopImmediatePropagation();
    const handle = opened.get(close.token);
    opened.delete(close.token);
    if (handle && close.refused) handle.close();
    return;
  }
  if (data && data.type === 'REGISTER_FILE_HANDLE' && Array.isArray(data.data)) {
    const given = data.data[1];
    const token = given && typeof given === 'object' ? given[${JSON.stringify(STORAGE_TOKEN)}] : undefined;
    if (token === undefined) return;
    data.data[1] = opened.get(token) ?? null;
  }
});
}
`;
/** Each open asked of the fragment, for its token. */
let storageOpens = 0;

/** What the engine's `registerFile` is given as the handle for `token`. */
export const storageHandle = (token: number) => ({ [STORAGE_TOKEN]: token });

/** Asks the fragment to open `path`: its token and the file's size, or a
 *  rejection in the browser's words; as stopped if the worker ends first
 *  (it never answers then). */
export function openInWorker(at: Attached, path: string): Promise<{ token: number; size: number }> {
  const token = ++storageOpens;
  const { port1, port2 } = new MessageChannel();
  const answer = new Promise<{ token: number; size: number }>((resolve, reject) => {
    port1.onmessage = ({ data }: MessageEvent<{ size: number } | { error: string }>) => {
      port1.close();
      if ('error' in data) reject(new Error(`Couldn't open ${path} in the browser's storage: ${data.error}`));
      else resolve({ token, size: data.size });
    };
  });
  at.worker.postMessage({ [STORAGE_OPEN]: { path, token, port: port2 } }, [port2]);
  return untilEnded(at, answer, () => port1.close());
}

/** Once the register has settled: the fragment forgets `token`, and closes
 *  its handle if DuckDB `refused` it (the handle isn't DuckDB's then, and
 *  the page can still remove its file). */
export function closeInWorker(at: Attached, token: number, refused: boolean): void {
  at.worker.postMessage({ [STORAGE_CLOSE]: { token, refused } });
}

export const storage: EnginePlugin = { name: 'storage', fragment: STORAGE_SOURCE };
