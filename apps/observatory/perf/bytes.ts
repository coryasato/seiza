// The byte check: every file of each contender's release build, at every
// level it builds (`scenarios.ts`'s `BUILT`), hashed with SHA-256 and
// compared with the recorded list, `perf/bytes.json`. Identical means the
// observatory's last numbers stand for those builds; a file that differs is
// named, and only a change it names is recorded in the drift note or
// measured (root `docs/DECISIONS.md`, "Repo structure").
//
// Whole files, no file left out, no tolerance: the builds repeat across
// checkouts and paths (`docs/research/engine-core.md` at the repo root,
// "Builds repeat"). A file whose name carries Vite's content hash is
// compared by its name without the hash, so a chunk that changed reads as
// one file, old name to new. A text file whose bytes match but for the
// hashed names of other files in it (an entry naming the engine's chunk,
// `index.html`, the manifest) is listed apart, as only another file's name:
// the list keeps a second hash of each, with those names put without hashes.
//
// A wasm that differs isn't read as a change of behavior, nor its absence
// as none. A core edit that adds or removes a line above a panic site
// changes the wasm with nothing else (the site's line is in its bytes), and
// so does a change to what the compiler shares and inlines, from code the
// contender never calls. The check names the wasm either way; the drift
// line says which it was.
//
// The list is good for the pins it was recorded under (the nightly,
// wasm-bindgen, wasm-opt, Node, Vite, and the stacks the results record):
// a pin that differs is named first, and a bump records the list again.
//
// Usage: node apps/observatory/perf/bytes.ts [--record [--measured]]
// --record writes the list from the builds as they are, `measured: false`
// unless --measured says the observatory's check and numbers were taken on
// these bytes. Exits 1 if anything differs. `just observatory bytes` builds
// every contender level first.

import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, relative } from 'node:path';
import { walk } from '../../../shared-web/scripts/walk.ts';
import { flag, localDate, versions } from '../../../shared-web/perf/protocol.ts';
import type { Side } from '../contenders/contract.ts';
import { BUILT, type Level } from '../contenders/scenarios.ts';
import { distDir, gpuiWebDir, perfDir, tanstackWebDir } from './harness.ts';

const LIST = `${perfDir}bytes.json`;
const root = new URL('../../../', import.meta.url);
const WEB: Record<Side, string> = { gpui: gpuiWebDir, tanstack: tanstackWebDir };

interface File {
  sha256: string;
  bytes: number;
  /** A text file's SHA-256 with every hashed file name of its build put
   *  without its hash: equal where the file changed only in naming another. */
  names?: string;
}
interface List {
  recorded: string;
  commit: string;
  /** Files the tree held changed from `commit`, as git names them. */
  changes: string[];
  measured: boolean;
  pins: Record<string, string>;
  builds: Record<string, Record<string, File>>;
}

const run = (command: string, args: string[]) => execFileSync(command, args, { encoding: 'utf8' }).trim();

/** What a build is made with. */
function pins(): Record<string, string> {
  const toolchain = /channel\s*=\s*"([^"]+)"/.exec(readFileSync(new URL('rust-toolchain.toml', root), 'utf8'))?.[1] ?? 'unknown';
  const packages = (JSON.parse(readFileSync(new URL('package-lock.json', root), 'utf8')) as { packages: Record<string, { version?: string }> }).packages;
  const { chromium: _, ...stacks } = versions();
  return {
    toolchain,
    'wasm-bindgen': run('wasm-bindgen', ['--version']).replace(/^wasm-bindgen /, ''),
    'wasm-opt': run('wasm-opt', ['--version']).replace(/^wasm-opt version /, ''),
    node: process.version,
    vite: packages['node_modules/vite']?.version ?? 'unknown',
    ...stacks,
  };
}

/** A path with Vite's content hash taken out of its name (`assets/engine-*.js`). */
const unhashed = (path: string) => path.replace(/-[A-Za-z0-9_-]{8}(\.[A-Za-z0-9]+)$/, '-*$1');

const TEXT = /(\.(js|html|json|css)|\/_headers|^_headers)$/;
const sha256 = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex');

/** Every file of `side`'s build at `level`, by its path there. */
function build(side: Side, level: Level): Record<string, File> {
  const dir = distDir(WEB[side], level);
  if (!existsSync(`${dir}/index.html`)) throw new Error(`no ${side} build at ${level} (${relative(perfDir, dir)}): run \`just observatory ${side}-build ${level}\`, or \`just observatory bytes\``);
  const paths = walk(dir).sort();
  const hashed = paths.map((path) => basename(path)).filter((name) => unhashed(name) !== name);
  const files: Record<string, File> = {};
  for (const path of paths) {
    const bytes = readFileSync(path);
    const file: File = { sha256: sha256(bytes), bytes: bytes.byteLength };
    if (TEXT.test(relative(dir, path))) file.names = sha256(hashed.reduce((text, name) => text.split(name).join(unhashed(name)), bytes.toString('latin1')));
    files[relative(dir, path)] = file;
  }
  return files;
}

/** A file that differs: its name now (without its hash if it has one), and
 *  whether only the names of other files in it changed. */
interface Difference {
  name: string;
  line: string;
  namesOnly: boolean;
}

/** How a build differs from its recorded list, a file at a time. */
function differences(was: Record<string, File>, now: Record<string, File>): Difference[] {
  const found: Difference[] = [];
  const namesOnly = (a: File, b: File) => a.names !== undefined && a.names === b.names;
  const changed = (name: string, a: File, b: File, renamed = '') =>
    found.push({ name, namesOnly: namesOnly(a, b), line: `${name}: ${renamed}${a.bytes} B to ${b.bytes} B` });
  const gone = Object.keys(was).filter((path) => !(path in now));
  const added = Object.keys(now).filter((path) => !(path in was));
  for (const path of Object.keys(now)) if (path in was && was[path]!.sha256 !== now[path]!.sha256) changed(path, was[path]!, now[path]!);
  // A hashed name to its new one: the one file of its stem on each side,
  // else the one whose bytes match but for the names in it.
  const pair = (match: (path: string, other: string) => boolean) => {
    for (const path of [...gone]) {
      const stem = unhashed(path);
      if (stem === path) continue;
      const twins = added.filter((other) => unhashed(other) === stem && match(path, other));
      if (twins.length !== 1) continue;
      const twin = twins[0]!;
      changed(stem, was[path]!, now[twin]!, `${basename(path)} to ${basename(twin)}, `);
      gone.splice(gone.indexOf(path), 1);
      added.splice(added.indexOf(twin), 1);
    }
  };
  pair((path) => gone.filter((other) => unhashed(other) === unhashed(path)).length === 1);
  pair((path, other) => namesOnly(was[path]!, now[other]!));
  for (const path of gone) found.push({ name: path, namesOnly: false, line: `${path}: gone` });
  for (const path of added) found.push({ name: path, namesOnly: false, line: `${path}: new, ${now[path]!.bytes} B` });
  return found;
}

const builds: Record<string, Record<string, File>> = {};
for (const side of ['gpui', 'tanstack'] as const) for (const level of BUILT[side]) builds[`${side}/${level}`] = build(side, level);
const now = pins();

if (flag('record')) {
  const changes = run('git', ['status', '--porcelain']).split('\n').filter(Boolean).map((line) => line.trim());
  const list: List = { recorded: localDate(), commit: run('git', ['rev-parse', '--short', 'HEAD']), changes, measured: flag('measured'), pins: now, builds };
  writeFileSync(LIST, `${JSON.stringify(list, null, 2)}\n`);
  const files = Object.values(builds).reduce((sum, files) => sum + Object.keys(files).length, 0);
  console.log(`bytes: recorded ${Object.keys(builds).length} builds, ${files} files, into ${relative(process.cwd(), LIST)} (${list.measured ? 'measured' : 'not yet measured'})`);
  process.exit(0);
}

if (!existsSync(LIST)) throw new Error(`no list at ${relative(process.cwd(), LIST)}: record one with --record`);
const list = JSON.parse(readFileSync(LIST, 'utf8')) as List;
console.log(`bytes: each contender's builds against the list of ${list.recorded} (${list.commit}${list.changes.length ? ` and ${list.changes.length} changed files` : ''}; ${list.measured ? 'measured' : 'not yet measured'})`);

let differ = false;
const pinLines = [...new Set([...Object.keys(list.pins), ...Object.keys(now)])].filter((name) => list.pins[name] !== now[name]).map((name) => `  ${name}: ${list.pins[name] ?? 'none'} to ${now[name] ?? 'none'}`);
if (pinLines.length) console.log(`the pins differ from the list's, so every file they touch differs too; a bump records the list again:\n${pinLines.join('\n')}`);

let wasm = false;
for (const name of [...new Set([...Object.keys(list.builds), ...Object.keys(builds)])]) {
  const was = list.builds[name];
  const is = builds[name];
  if (!was || !is) {
    differ = true;
    console.log(`${name}: ${was ? 'no longer built' : 'not in the list'}`);
    continue;
  }
  const found = differences(was, is);
  if (!found.length) {
    console.log(`${name}: unchanged (${Object.keys(is).length} files)`);
    continue;
  }
  differ = true;
  const own = found.filter((difference) => !difference.namesOnly);
  const named = found.filter((difference) => difference.namesOnly);
  wasm ||= own.some(({ name }) => name.endsWith('.wasm') && !name.startsWith('duckdb/'));
  console.log(`${name}: ${found.length} of ${Object.keys(is).length} files differ${named.length ? `, ${named.length} of them only in the names of other files` : ''}`);
  for (const { line } of own) console.log(`  ${line}`);
  if (named.length) console.log(`  only another file's name: ${named.map(({ name }) => name).join(', ')}`);
}

if (wasm)
  console.log(
    "a contender's own wasm differs: from a change to code it calls, or from one it never calls through what the compiler shares and inlines, or from lines moved above a panic site in a crate it links. Say which in the drift note's line.",
  );
console.log(differ ? 'bytes: the builds differ from the list: record each named file in the drift note, for the observatory to measure' : 'bytes: unchanged');
process.exit(differ ? 1 : 0);
