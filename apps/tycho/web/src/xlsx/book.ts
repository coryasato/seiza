/**
 * A workbook opened, or written, in a worker of its own by Tycho's module
 * (`apps/tycho/xlsx/`): the page's half, a chunk of its own imported at the
 * first workbook (`main.ts`), never before the first frame. Rust holds what
 * `openWorkbook` answers (`crate/src/xlsx.rs`, `Book`) and reads a sheet
 * through it, and what `openWriter` does (`crate/src/export/xlsx.rs`,
 * `Writer`).
 *
 * - **The page fetches the module and hands it over,** compiled, once: a
 *   fetch in the worker wouldn't be in the page's timeline, so the Connections
 *   section couldn't count it. A fetch that failed is forgotten, and made again
 *   at the next workbook.
 * - **Whether it is in is told as it changes** (`trust.ts`, `reportXlsx`):
 *   the Connections section says XLSX support isn't loaded until it is, with
 *   the press that fetches it ahead (`fetchReader`).
 * - **Nothing here says why in words:** a workbook that isn't opened rejects
 *   with one word of `crate/src/xlsx.rs`' `Refused` as its message.
 */

// Built by `just tycho wasm`: the module's glue, put in the worker as text.
import glue from '../../pkg/xlsx/tycho_xlsx.js?raw';
import wasmUrl from '../../pkg/xlsx/tycho_xlsx_bg.wasm?url';
import { reportXlsx } from '../trust.ts';
import { XLSX_WORKER_POLICY } from './names.ts';
import { WORKER } from './worker.ts';
import { WRITER, type Written } from './writer.ts';

/** A sheet, as the module lists it. */
export interface Sheet {
  name: string;
  hidden: boolean;
  chart: boolean;
  cells: boolean;
}

/** What the module says as a sheet is read, and the worker of its end. */
export type Said =
  | { header: number | null; names: string[]; above: number; firstAbove: string; heads: [number, string][] }
  | { end: Totals }
  | { csv: Uint8Array; rows: number; kinds: string[]; found: string[]; longest: number; share: number }
  | { done: true }
  | { failed: string };

/** What a sheet read to its end came to (`apps/tycho/xlsx/src/sheet.rs`, `Totals`). */
export interface Totals {
  last: number;
  blank: number;
  columns: { kinds: [string, number][]; samples: [string, string, string][]; merged: number; uncomputed: number }[];
  scanned: boolean;
  hiddenRows: number;
  hiddenColumns: string[];
}

/** How the visitor reads a sheet: the row that names its columns (from 1), 0
 *  for none, -1 for the one found; and columns read as text, numbers, or dates. */
export interface How {
  header: number;
  columns: [string, 'text' | 'numbers' | 'dates'][];
}

/** A workbook open in its worker, as Rust holds it. */
export interface Book {
  sheets: Sheet[];
  /** The sheet it opens at, by its place. */
  first: number;
  /** Reads `sheet` as `how` says, `heard` told what it is, each piece, then its end. */
  read(sheet: string, how: How, heard: (said: Said) => void): void;
  /** `bytes` handed over are DuckDB's now. */
  took(bytes: number): void;
  /** The load has nothing left to go on: a piece more, whatever is out. */
  more(): void;
  /** Ends the worker; nothing is told of it after. */
  end(): void;
}

let module: Promise<WebAssembly.Module> | null = null;

/** The module, fetched and compiled at the first call that needs it. */
function reader(): Promise<WebAssembly.Module> {
  if (!module) {
    reportXlsx('loading');
    const fetched = fetch(wasmUrl).then((answer) => {
      if (!answer.ok) throw new Error(`${answer.status}`);
      return WebAssembly.compileStreaming(answer);
    });
    // The Connections section says which (`trust.ts`).
    fetched.then(
      () => reportXlsx('in'),
      () => {
        if (module === fetched) module = null;
        reportXlsx('failed');
      },
    );
    module = fetched;
  }
  return module;
}

/** Fetches the module ahead of a workbook: the Connections section's press
 *  ("Load it"). */
export const fetchReader = (): Promise<unknown> => reader();

interface TrustedTypes {
  createPolicy(name: string, rules: { createScriptURL(input: string): string }): { createScriptURL(input: string): unknown };
}

/** The page's policy, made once: a chunk imported again (after a failure) is
 *  another instance of this module, and a name can't be used twice. */
const SLOT = Symbol.for(XLSX_WORKER_POLICY);
type Slot = { made: Set<string>; trust(input: string): unknown };

function trusted(url: string): string {
  const types = (globalThis as { trustedTypes?: TrustedTypes }).trustedTypes;
  if (!types) return url;
  const page = globalThis as unknown as Record<symbol, Slot | undefined>;
  let slot = page[SLOT];
  if (!slot) {
    const made = new Set<string>();
    const policy = types.createPolicy(XLSX_WORKER_POLICY, {
      createScriptURL: (input) => {
        if (!made.delete(input)) throw new TypeError(`${XLSX_WORKER_POLICY} passes only the worker address made here`);
        return input;
      },
    });
    slot = { made, trust: (input) => policy.createScriptURL(input) };
    Object.defineProperty(page, SLOT, { value: slot });
  }
  slot.made.add(url);
  return slot.trust(url) as string;
}

function startWorker(source: string): Worker {
  const url = URL.createObjectURL(new Blob([glue, '\n', source], { type: 'text/javascript' }));
  try {
    return new Worker(trusted(url), { name: 'xlsx' });
  } finally {
    // Its load has begun: every browser keeps the bytes for it.
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }
}

type FromWorker = Said | { sheets: Sheet[]; first: number } | { refused: string } | { gone: string };

/** Opens `file`: its sheets, or a rejection with why, in one word. `signal`,
 *  aborted, ends it whenever it lands. */
export async function openWorkbook(file: File, signal?: AbortSignal): Promise<Book> {
  const wasm = await reader().catch(() => {
    throw new Error('unfetched');
  });
  signal?.throwIfAborted();
  const worker = startWorker(WORKER);
  const room = typeof SharedArrayBuffer === 'undefined' ? null : new Int32Array(new SharedArrayBuffer(8));
  let heard: ((said: Said) => void) | null = null;
  const end = () => {
    heard = null;
    worker.terminate();
  };
  return new Promise<Book>((resolve, reject) => {
    const refuse = (why: string) => {
      end();
      reject(new Error(why));
    };
    signal?.addEventListener('abort', () => refuse('gone'), { once: true });
    // The worker's end under a read is that sheet's end; before one, the
    // open's. A promise settled takes no second answer.
    const gone = () => {
      const tell = heard;
      refuse('gone');
      tell?.({ failed: 'gone' });
    };
    worker.onerror = (event) => {
      event.preventDefault();
      gone();
    };
    worker.onmessageerror = gone;
    worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
      if ('gone' in data) return gone();
      if ('refused' in data) return refuse(data.refused);
      if (!('sheets' in data)) return heard?.(data);
      resolve({
        sheets: data.sheets,
        first: data.first,
        read(sheet, how, told) {
          heard = told;
          worker.postMessage({ read: sheet, header: how.header, columns: how.columns });
        },
        took(bytes) {
          if (!room) return;
          Atomics.sub(room, 0, bytes);
          Atomics.notify(room, 0);
        },
        more() {
          if (!room) return;
          Atomics.store(room, 1, 1);
          Atomics.notify(room, 0);
        },
        end,
      });
    };
    worker.postMessage({ wasm, file, room });
  });
}

/** What a workbook is written of. */
export interface Writing {
  /** Its rows' batches (`engine/stream.ts`, `Streamed`). */
  rows: MessagePort;
  /** The file of the browser's storage it goes to, by its path from the
   *  root; null to hold its bytes. */
  path: string | null;
  names: string[];
  /** A letter a column (`apps/tycho/xlsx/src/writer.rs`, `Kind`). */
  kinds: string;
  /** The sheet's XML may pass 4 GiB. */
  large: boolean;
  /** Written for its size alone. */
  sizes: boolean;
}

/** A workbook being written, as Rust holds it. */
export interface Writer {
  /** What it came to, once its last row is in and its file closed; or why it
   *  ended before, in words. */
  done: Promise<Written>;
  /** Ends its worker, its file let go, whatever it has written. */
  end(): void;
}

/** A writer ready for its first batch: rejects as `unfetched` where the
 *  module didn't come, else with why in words. `signal`, aborted, ends it
 *  whenever it lands. */
export async function openWriter(writing: Writing, signal?: AbortSignal): Promise<Writer> {
  const wasm = await reader().catch(() => {
    throw new Error('unfetched');
  });
  signal?.throwIfAborted();
  const worker = startWorker(WRITER);
  return new Promise<Writer>((resolve, reject) => {
    let written: (done: Written) => void = () => {};
    let failed: (why: Error) => void = () => {};
    const done = new Promise<Written>((resolve, reject) => {
      written = resolve;
      failed = reject;
    });
    done.catch(() => {}); // Rust's to hear, which may have let it go.
    // A promise settled takes no second answer, so an end after `done` is
    // the worker's alone.
    const fail = (why: string) => {
      worker.terminate();
      reject(new Error(why));
      failed(new Error(why));
    };
    signal?.addEventListener('abort', () => fail('it was stopped'), { once: true });
    worker.onerror = (event) => {
      event.preventDefault();
      fail('what writes an XLSX file stopped');
    };
    worker.onmessageerror = () => fail('what writes an XLSX file stopped');
    worker.onmessage = ({ data }: MessageEvent<{ ready: true } | { done: Written } | { failed: string }>) => {
      if ('failed' in data) fail(data.failed);
      else if ('done' in data) {
        worker.terminate();
        written(data.done);
      } else resolve({ done, end: () => fail('it was stopped') });
    };
    worker.postMessage({ wasm, ...writing }, [writing.rows]);
  });
}
