/**
 * Views kept on this device, and the page's settings: the page's half, the
 * one module that touches `localStorage` (`web/scripts/page-rules.ts`
 * holds the store to it). It stores what the app hands it and nothing
 * else: every key and text is the crate's (`crate/src/written/entry.rs`,
 * `crate/src/workbench/keeping.rs`), and every word said of it too.
 *
 * `localStorage` is read inside a `try`, once a call: a browser that gives
 * the page none has it `null`, or throws on its touch (`docs/DECISIONS.md`,
 * "Scope", 2026-12-19, "Kept views are stored in `localStorage`…"). A
 * write refused keeps the old value whole. `navigator.storage.persist` is
 * never called. Nothing here runs as the module loads.
 */

/** What every key of Tycho's starts with (`crate/src/written/entry.rs`,
 *  `PREFIX`). */
const PREFIX = 'tycho:';

/** The page's storage, or null where the browser gives it none. */
function store(): Storage | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

/** The text under `key`, or null where none is. Throws where the browser
 *  gives the page no storage: the app says so. */
export function keptRead(key: string): string | null {
  const storage = store();
  if (storage === null) throw new Error('no storage');
  return storage.getItem(key);
}

/** `text` stored under `key`: `ok`, `full` (the browser refused it for
 *  room), or `off` (no storage, or any other refusal). */
export function keptWrite(key: string, text: string): 'ok' | 'full' | 'off' {
  const storage = store();
  if (storage === null) return 'off';
  try {
    storage.setItem(key, text);
    return 'ok';
  } catch (error) {
    return error instanceof DOMException && (error.name === 'QuotaExceededError' || error.code === 22) ? 'full' : 'off';
  }
}

/** The key removed; nothing where there's no storage. */
export function keptRemove(key: string): void {
  try {
    store()?.removeItem(key);
  } catch {
    // Nothing stored can be removed where nothing can be.
  }
}

/** Every `[key, text]` under Tycho's prefix, for the app's one reader
 *  (`App.kept_list`); none where there's no storage. */
export function keptPairs(): [string, string][] {
  const storage = store();
  if (storage === null) return [];
  const pairs: [string, string][] = [];
  try {
    for (let at = 0; at < storage.length; at++) {
      const key = storage.key(at);
      if (key === null || !key.startsWith(PREFIX)) continue;
      const text = storage.getItem(key);
      if (text !== null) pairs.push([key, text]);
    }
  } catch {
    return [];
  }
  return pairs;
}

/** What another tab's write hands the app: the key and its text now, null
 *  where it was removed; or, for the whole store cleared, null and every
 *  pair (`localStorage.clear()`, from the browser's tools or an extension,
 *  names no key). */
export type Heard = { key: string; text: string | null } | { key: null; pairs: [string, string][] };

/** Another tab's writes under Tycho's prefix, heard (the `storage` event,
 *  which the browser fires in every other tab of the origin, never the
 *  one that wrote): each handed to `hear`. Added after the first frame;
 *  the returned function takes it away. */
export function keptListen(hear: (heard: Heard) => void): () => void {
  const listener = (event: StorageEvent) => {
    if (event.storageArea !== store()) return;
    if (event.key === null) {
      hear({ key: null, pairs: keptPairs() });
      return;
    }
    if (!event.key.startsWith(PREFIX)) return;
    hear({ key: event.key, text: event.newValue });
  };
  globalThis.addEventListener('storage', listener);
  return () => globalThis.removeEventListener('storage', listener);
}
