/**
 * The page's half of an export (`crate/src/workbench/exporting.rs` decides
 * when and what; `docs/DECISIONS.md`, "Scope", 2026-12-09): what only the
 * page can touch. The browser's own storage (the origin's private file
 * system), where DuckDB's worker writes the file the page makes here,
 * opening it by its path (Safari won't post a handle to a worker); a lock (`navigator.locks`) named for each file while this tab
 * writes or keeps it, so another tab's start leaves it alone; the save
 * dialog, opened on the press; the copy to the place picked, or the
 * download; the byte-order mark before a CSV, put on at the save; and the
 * browser's prompt on leaving while a file is written.
 *
 * The app calls these through `frameSink` (`state.ts`). Nothing here runs
 * as the module loads: the prerender imports it where there's no page.
 */

/** The storage's directory every tab's exports are written in. */
const DIR = 'tycho-export';

/** UTF-8's byte-order mark: what lets a spreadsheet on Windows read the
 *  CSV as UTF-8, put before it at the save, never in the `COPY`. */
const MARK = new Uint8Array([0xef, 0xbb, 0xbf]);

/** This tab's files' names start with it, so two tabs never write one. */
let tab = '';
let count = 0;

/** Each file this tab writes or keeps: its handle, the lock's release, its
 *  download's URL, and whether it's the copy kept for "Save again" (which
 *  the next export frees first) rather than one being written. */
const held = new Map<string, { handle: FileSystemFileHandle; release: () => void; unbusy: () => void; url: string | null; kept: boolean; as: string | null }>();

/** Who hears that this tab's exports changed the storage: the
 *  Connections section's count of what is kept (`web/src/trust.ts`). */
const changeListeners = new Set<() => void>();
export function onExportsChanged(listener: () => void): void {
  changeListeners.add(listener);
}
const changedStorage = (): void => {
  for (const listener of changeListeners) listener();
};

/** Whether a file is being written: the prompt on leaving. */
let writing = false;

const lockOf = (name: string): string => `${DIR}/${name}`;
/** A second lock, held from a file's make until it's saved or removed:
 *  while an export still writes or saves it. Every tab reads it
 *  (`navigator.locks.query`), so another tab's Connections section offers
 *  no Remove on a file under way (`exportKept`); a kept copy holds only
 *  its first lock. */
const busyOf = (name: string): string => `${lockOf(name)}#busy`;

/** Lock `name`, held until the function this resolves to is called. */
const hold = (name: string): Promise<() => void> =>
  new Promise((resolve, reject) => {
    navigator.locks.request(name, () => new Promise<void>((done) => resolve(done))).catch(reject);
  });

async function directory(): Promise<FileSystemDirectoryHandle> {
  const root = await navigator.storage.getDirectory();
  return root.getDirectoryHandle(DIR, { create: true });
}

/** The storage's room: its free bytes and the bytes this tab keeps (which
 *  the next export removes first). The crate reads it by these keys
 *  (`export::RoomAnswer`), held to it by the frame's fixture. */
export type Room = { free: number; kept: number };

/** The storage's room; null where the browser gives none (a private window
 *  of Firefox or Safari refuses the directory). */
export async function exportRoom(): Promise<Room | null> {
  try {
    if (!navigator.storage?.getDirectory) return null;
    await directory();
    const { quota = 0, usage = 0 } = await navigator.storage.estimate();
    let kept = 0;
    // A copy another tab's Connections section removed is gone, not the
    // storage: it counts nothing.
    for (const file of held.values())
      if (file.kept)
        kept += await file.handle.getFile().then(
          (stored) => stored.size,
          () => 0,
        );
    return { free: Math.max(0, quota - usage), kept };
  } catch {
    return null;
  }
}

type Picker = (options: { suggestedName: string; types?: { description: string; accept: Record<string, string[]> }[] }) => Promise<FileSystemFileHandle>;

const picker = (): Picker | undefined => (globalThis as { showSaveFilePicker?: Picker }).showSaveFilePicker;

/** The formats a view is saved in, in the order Share lists them. */
export const EXPORT_FORMATS = ['csv', 'xlsx', 'parquet', 'jsonl'] as const;
export type ExportFormat = (typeof EXPORT_FORMATS)[number];

/** Each format as the save dialog offers it. */
const PICKED: Record<ExportFormat, { description: string; accept: Record<string, string[]> }> = {
  csv: { description: 'CSV', accept: { 'text/csv': ['.csv'] } },
  xlsx: { description: 'XLSX', accept: { 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet': ['.xlsx'] } },
  parquet: { description: 'Parquet', accept: { 'application/vnd.apache.parquet': ['.parquet'] } },
  jsonl: { description: 'JSONL', accept: { 'application/jsonl': ['.jsonl'] } },
};

/** Whether the browser has a save dialog (Chrome, Edge). */
export const exportPickable = (): boolean => typeof picker() === 'function';

/** The save dialog, `name` filled in: the place picked, null for a cancel,
 *  or `'refused'` where the browser wouldn't open it (no press it still
 *  counts, an agent's command), for the download instead. Called within
 *  the few seconds the browser counts a press for. */
export async function exportPick(name: string, format: ExportFormat): Promise<FileSystemFileHandle | null | 'refused'> {
  const pick = picker();
  if (!pick) return 'refused';
  const types = [PICKED[format]];
  try {
    return await pick({ suggestedName: name, types });
  } catch (error) {
    // A cancel is an `AbortError`; anything else is the browser's refusal.
    return (error as DOMException)?.name === 'AbortError' ? null : 'refused';
  }
}

/** A new file in the storage for DuckDB to write, held under this tab's
 *  lock until `exportRemove`: its name, and its path from the storage's
 *  root, which the engine opens it by (`registerFile`'s `storage`). */
export async function exportMake(format: ExportFormat): Promise<{ name: string; path: string }> {
  if (!tab) tab = Math.random().toString(36).slice(2, 10);
  count += 1;
  const name = `${tab}-${count}.${format}`;
  const release = await hold(lockOf(name));
  const unbusy = await hold(busyOf(name)).catch((error: unknown) => {
    release();
    throw error;
  });
  try {
    const handle = await (await directory()).getFileHandle(name, { create: true });
    held.set(name, { handle, release, unbusy, url: null, kept: false, as: null });
    changedStorage();
    return { name, path: `${DIR}/${name}` };
  } catch (error) {
    unbusy();
    release();
    throw error;
  }
}

/** The bytes written to `name` so far, read through the page's own handle
 *  while DuckDB's worker writes it. */
export async function exportSize(name: string): Promise<number> {
  const file = held.get(name);
  if (!file) return 0;
  return (await file.handle.getFile()).size;
}

/** Stored file `name`, saved: copied to `picked` through a stream, then
 *  removed; or, with nothing picked, downloaded as `as`, and kept for
 *  "Save again". A CSV gets the mark first. Its size as saved. */
export async function exportSave(name: string, picked: FileSystemFileHandle | null, as: string, mark: boolean): Promise<number> {
  const file = held.get(name);
  if (!file) throw new Error('the stored file is gone');
  const stored = await file.handle.getFile();
  const size = stored.size + (mark ? MARK.length : 0);
  if (picked) {
    const writable = await picked.createWritable();
    try {
      if (mark) await writable.write(MARK);
      // `pipeTo` closes the writable once the file is through.
      await stored.stream().pipeTo(writable);
    } catch (error) {
      await writable.abort().catch(() => {});
      throw error;
    }
    await exportRemove(name);
    return size;
  }
  file.kept = true;
  file.as = as;
  download(name, new Blob(mark ? [MARK, stored] : [stored]), as);
  // Saved: a kept copy now, no longer under way.
  file.unbusy();
  changedStorage();
  return size;
}

/** A file built in DuckDB's memory (a window with no storage), saved:
 *  downloaded as `as`, a CSV with the mark first. Its size as saved. */
export function exportSaveBytes(bytes: Uint8Array, as: string, mark: boolean): number {
  download(null, new Blob(mark ? [MARK, bytes as BlobPart] : [bytes as BlobPart]), as);
  return bytes.length + (mark ? MARK.length : 0);
}

/** "Save again": stored file `name`, downloaded once more; false where
 *  it's gone (another tab's Connections section removed it), which the app
 *  says as a copy no longer kept. */
export async function exportSaveAgain(name: string, as: string, mark: boolean): Promise<boolean> {
  const file = held.get(name);
  if (!file) return false;
  let stored: File;
  try {
    stored = await file.handle.getFile();
  } catch (error) {
    if ((error as DOMException)?.name === 'NotFoundError') return false;
    throw error;
  }
  download(name, new Blob(mark ? [MARK, stored] : [stored]), as);
  return true;
}

/** A download of `blob` as `as`, by itself; its URL kept while the stored
 *  file `name` is (a page can't tell when a download ends). */
function download(name: string | null, blob: Blob, as: string): void {
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = as;
  link.style.display = 'none';
  document.body.append(link);
  link.click();
  link.remove();
  const file = name === null ? undefined : held.get(name);
  if (file) {
    if (file.url) URL.revokeObjectURL(file.url);
    file.url = url;
  } else {
    // Bytes from memory: the blob holds them; let it go once the browser
    // has surely taken them.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
}

/** Stored file `name` removed and its lock let go: after a Stop, a
 *  failure, the copy to a picked file, or when a kept copy goes. A file
 *  DuckDB's worker still holds open (a worker stopping as its engine is
 *  stopped lets go a moment later) is tried again for a few seconds. */
export async function exportRemove(name: string): Promise<void> {
  const file = held.get(name);
  held.delete(name);
  if (file?.url) URL.revokeObjectURL(file.url);
  try {
    const dir = await directory();
    for (let tries = 0; ; tries++) {
      try {
        await dir.removeEntry(name);
        return;
      } catch (error) {
        // Gone already: nothing to remove.
        if ((error as DOMException)?.name === 'NotFoundError' || tries === 20) return;
        await new Promise((resolve) => setTimeout(resolve, 250));
      }
    }
  } catch {
    // No storage: nothing to remove.
  } finally {
    file?.unbusy();
    file?.release();
    changedStorage();
  }
}

/** A file in the storage's export directory, as the Connections section
 *  lists it (`web/src/trust.ts`, the crate's `trust::Kept`): its name in
 *  the directory (`file`, what a Remove names); the name this tab saved it
 *  as, null for one being written or another tab's; its size from its own
 *  file, never the storage's estimate (exact in Chromium alone), null
 *  where it can't be read (a file another tab's DuckDB holds open);
 *  whether it's this tab's; and whether an export still writes or saves
 *  it: its busy lock held, by any tab (`busyOf`), or its size unreadable. */
export interface Kept {
  file: string;
  name: string | null;
  size: number | null;
  mine: boolean;
  busy: boolean;
}

/** Every file in the export directory, another tab's too; null where the
 *  browser gives no storage. */
export async function exportKept(): Promise<Kept[] | null> {
  if (!navigator.storage?.getDirectory) return null;
  let dir: FileSystemDirectoryHandle;
  try {
    dir = await directory();
  } catch {
    return null;
  }
  const kept: Kept[] = [];
  // Every tab's locks: a file whose busy lock is held is under way.
  let busy = new Set<string>();
  try {
    busy = new Set(((await navigator.locks?.query?.())?.held ?? []).map((lock) => lock.name ?? ''));
  } catch {
    // No locks to read: only an unreadable size says a file is under way.
  }
  try {
    for await (const [file, handle] of (dir as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
      if (handle.kind !== 'file') continue;
      const mine = held.get(file);
      let size: number | null = null;
      try {
        size = (await (handle as FileSystemFileHandle).getFile()).size;
      } catch {
        size = null;
      }
      kept.push({ file, name: mine?.kept ? mine.as : null, size, mine: !!mine, busy: busy.has(busyOf(file)) || size === null || (!!mine && !mine.kept) });
    }
  } catch {
    return null;
  }
  return kept;
}

/** A file is being written, or none is: the prompt on leaving. */
export function exportWriting(on: boolean): void {
  writing = on;
}

/** Whether leaving would prompt: an export still writes (a stopped one
 *  until DuckDB answers its stop). */
export const leavingPrompts = (): boolean => writing;

/** What the page does for exports from its start: the browser's prompt on
 *  leaving mid-write, and the files an earlier visit left in the storage
 *  removed, each only if no other tab holds its lock. */
export function bindExports(): void {
  addEventListener('beforeunload', (event) => {
    if (!writing) return;
    event.preventDefault();
    // Older browsers ask for it set.
    event.returnValue = '';
  });
  void sweep();
}

async function sweep(): Promise<void> {
  if (!navigator.storage?.getDirectory || !navigator.locks) return;
  let dir: FileSystemDirectoryHandle;
  try {
    dir = await directory();
  } catch {
    return;
  }
  const names: string[] = [];
  for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) names.push(name);
  for (const name of names) {
    if (held.has(name)) continue;
    await navigator.locks.request(lockOf(name), { ifAvailable: true }, async (lock) => {
      if (lock) await dir.removeEntry(name).catch(() => {});
    });
  }
  changedStorage();
}
