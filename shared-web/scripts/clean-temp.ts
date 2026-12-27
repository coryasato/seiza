// Removes this session's temp folder, `~/.cache/seiza-tmp/<session>`, and
// nothing of another's (`just clean-temp`, with no arguments: the one form a
// permission rule allows unasked). Every recipe's temp files land there: the
// root justfile makes it and exports it as `TMPDIR`, which Node's `tmpdir()`,
// Playwright, and cargo read. A script lists what it leaves and deletes
// nothing; this deletes it once the session's runs are done.
//
// `<session>` is the Claude Code session's id (`CLAUDE_CODE_SESSION_ID`), so
// sessions side by side, in worktrees or in one checkout, never meet; with
// none, a recipe run from a terminal, it's `by-hand`. Folders other sessions
// left are listed once a week old, never touched.
//
// What it won't do:
// - take a path: the folder is worked out here, and it stops unless the
//   justfile's is the same, a real folder, and this user's;
// - follow a link: a link inside goes, what it points to stays;
// - force: files go one at a time, then each emptied folder. What can't be
//   removed is said, and fails it;
// - delete under a run: with a process still running on this folder (a
//   check, a build, a server) it deletes nothing, and what a process has
//   open stays.
//
// Usage: just clean-temp

import { execFileSync } from 'node:child_process';
import { existsSync, lstatSync, readdirSync, realpathSync, rmdirSync, unlinkSync } from 'node:fs';
import { tmpdir, userInfo } from 'node:os';
import { join, sep } from 'node:path';

/** The folder of what no Claude session ran. */
export const BY_HAND = 'by-hand';
const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

/** The session's folder name, by its id: the id itself, a plain name and
 *  never a path. The root justfile works out the same. */
export function folderName(id: string | undefined): string {
  if (!id) return BY_HAND;
  if (!/^[0-9A-Za-z][\w-]*$/.test(id)) throw new Error(`a session's id is letters, digits, and dashes; got "${id}"`);
  return id;
}

/** Why `root` can't be removed, if it can't. */
export function refusal(root: string, given: string, uid: number): string | null {
  if (given !== root) return `the temp folder given is ${given}, not ${root}: run it as \`just clean-temp\``;
  const at = lstatSync(root, { throwIfNoEntry: false });
  if (!at) return `${root} isn't there`;
  if (!at.isDirectory()) return `${root} isn't a folder of its own (a link, or a file)`;
  if (at.uid !== uid) return `${root} is another user's`;
  if (realpathSync(root) !== root) return `${root} is reached through a link`;
  return null;
}

/** Whether a process holds something at or under `path`. */
export const isOpen = (path: string, open: readonly string[]): boolean => open.some((held) => held === path || held.startsWith(path + sep));

/** Removes `path` whole, never through a link nor onto another disk, and
 *  gives the bytes freed. */
function remove(path: string, device: number, failed: string[]): number {
  const at = lstatSync(path);
  try {
    if (!at.isDirectory()) {
      unlinkSync(path);
      return at.size;
    }
    if (at.dev !== device) throw new Error('another disk is mounted there');
    let bytes = 0;
    for (const name of readdirSync(path)) bytes += remove(join(path, name), device, failed);
    // One left inside is said already.
    if (readdirSync(path).length === 0) rmdirSync(path);
    return bytes;
  } catch (error) {
    failed.push(`${path}: ${error instanceof Error ? error.message : String(error)}`);
    return 0;
  }
}

export interface Emptied {
  removed: string[];
  kept: string[];
  failed: string[];
  bytes: number;
}

/** Empties `root` but for what a process has open, then removes it if
 *  nothing is left in it. */
export function empty(root: string, open: readonly string[]): Emptied {
  const { dev } = lstatSync(root);
  const done: Emptied = { removed: [], kept: [], failed: [], bytes: 0 };
  for (const name of readdirSync(root).sort()) {
    const path = join(root, name);
    if (isOpen(path, open)) {
      done.kept.push(name);
      continue;
    }
    const before = done.failed.length;
    done.bytes += remove(path, dev, done.failed);
    if (done.failed.length === before) done.removed.push(name);
  }
  if (readdirSync(root).length === 0) rmdirSync(root);
  return done;
}

/** The processes running on `root` in `ps`' lines (`pid command
 *  environment`), but `self`: every process a recipe starts has it as its
 *  `TMPDIR`. */
export function running(lines: readonly string[], root: string, self: number): string[] {
  return lines
    .map((line) => /^\s*(\d+)\s+(.*)$/.exec(line))
    .filter((match) => match !== null)
    .filter(([, pid, rest]) => Number(pid) !== self && ` ${rest} `.includes(` TMPDIR=${root} `))
    .map(([, pid, rest]) => `${pid} ${rest!.split(/ [A-Za-z_]\w*=/)[0]!.slice(0, 160)}`);
}

/** The folders in `base` but `mine` that nothing was added to or taken from
 *  since `before`. */
export const old = (base: string, mine: string, before: number): string[] =>
  readdirSync(base)
    .filter((name) => name !== mine)
    .filter((name) => {
      const at = lstatSync(join(base, name));
      return at.isDirectory() && at.mtimeMs < before;
    })
    .sort();

/** Every path a process of this user has open. `lsof` fails where it
 *  couldn't read some process and still lists the rest; with no list at all
 *  this throws, and nothing is deleted. */
function openPaths(uid: number): string[] {
  let out: string;
  try {
    out = execFileSync('lsof', ['-nP', '-a', '-u', String(uid), '-F', 'n'], { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] });
  } catch (error) {
    out = String((error as { stdout?: string }).stdout ?? '');
  }
  const paths = out
    .split('\n')
    .filter((line) => line.startsWith('n/'))
    .map((line) => line.slice(1));
  if (!paths.length) throw new Error("lsof listed nothing, so what's in use isn't known");
  return paths;
}

function main(): number {
  if (process.argv.length > 2) {
    console.error('clean-temp takes no arguments');
    return 2;
  }
  const { homedir, uid } = userInfo();
  const base = join(homedir, '.cache', 'seiza-tmp');
  const mine = folderName(process.env.CLAUDE_CODE_SESSION_ID);
  const root = join(base, mine);
  const refused = refusal(root, tmpdir(), uid);
  if (refused) {
    console.error(`clean-temp: ${refused}. Nothing was deleted.`);
    return 1;
  }
  // `ps` is given no folder, so it never lists itself.
  const lines = execFileSync('ps', ['-axEww', '-o', 'pid=,command='], { encoding: 'utf8', maxBuffer: 1 << 28, env: { PATH: process.env.PATH } }).split('\n');
  // This process has the folder too: its own line missing means `ps` shows
  // no environment here, and a run can't be told.
  if (running(lines, root, -1).length === 0) throw new Error("ps shows no process's TMPDIR, so what's running isn't known");
  const busy = running(lines, root, process.pid);
  if (busy.length) {
    console.error(`clean-temp: still running, so nothing was deleted:\n${busy.map((line) => `  ${line}`).join('\n')}`);
    return 1;
  }
  const { removed, kept, failed, bytes } = empty(root, openPaths(uid));
  for (const name of removed) console.log(`removed  ${name}`);
  for (const name of kept) console.log(`in use   ${name}`);
  for (const line of failed) console.error(`FAILED   ${line}`);
  console.log(`${root}: ${removed.length} removed (${(bytes / 1_048_576).toFixed(1)} MiB), ${kept.length} in use, ${failed.length} failed`);
  const left = existsSync(base) ? old(base, mine, Date.now() - WEEK_MS) : [];
  if (left.length) console.log(`left by other sessions over a week ago, not touched:\n${left.map((name) => `  ${join(base, name)}`).join('\n')}`);
  return failed.length ? 1 : 0;
}

if (import.meta.main) process.exit(main());
