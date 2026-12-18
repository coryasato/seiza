/**
 * A file's open past 2 GiB of DuckDB's heap, kept whole: the cure for a
 * fault of DuckDB-Wasm 1.32.0's (the engine's `CLAUDE.md`, the gotcha
 * "Once the heap has passed 2 GiB, a file can open as 0 bytes"), as a
 * plugin of the engine's (`@seiza/duckdb`'s `EnginePlugin`): a fragment
 * that patches and guards the runtime's `openFile` in the worker, and the
 * page's check that it is in place before the engine is ready. Tycho's,
 * since only a host that holds gigabytes reaches the fault. `just tycho
 * heap` shows it, with its two controls (`perf/heap.ts`).
 */

import type { EnginePlugin, PluginWorker } from '@seiza/duckdb/bridge';

/** The message `checkOpens` sends the worker, with a port for the answer;
 *  the fragment keeps it from DuckDB. */
const OPEN_CHECK_MESSAGE = '__duckdbOpenCheck';

/**
 * A worker name that leaves part of `OPEN_FILE_SOURCE` out, for a check
 * that shows what it does (`perf/heap.ts`, which spells it itself): `without-wrapper`
 * leaves `openFile` as DuckDB-Wasm ships it, `without-patch` keeps the
 * guard alone. The page never names the worker.
 */
export const WITHOUT_PREFIX = 'seiza-duckdb:';

/** The property the wrapper sets on DuckDB-Wasm's runtime once it's
 *  installed: `patch`, or `guard` under `without-patch`; absent without
 *  the wrapper. A check reads it to know its control took effect, and the
 *  wrapper to install once. */
export const OPEN_FILE_MARK = '__seizaOpenFile';

/**
 * The worker's side of a file's open past 2 GiB of heap, run before DuckDB's
 * script. DuckDB-Wasm 1.32.0's runtime (`DUCKDB_RUNTIME.openFile`, which
 * DuckDB calls to open any registered file) mallocs 24 bytes and writes the
 * file's size, a data pointer, and a time into them as
 * `mod.HEAPF64[(ptr >> 3) + i]`: a signed shift, so for a pointer at or past
 * 2^31 the index is negative and the write does nothing. DuckDB then reads a
 * size nobody wrote, 0: a Parquet read fails ("file size: 0") and a
 * `CREATE TABLE … AS` over a CSV stores no rows and says nothing. A wasm
 * heap never shrinks, so once a build has taken it past 2 GiB, every open
 * after is a coin toss (the engine's `docs/DECISIONS.md`, "Engine and
 * bridge", 2026-12-04; fixed upstream on DuckDB-Wasm's main, in no release
 * yet: the plugin goes at the bump that carries it).
 *
 * - **The patch:** for the length of each `openFile` call, `mod.HEAPF64` is
 *   a view whose write at a negative index lands where it was meant (the
 *   index plus 2^29, the shift taken unsigned). It follows the heap if the
 *   call grows it (Emscripten assigns `Module.HEAPF64` anew), and the
 *   module's own array is put back after.
 * - **The guard:** after every open, each value the call wrote is read back
 *   where DuckDB reads it (the pointer taken unsigned). If one differs, the
 *   open fails as the runtime's own failures do (`duckdb_web_fail_with`,
 *   then a null answer), so a query fails loudly, never reads an empty file.
 * - **The self-check:** the page asks once DuckDB is open (`checkOpens`,
 *   the plugin's `inPlace`); the answer is the reason the wrapper isn't in place
 *   (no runtime published, no `openFile` on it, no module seen, a `HEAPF64`
 *   it can't swap), and the engine fails to load with it rather than run
 *   unguarded. The module is taken from `testPlatformFeature`, which DuckDB
 *   calls as it opens.
 */
const OPEN_FILE_SOURCE = `{
const without = self.name.startsWith(${JSON.stringify(WITHOUT_PREFIX)}) ? self.name.slice(${WITHOUT_PREFIX.length}) : '';
let runtime = null;
let module = null;
let installFailed = null;
const SHIFT = 2 ** 29;
const MARK = ${JSON.stringify(OPEN_FILE_MARK)};
const unsigned = (index) => (index < 0 ? index + SHIFT : index);
const swapHeap = (mod, onWrite) => {
  let heap = mod.HEAPF64;
  const view = () =>
    new Proxy(heap, {
      set(_, key, value) {
        const index = typeof key === 'string' ? Number(key) : NaN;
        if (!Number.isInteger(index)) return Reflect.set(heap, key, value);
        onWrite(index, value);
        heap[without === 'without-patch' ? index : unsigned(index)] = value;
        return true;
      },
      get(_, key) {
        const value = Reflect.get(heap, key);
        return typeof value === 'function' ? value.bind(heap) : value;
      },
    });
  let current = view();
  Object.defineProperty(mod, 'HEAPF64', {
    configurable: true,
    enumerable: true,
    get: () => current,
    set(next) {
      heap = next;
      current = view();
    },
  });
  return () => {
    Object.defineProperty(mod, 'HEAPF64', { configurable: true, enumerable: true, writable: true, value: heap });
    return heap;
  };
};
const install = (given) => {
  if (given && given[MARK]) return;
  const open = given && given.openFile;
  const feature = given && given.testPlatformFeature;
  if (typeof open !== 'function') throw new Error("DuckDB-Wasm's runtime has no openFile");
  if (typeof feature !== 'function') throw new Error("DuckDB-Wasm's runtime has no testPlatformFeature to find its module by");
  given.testPlatformFeature = function (mod, ...rest) {
    if (mod && typeof mod === 'object' && 'HEAPF64' in mod) module = mod;
    return feature.call(this, mod, ...rest);
  };
  given.openFile = function (mod, ...rest) {
    const writes = new Map();
    const restore = swapHeap(mod, (index, value) => writes.set(index, value));
    let answer;
    let heap;
    try {
      answer = open.call(this, mod, ...rest);
    } finally {
      heap = restore();
    }
    for (const [index, value] of writes) {
      if (Object.is(heap[unsigned(index)], value)) continue;
      mod.ccall('duckdb_web_fail_with', null, ['string'], ['its size was lost opening it past 2 GiB of DuckDB\\'s memory']);
      // Freed as the open would have been closed: its 24 bytes, and the
      // buffer its second value points to, if any.
      const data = writes.get((answer >> 3) + 1);
      if (data) mod._free(data);
      mod._free(answer);
      return 0;
    }
    return answer;
  };
  given[MARK] = without === 'without-patch' ? 'guard' : 'patch';
};
Object.defineProperty(self, 'DUCKDB_RUNTIME', {
  configurable: true,
  get: () => runtime,
  set(given) {
    runtime = given;
    if (without === 'without-wrapper') return;
    try {
      install(given);
    } catch (error) {
      installFailed = error.message;
    }
  },
});
const openCheck = () => {
  if (without === 'without-wrapper') return null;
  if (installFailed) return installFailed;
  if (!runtime) return "DuckDB-Wasm published no runtime";
  if (!module) return "DuckDB-Wasm's module wasn't seen";
  if (typeof module.ccall !== 'function') return "DuckDB-Wasm's module has no ccall";
  try {
    // Swapped, assigned as a heap's growth assigns it, and put back: no
    // write reaches the heap.
    const own = module.HEAPF64;
    const restore = swapHeap(module, () => {});
    const swapped = module.HEAPF64 !== own;
    module.HEAPF64 = own;
    const back = restore();
    if (!swapped || back !== own || module.HEAPF64 !== own) return "DuckDB-Wasm's HEAPF64 couldn't be swapped and put back";
  } catch (error) {
    return "DuckDB-Wasm's HEAPF64 couldn't be swapped: " + error.message;
  }
  return null;
};
self.addEventListener('message', (event) => {
  const port = event.data && event.data[${JSON.stringify(OPEN_CHECK_MESSAGE)}];
  if (!port) return;
  event.stopImmediatePropagation();
  port.postMessage(openCheck());
});
}
`;


/** How long `checkOpens` waits for the worker's answer. */
const OPEN_CHECK_MS = 10_000;

/** Asks the fragment whether it is in place; rejects with the reason if it
 *  isn't. Asked once DuckDB is open. `waits` holds the way to end the wait
 *  while it's pending (the worker gone: `ended`). */
function checkOpens(worker: PluginWorker, waits: Set<() => void>): Promise<void> {
  const { port1, port2 } = new MessageChannel();
  const answer = new Promise<void>((resolve, reject) => {
    const settle = (error: Error | null) => {
      clearTimeout(timer);
      port1.close();
      waits.delete(end);
      if (error) reject(error);
      else resolve();
    };
    const end = () => settle(new Error("DuckDB couldn't be made to open files safely: its worker stopped before it answered the check"));
    waits.add(end);
    // The worker answers at once, DuckDB being open; a fragment that never
    // ran never answers.
    const timer = setTimeout(() => settle(new Error("DuckDB couldn't be made to open files safely: its worker didn't answer the check")), OPEN_CHECK_MS);
    port1.onmessage = ({ data }: MessageEvent<string | null>) => settle(data === null ? null : new Error(`DuckDB couldn't be made to open files safely: ${data}`));
  });
  worker.postMessage({ [OPEN_CHECK_MESSAGE]: port2 }, [port2]);
  return answer;
}

/** The 0-byte open's cure as a plugin: the engine is never ready with the
 *  fragment not in place (`inPlace` rejects, and the load fails with its
 *  words). */
export const openFile: EnginePlugin = {
  name: 'open-file',
  fragment: OPEN_FILE_SOURCE,
  attach(worker) {
    const waits = new Set<() => void>();
    return {
      inPlace: () => checkOpens(worker, waits),
      ended() {
        for (const end of [...waits]) end();
      },
    };
  },
};

