/**
 * The bare host's plugins: none of them does anything for DuckDB. They are
 * what the engine's checks drive the slot with (`createBridge`'s
 * `plugins`; `checks/engine.ts`, the `plugins`, `hold`, and `broken`
 * cases), one list a load, by the mode the page's URL names for that load:
 *
 * - `order`: `a` and `b`, each a fragment, an `attach`, an `inPlace` that
 *   asks its fragment through its port, and an `ended`; and `bare`, a name
 *   alone.
 * - `hold`: the same, `a`'s `inPlace` pending until the page releases it
 *   (`__duckdbHostPluginRelease`).
 * - `loader`: the loader rejects. `nolist`: it answers no list. `shape`:
 *   `b`'s fragment isn't a string. `twice`: two plugins named `a`.
 * - `throws`: `b`'s fragment throws. `parse`: it doesn't parse. `attach`:
 *   `b`'s `attach` throws. `unplaced`: `b`'s `inPlace` rejects.
 *
 * Each fragment writes what it saw, in order, to the worker's
 * `__hostPluginLog` (itself run, DuckDB's script imported, its own message
 * arrived, DuckDB's first message, its `inPlace` asked); the page's side
 * writes to the log the page publishes (`__duckdbHostPlugins`).
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';

export const PLUGIN_MODES = ['order', 'hold', 'loader', 'nolist', 'shape', 'twice', 'throws', 'parse', 'attach', 'unplaced'] as const;
export type PluginMode = (typeof PLUGIN_MODES)[number];

/** The key of the message an `attach` posts, with its plugin's name and a
 *  port; each fragment keeps its own from DuckDB. */
const MESSAGE = '__hostPlugin';

/** Plain JS, run in the worker. */
const fragment = (name: string) => `{
const log = (self.__hostPluginLog = self.__hostPluginLog || []);
log.push('fragment:${name}');
if (!self.__hostPluginImport) {
  // Once, by whichever fragment runs first: DuckDB's script noted as the
  // wrapper imports it.
  const real = self.importScripts;
  self.__hostPluginImport = true;
  self.importScripts = function (...scripts) {
    log.push('import');
    return real.apply(this, scripts);
  };
}
self.addEventListener('message', (event) => {
  const given = event.data && event.data[${JSON.stringify(MESSAGE)}];
  if (!given) {
    if (!self.__hostPluginHeardDuckdb) log.push('message:duckdb');
    self.__hostPluginHeardDuckdb = true;
    return;
  }
  if (given.name !== ${JSON.stringify(name)}) return;
  event.stopImmediatePropagation();
  log.push('message:${name}');
  given.port.onmessage = () => {
    log.push('asked:${name}');
    given.port.postMessage(true);
  };
});
}
`;

type Global = { __duckdbHostPluginRelease?: () => void };

function plugin(name: string, log: string[], held?: Promise<void>): EnginePlugin {
  return {
    name,
    fragment: fragment(name),
    attach(worker) {
      log.push(`attach:${name}`);
      const { port1, port2 } = new MessageChannel();
      worker.postMessage({ [MESSAGE]: { name, port: port2 } }, [port2]);
      return {
        async inPlace() {
          log.push(`inPlace:${name}`);
          await held;
          await new Promise<void>((resolve) => {
            port1.onmessage = () => resolve();
            port1.postMessage('in place?');
          });
          log.push(`placed:${name}`);
        },
        ended() {
          port1.close();
          log.push(`ended:${name}`);
        },
      };
    },
  };
}

/** The list for one load, in `mode`; throws for `loader`. */
export function testPlugins(mode: PluginMode, log: string[]): EnginePlugin[] {
  const a = plugin('a', log);
  const b = plugin('b', log);
  const bare: EnginePlugin = { name: 'bare' };
  switch (mode) {
    case 'order':
      return [a, b, bare];
    case 'hold': {
      const held = new Promise<void>((resolve) => {
        (globalThis as Global).__duckdbHostPluginRelease = resolve;
      });
      return [plugin('a', log, held), b, bare];
    }
    case 'loader':
      throw new Error('test: the loader');
    case 'nolist':
      return { a, b } as unknown as EnginePlugin[];
    case 'shape':
      return [a, { ...b, fragment: 7 as unknown as string }];
    case 'twice':
      return [a, { ...b, name: 'a' }];
    case 'throws':
      return [a, { ...b, fragment: "throw new Error('test: the fragment');" }];
    case 'parse':
      return [a, { ...b, fragment: 'const = ;' }];
    case 'attach':
      return [
        a,
        {
          ...b,
          attach() {
            throw new Error('test: the attach');
          },
        },
      ];
    case 'unplaced':
      return [
        a,
        {
          ...b,
          attach(worker) {
            const life = b.attach!(worker)!;
            return { ...life, inPlace: () => Promise.reject(new Error('test: not in place')) };
          },
        },
      ];
  }
}
