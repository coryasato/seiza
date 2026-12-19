// Where a kept view could be stored, tried in each browser: `localStorage`,
// IndexedDB, and a file in the origin's private file system, on the release
// build's own page (cross-origin isolated, under the connection policy the
// preview sends). The measurement the kept views' store is decided from
// (`docs/DECISIONS.md`, "Scope"; the notes,
// `docs/research/tycho-kept-views.md` at the repo root). By hand. It judges
// nothing: it prints each trial, and the verdict is read from them.
//
// In Chromium, Firefox, and WebKit, each in three kinds of context: one of
// Playwright's own (kept in memory, gone with the context: the nearest
// thing to a private window that all three run), a profile on disk, and,
// in Firefox, a profile in permanent private browsing. And once more where
// a setting refuses storage (Firefox's `dom.storage.enabled` and
// `dom.indexedDB.enabled` off; Chromium's `--disable-local-storage` and
// `--disable-databases`).
//
// The trials, each store's alone:
// - `there`: whether the page has it at all, and its first write;
// - `timed`: a kept list of 4 KB, 400 KB, 1.6 MB, and 4 MB written and read
//   back, the median of 5 (the sizes: one file's ten views; ten files of a
//   hundred views at 400 bytes a view, and at 1.6 KB; and past them), the
//   private file's size from its own handle beside it, and the longest task
//   the page saw meanwhile, where the browser reports one;
// - `cold`: on a profile on disk, the first read of 400 KB after the browser
//   starts again, which is what the first screen's list waits for;
// - `quota`: `localStorage` written until it refuses, and what it throws;
//   the origin's estimate for the others (never filled);
// - `leaving`: a write started in `pagehide` and in `visibilitychange`, the
//   tab then navigated away, or closed, and what is there after;
// - `tabs`: two pages of one context: whether one hears the other's write
//   (`storage`, a `BroadcastChannel`), and whether a lock one holds is the
//   other's to see (`navigator.locks`);
// - `persist`: `navigator.storage.persisted()` and `persist()`, 3 s at most;
// - `requests`: every request the page made during the trials that leave
//   the page loaded (none is the answer wanted).
// Profiles on disk are temp directories, listed at the end and left there.
//
// Usage: node apps/tycho/perf/storage.ts [url] [--browsers chromium,firefox,webkit]
//        [--only there,timed,cold,quota,leaving,tabs,persist,refused]

import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const browsers = (flag('browsers') ?? 'chromium,firefox,webkit').split(',');
const only = flag('only')?.split(',') ?? null;
const runs = (name: string) => !only || only.includes(name);
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const TIMEOUT = 60_000;
const left: string[] = [];
const profile = (name: string) => {
  const dir = mkdtempSync(join(tmpdir(), `tycho-storage-${name}-`));
  left.push(dir);
  return dir;
};

/** What runs in the page: every trial's own code, so nothing here is a
 *  string the page would evaluate (the policy refuses one). */
const inPage = {
  /** Each store's first write and read, or what it threw. */
  there: async () => {
    const said = (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error));
    const out: Record<string, unknown> = { isolated: crossOriginIsolated, locks: 'locks' in navigator, channel: typeof BroadcastChannel === 'function' };
    try {
      localStorage.setItem('tycho-trial', 'x');
      out.local = localStorage.getItem('tycho-trial') === 'x' ? 'written and read' : 'written, read back wrong';
      localStorage.removeItem('tycho-trial');
    } catch (error) {
      out.local = said(error);
    }
    try {
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const open = indexedDB.open('tycho-trial', 1);
        open.onupgradeneeded = () => open.result.createObjectStore('kept');
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
        open.onblocked = () => reject(new Error('blocked'));
      });
      await new Promise<void>((resolve, reject) => {
        const tx = db.transaction('kept', 'readwrite');
        tx.objectStore('kept').put('x', 'trial');
        tx.oncomplete = () => resolve();
        tx.onerror = () => reject(tx.error);
        tx.onabort = () => reject(tx.error);
      });
      db.close();
      out.indexed = 'written';
    } catch (error) {
      out.indexed = said(error);
    }
    try {
      const root = await navigator.storage.getDirectory();
      const handle = await root.getFileHandle('tycho-trial.json', { create: true });
      out.fileWritable = typeof handle.createWritable === 'function';
      const writable = await handle.createWritable();
      await writable.write('x');
      await writable.close();
      out.file = (await handle.getFile()).size === 1 ? 'written and read' : 'written, read back wrong';
      await root.removeEntry('tycho-trial.json');
    } catch (error) {
      out.file = said(error);
    }
    try {
      const estimate = await navigator.storage.estimate();
      out.estimate = { usage: estimate.usage, quota: estimate.quota };
    } catch (error) {
      out.estimate = said(error);
    }
    return out;
  },

  /** `bytes` of a kept list written and read back in each store, `times`
   *  each: the medians in ms, and the longest task seen. */
  timed: async ([bytes, times]: [number, number]) => {
    const said = (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error));
    // Text as a kept list's is: JSON, ASCII for the most part.
    const unit = '{"v":1,"name":"by launch_date (year)","source":{"kind":"parquet","name":"gcat.parquet"},"filters":[{"column":"object_type","op":"=","value":"Payload"}]},';
    const text = unit.repeat(Math.ceil(bytes / unit.length)).slice(0, bytes);
    const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
    let longest = 0;
    let observer: PerformanceObserver | null = null;
    try {
      observer = new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) longest = Math.max(longest, entry.duration);
      });
      observer.observe({ type: 'longtask', buffered: false });
    } catch {
      observer = null;
    }
    const out: Record<string, unknown> = {};
    const time = async (run: () => Promise<void> | void) => {
      const started = performance.now();
      await run();
      return performance.now() - started;
    };
    try {
      const writes: number[] = [];
      const reads: number[] = [];
      for (let i = 0; i < times; i++) {
        // Twenty a sample: WebKit's and Firefox's clocks step a
        // millisecond, and one read is under it.
        writes.push(
          (await time(() => {
            for (let n = 0; n < 20; n++) localStorage.setItem('tycho-trial', n % 2 ? text : `${text}.`);
          })) / 20,
        );
        reads.push(
          (await time(() => {
            for (let n = 0; n < 20; n++) void localStorage.getItem('tycho-trial')?.length;
          })) / 20,
        );
      }
      localStorage.removeItem('tycho-trial');
      out.local = { write: median(writes), read: median(reads) };
    } catch (error) {
      out.local = said(error);
    }
    try {
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const open = indexedDB.open('tycho-trial', 1);
        open.onupgradeneeded = () => open.result.createObjectStore('kept');
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      const put = () =>
        new Promise<void>((resolve, reject) => {
          const tx = db.transaction('kept', 'readwrite');
          tx.objectStore('kept').put(text, 'trial');
          tx.oncomplete = () => resolve();
          tx.onerror = () => reject(tx.error);
          tx.onabort = () => reject(tx.error);
        });
      const get = () =>
        new Promise<void>((resolve, reject) => {
          const request = db.transaction('kept').objectStore('kept').get('trial');
          request.onsuccess = () => resolve();
          request.onerror = () => reject(request.error);
        });
      const writes: number[] = [];
      const reads: number[] = [];
      for (let i = 0; i < times; i++) {
        writes.push(await time(put));
        reads.push(await time(get));
      }
      db.close();
      out.indexed = { write: median(writes), read: median(reads) };
    } catch (error) {
      out.indexed = said(error);
    }
    try {
      const root = await navigator.storage.getDirectory();
      const handle = await root.getFileHandle('tycho-trial.json', { create: true });
      const writes: number[] = [];
      const reads: number[] = [];
      let size = 0;
      for (let i = 0; i < times; i++) {
        writes.push(
          await time(async () => {
            const writable = await handle.createWritable();
            await writable.write(text);
            await writable.close();
          }),
        );
        reads.push(
          await time(async () => {
            const file = await handle.getFile();
            size = file.size;
            await file.text();
          }),
        );
      }
      await root.removeEntry('tycho-trial.json');
      out.file = { write: median(writes), read: median(reads), size };
    } catch (error) {
      out.file = said(error);
    }
    observer?.disconnect();
    return { ...out, longest: observer ? longest : null };
  },

  /** A kept list left in each store, for a later visit's first read. */
  leave: async (bytes: number) => {
    const text = 'k'.repeat(bytes);
    const done: string[] = [];
    try {
      localStorage.setItem('tycho-cold', text);
      done.push('local');
    } catch {}
    try {
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const open = indexedDB.open('tycho-cold', 1);
        open.onupgradeneeded = () => open.result.createObjectStore('kept');
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      await new Promise<void>((resolve, reject) => {
        const tx = db.transaction('kept', 'readwrite');
        tx.objectStore('kept').put(text, 'list');
        tx.oncomplete = () => resolve();
        tx.onerror = () => reject(tx.error);
      });
      db.close();
      done.push('indexed');
    } catch {}
    try {
      const root = await navigator.storage.getDirectory();
      const writable = await (await root.getFileHandle('tycho-cold.json', { create: true })).createWritable();
      await writable.write(text);
      await writable.close();
      done.push('file');
    } catch {}
    return done;
  },

  /** The first read of what `leave` left, each store's ms and what it
   *  found; `store` names the one read first (a later one finds the
   *  browser's storage already awake). */
  cold: async (store: string) => {
    const said = (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error));
    const reads: Record<string, () => Promise<number | null>> = {
      local: async () => localStorage.getItem('tycho-cold')?.length ?? null,
      indexed: async () => {
        const db = await new Promise<IDBDatabase>((resolve, reject) => {
          const open = indexedDB.open('tycho-cold', 1);
          open.onupgradeneeded = () => open.result.createObjectStore('kept');
          open.onsuccess = () => resolve(open.result);
          open.onerror = () => reject(open.error);
        });
        const text = await new Promise<string | undefined>((resolve, reject) => {
          const request = db.transaction('kept').objectStore('kept').get('list');
          request.onsuccess = () => resolve(request.result as string | undefined);
          request.onerror = () => reject(request.error);
        });
        db.close();
        return text?.length ?? null;
      },
      file: async () => {
        const root = await navigator.storage.getDirectory();
        const handle = await root.getFileHandle('tycho-cold.json').catch(() => null);
        return handle ? (await (await handle.getFile()).text()).length : null;
      },
    };
    const started = performance.now();
    try {
      const found = await reads[store]!();
      return { store, ms: performance.now() - started, found };
    } catch (error) {
      return { store, ms: performance.now() - started, found: said(error) };
    }
  },

  /** `localStorage` written until it refuses. */
  quota: () => {
    try {
      void localStorage.length;
    } catch (error) {
      return { threw: String(error) };
    }
    if (!localStorage) return { threw: 'localStorage is null' };
    const block = 'q'.repeat(64 * 1024);
    let held = 0;
    let threw = 'never, in 64 MB';
    try {
      for (let i = 0; i < 1024; i++) {
        localStorage.setItem(`tycho-quota-${i}`, block);
        held += block.length;
      }
    } catch (error) {
      threw = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
    }
    // And what a refused write leaves of a key it was rewriting.
    let rewrite = 'not tried';
    try {
      localStorage.setItem('tycho-quota-0', block + block);
      rewrite = 'the larger value was taken';
    } catch {
      rewrite = localStorage.getItem('tycho-quota-0')?.length === block.length ? 'refused, the old value kept' : 'refused, the old value lost';
    }
    for (let i = 0; i < 1024; i++) localStorage.removeItem(`tycho-quota-${i}`);
    return { characters: held, threw, rewrite };
  },

  /** A write to each store as the tab is hidden and as it is left. */
  armLeaving: () => {
    const write = (when: string) => {
      const at = String(Date.now());
      try {
        localStorage.setItem(`tycho-left-${when}`, at);
      } catch {}
      try {
        const open = indexedDB.open('tycho-left', 1);
        open.onupgradeneeded = () => open.result.createObjectStore('kept');
        open.onsuccess = () => {
          open.result.transaction('kept', 'readwrite').objectStore('kept').put(at, when);
        };
      } catch {}
      void (async () => {
        try {
          const root = await navigator.storage.getDirectory();
          const writable = await (await root.getFileHandle(`tycho-left-${when}.txt`, { create: true })).createWritable();
          await writable.write(at);
          await writable.close();
        } catch {}
      })();
    };
    addEventListener('pagehide', () => write('pagehide'));
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'hidden') write('hidden');
    });
  },
  leftBehind: async () => {
    const out: Record<string, boolean | string> = {};
    for (const when of ['pagehide', 'hidden']) {
      try {
        out[`local/${when}`] = localStorage.getItem(`tycho-left-${when}`) !== null;
        localStorage.removeItem(`tycho-left-${when}`);
      } catch (error) {
        out[`local/${when}`] = String(error);
      }
      try {
        const db = await new Promise<IDBDatabase>((resolve, reject) => {
          const open = indexedDB.open('tycho-left', 1);
          open.onupgradeneeded = () => open.result.createObjectStore('kept');
          open.onsuccess = () => resolve(open.result);
          open.onerror = () => reject(open.error);
        });
        out[`indexed/${when}`] = await new Promise<boolean>((resolve, reject) => {
          const tx = db.transaction('kept', 'readwrite');
          const request = tx.objectStore('kept').get(when);
          request.onsuccess = () => {
            tx.objectStore('kept').delete(when);
            resolve(request.result !== undefined);
          };
          request.onerror = () => reject(request.error);
        });
        db.close();
      } catch (error) {
        out[`indexed/${when}`] = String(error);
      }
      try {
        const root = await navigator.storage.getDirectory();
        const handle = await root.getFileHandle(`tycho-left-${when}.txt`).catch(() => null);
        out[`file/${when}`] = handle ? (await handle.getFile()).size > 0 : false;
        if (handle) await root.removeEntry(`tycho-left-${when}.txt`);
      } catch (error) {
        out[`file/${when}`] = String(error);
      }
    }
    return out;
  },

  /** The second tab: hears a `storage` event and a channel's message. */
  listen: () => {
    const heard = { storage: null as number | null, channel: null as number | null };
    (globalThis as { __heard?: typeof heard }).__heard = heard;
    addEventListener('storage', (event) => {
      if (event.key === 'tycho-tabs') heard.storage = Date.now() - Number(event.newValue);
    });
    try {
      new BroadcastChannel('tycho-tabs').onmessage = (event) => {
        heard.channel = Date.now() - Number(event.data);
      };
    } catch {}
  },
  tell: async () => {
    const at = String(Date.now());
    try {
      localStorage.setItem('tycho-tabs', at);
    } catch {}
    try {
      new BroadcastChannel('tycho-tabs').postMessage(at);
    } catch {}
    // A lock held for two seconds, for the other tab to ask after.
    if ('locks' in navigator) void navigator.locks.request('tycho-kept', () => new Promise((resolve) => setTimeout(resolve, 2000))); // wait: fixed, the lock is held while the other tab asks
  },
  heard: async () => {
    const heard = (globalThis as { __heard?: { storage: number | null; channel: number | null } }).__heard!;
    let lock: string;
    try {
      lock = 'locks' in navigator ? await navigator.locks.request('tycho-kept', { ifAvailable: true }, async (held) => (held ? 'free: the other tab holds none' : "held by the other tab: this one isn't given it")) : 'no navigator.locks';
    } catch (error) {
      lock = String(error);
    }
    try {
      localStorage.removeItem('tycho-tabs');
    } catch {}
    return { ...heard, lock };
  },

  persist: async () => {
    const said = (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error));
    const within = <T>(promise: Promise<T>): Promise<T | string> =>
      Promise.race([promise, new Promise<string>((resolve) => setTimeout(() => resolve('no answer in 3 s (a prompt?)'), 3000))]); // wait: deadline
    try {
      const before = await within(navigator.storage.persisted());
      const asked = await within(navigator.storage.persist());
      const after = await within(navigator.storage.persisted());
      return { before, asked, after };
    } catch (error) {
      return { error: said(error) };
    }
  },
};

const show = (value: unknown): string =>
  JSON.stringify(value, (_key, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toFixed(2)) : v))
    .replaceAll('"', '')
    .replaceAll(',', ', ');

async function ready(context: BrowserContext, requests: string[], errors: string[]): Promise<Page> {
  const page = await context.newPage();
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text().slice(0, 160));
  });
  page.on('pageerror', (error) => errors.push(`page error: ${error.message.slice(0, 160)}`));
  const response = await page.goto(url.href);
  await page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
  // The page at rest before a trial counts its requests: DuckDB locked.
  await page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: TIMEOUT });
  if (!requests.length) console.log(`    the page: policy ${response?.headers()['content-security-policy'] ? 'sent' : 'NOT sent'}, ${show(await page.evaluate(() => ({ isolated: crossOriginIsolated })))}`);
  return page;
}

async function trials(name: string, kind: string, open: () => Promise<BrowserContext>, onDisk: boolean): Promise<void> {
  console.log(`\n== ${name}, ${kind}`);
  const requests: string[] = [];
  const errors: string[] = [];
  let context = await open();
  try {
    let page = await ready(context, requests, errors);
    // Heard only until the trials that load the page again.
    const hear = (request: { url(): string }) => requests.push(request.url());
    page.on('request', hear);
    if (runs('there')) console.log(`  there:    ${show(await page.evaluate(inPage.there))}`);
    if (runs('timed')) {
      for (const bytes of [4_000, 400_000, 1_600_000, 4_000_000]) {
        console.log(`  timed ${String(bytes / 1000).padStart(5)} kB: ${show(await page.evaluate(inPage.timed, [bytes, 5] as [number, number]))}`);
      }
    }
    if (runs('quota')) console.log(`  quota:    ${show(await page.evaluate(inPage.quota))}`);
    if (runs('persist')) console.log(`  persist:  ${show(await page.evaluate(inPage.persist))}`);
    page.off('request', hear);
    console.log(`  requests during the trials above: ${requests.length}${requests.length ? ` (${requests.slice(0, 4).join(', ')})` : ''}`);
    if (runs('leaving')) {
      for (const how of ['navigated away', 'closed'] as const) {
        await page.evaluate(inPage.armLeaving);
        if (how === 'navigated away') {
          await page.goto('about:blank');
          await page.goto(url.href);
        } else {
          await page.close({ runBeforeUnload: true });
          page = await ready(context, requests, errors);
        }
        await page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
        console.log(`  leaving, ${how}: ${show(await page.evaluate(inPage.leftBehind))}`);
      }
    }
    if (runs('tabs')) {
      const second = await ready(context, requests, errors);
      await second.evaluate(inPage.listen);
      await page.evaluate(inPage.tell);
      // What the second tab hears arrives as an event: polled for a second.
      await second.waitForFunction(() => (globalThis as { __heard?: { storage: number | null } }).__heard!.storage !== null, null, { timeout: 1000 }).catch(() => null);
      console.log(`  tabs:     ${show(await second.evaluate(inPage.heard))} (ms after the write)`);
      await second.close();
    }
    if (runs('cold') && onDisk) {
      const leftThere = await page.evaluate(inPage.leave, 400_000);
      for (const store of leftThere) {
        await context.close();
        context = await open();
        page = await ready(context, requests, errors);
        console.log(`  cold:     ${show(await page.evaluate(inPage.cold, store))} (the first read after the browser starts again, 400 kB)`);
      }
    } else if (runs('cold')) {
      console.log('  cold:     not run (nothing outlives this context)');
    }
    if (errors.length) console.log(`  console errors: ${[...new Set(errors)].join(' | ')}`);
  } catch (error) {
    console.log(`  stopped: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
    if (errors.length) console.log(`  console errors: ${[...new Set(errors)].join(' | ')}`);
  } finally {
    await context.close().catch(() => {});
  }
}

const viewport = { width: 1440, height: 900 };
for (const name of browsers) {
  const type = TYPES[name];
  if (!type) throw new Error(`no browser "${name}"`);
  const browser = await type.launch();
  await trials(name, "Playwright's own context (in memory)", () => browser.newContext({ viewport }), false);
  await browser.close();
  const dir = profile(name);
  await trials(name, 'a profile on disk', () => type.launchPersistentContext(dir, { viewport }), true);
  if (name === 'firefox') {
    const privateDir = profile('firefox-private');
    await trials(name, 'permanent private browsing', () => type.launchPersistentContext(privateDir, { viewport, firefoxUserPrefs: { 'browser.privatebrowsing.autostart': true } }), true);
  }
  if (runs('refused') && name === 'firefox') {
    const refusedDir = profile('firefox-refused');
    await trials(name, 'storage off by its settings (dom.storage.enabled, dom.indexedDB.enabled)', () => type.launchPersistentContext(refusedDir, { viewport, firefoxUserPrefs: { 'dom.storage.enabled': false, 'dom.indexedDB.enabled': false } }), false);
  }
  if (runs('refused') && name === 'chromium') {
    const refusedDir = profile('chromium-refused');
    await trials(name, 'storage off by its flags (--disable-local-storage, --disable-databases)', () => type.launchPersistentContext(refusedDir, { viewport, args: ['--disable-local-storage', '--disable-databases'] }), false);
  }
}
console.log(`\nLeft on disk:\n  ${left.join('\n  ')}`);
