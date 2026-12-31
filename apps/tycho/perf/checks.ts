// The browser checks, several at once: every check named, split into jobs (a
// browser's one scenario, where the check can be split so; a browser, or the
// whole check, where it can't), a few jobs at a time from one queue, the
// longest first.
//
// - Each job is the check's own script, run as its recipe runs it, with
//   `--only` and `--browsers` naming its part: nothing of a check is written
//   again here. A check's scenarios are read from its script's own list
//   (`names`, below), so a scenario added there is run here.
// - Each place in the queue (`--at-once`, 4) has an address of its own: a
//   preview of the release build on its own port, and ten ports after it for
//   the check's own host. Playwright's WebKit keeps one file storage for an
//   address whatever the profile, so two WebKit jobs on one address delete
//   each other's exports (`.claude/rules/perf-harness.md`).
// - A heavy job (`heavy`, below: a file of a gigabyte, a full sheet) runs
//   with no other heavy job beside it. No job starts while macOS says memory
//   is critical (level 4); the wait is said.
// - A job that fails is run again alone once the queue is empty, and both
//   results are said. The run fails only on a job that failed both times; one
//   that passed alone is listed as such, never as a plain pass.
// - Each job's output is a log of its own, in a temp directory named at the
//   end; a failed job's FAIL lines are printed as it ends.
// - The machine's memory is read every 5 s through the run, and its worst
//   said at the end: every program's, so two runs compare only on a machine
//   doing the same otherwise.
// - Each passed job's seconds are kept in perf/results/raw/checks-times.json
//   (gitignored), which orders the next run; a job never timed goes first.
//
// It serves web/dist itself: `just tycho build` first.
//
// Usage: node apps/tycho/perf/checks.ts [check | check:scenario,scenario …]
//        [--browsers chromium,firefox,webkit] [--at-once n] [--limit minutes]
//        [--port n] [--list] [--control]
// With no name, every check in `CHECKS`. `--list` prints the jobs and their
// last times and runs nothing. `--limit` ends a job that runs longer (25).
// `--control` runs two planted jobs, one that passes and one that fails, and
// fails unless the runner says so of each and runs the failed one again.

import { spawn, execFileSync, type ChildProcess } from 'node:child_process';
import { createWriteStream, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { loadavg, tmpdir } from 'node:os';
import { join } from 'node:path';
import { serveApp, type AppServer } from '../../../shared-web/perf/serve.ts';

const PERF = import.meta.dirname;
const WEB = join(PERF, '../web');
const TIMES = join(PERF, 'results/raw/checks-times.json');
const ALL_BROWSERS = ['chromium', 'firefox', 'webkit'];

interface Spec {
  /** What a job is: one scenario in one browser, one browser, or the check. */
  split: 'scenarios' | 'browsers' | 'whole';
  /** The scenarios, read from the script's own source. */
  names?: (source: string) => string[];
  /** The flag that names a job's browser (`--browsers`). */
  browserFlag?: string;
  /** It takes `--port` for a host of its own. */
  port?: true;
  /** It serves the app itself, at the port after its own: no address given. */
  serves?: true;
  /** What of it runs with no other heavy job beside it: scenarios, or for a
   *  check split by browser the browsers, or all of it. One that reads a
   *  file of a gigabyte or fills a sheet. */
  heavy?: string[] | true;
  /** Flags every job of it gets. */
  extra?: string[];
}

// The readers of a script's scenarios. Each reads the whole list and throws
// on an entry it can't name, so a scenario written another way stops the
// runner in those words and is never left out in silence.
const misread = (what: string): never => {
  throw new Error(`couldn't read ${what}: the script's list changed shape (perf/checks.ts, the readers above CHECKS)`);
};
/** The source from the line `start` matches to the first `end` after it. */
const block = (source: string, start: RegExp, end: string) => {
  const from = source.search(start);
  const to = from < 0 ? -1 : source.indexOf(end, from);
  return to < 0 ? misread(`a list starting ${start}`) : source.slice(from, to);
};
/** Every string of the array `start` opens, over however many lines. */
const quoted = (start: RegExp) => (source: string) => {
  const inside = block(source, start, ']').replace(/^[^\n]*?\[(?=[^[]*$)/, '');
  const items = inside.split(',').map((item) => item.trim()).filter(Boolean);
  return items.map((item) => /^'([^']+)'$/.exec(item)?.[1] ?? misread(`the entry ${item}`));
};
/** The entries of `const SCENARIOS`, a list or an object, at its own depth:
 *  each line indented by two spaces that isn't a comment or a closing. */
const lines = (source: string, end: string) => block(source, /^const SCENARIOS\b.*[[{]$/m, end).split('\n').slice(1).filter((line) => /^  [^\s/})\]]/.test(line));
/** `{ name: '…', … }` entries. */
const entries = (source: string) => lines(source, '\n];').map((line) => /^  \{ name: '([^']+)'/.exec(line)?.[1] ?? misread(`the entry ${line.trim()}`));
/** An object's keys, one entry a key. */
const keys = (source: string) => lines(source, '\n};').map((line) => /^  (?:'([^']+)'|(\w+)): /.exec(line)?.slice(1).find(Boolean) ?? misread(`the entry ${line.trim()}`));
/** An object's keys, written on one line or several: `{ a, b: c }`. */
const inline = (start: RegExp) => (source: string) =>
  block(source, start, '}').replace(/^[^]*\{/, '').split(',').map((item) => item.trim()).filter(Boolean).map((item) => /^'?([\w-]+)'?(?::|$)/.exec(item)?.[1] ?? misread(`the entry ${item}`));

const CHECKS: Record<string, Spec> = {
  remote: { split: 'scenarios', names: keys, port: true, heavy: ['big'], extra: ['--phone'] },
  export: { split: 'scenarios', names: quoted(/^const SCENARIOS = flag\('--only'\) \?\? \[/m), heavy: ['long', 'nostore'] },
  kept: { split: 'scenarios', names: quoted(/^const SCENARIOS = \[/m) },
  read: { split: 'scenarios', names: entries, heavy: ['stop'] },
  recovery: { split: 'scenarios', names: entries },
  jsonl: { split: 'scenarios', names: entries },
  // `full` is by hand, with nothing else running.
  xlsx: { split: 'scenarios', names: (source) => inline(/^const SCENARIOS: /m)(source).filter((name) => name !== 'full'), heavy: ['load', 'stops'] },
  nested: { split: 'scenarios', names: entries, extra: ['--at-once', '2', '--quiet'] },
  context: { split: 'scenarios', names: quoted(/^const ALL = \[/m), port: true },
  trust: { split: 'scenarios', names: quoted(/^const ALL = \[/m), port: true, serves: true },
  engine: { split: 'browsers', browserFlag: '--only' },
  // In Chromium, the 1 GB Parquet file.
  group: { split: 'browsers', browserFlag: '--only', heavy: ['chromium'] },
  // In Chromium, the 1 GB CSV.
  filter: { split: 'browsers', browserFlag: '--only', heavy: ['chromium'] },
  views: { split: 'browsers', browserFlag: '--only' },
  table: { split: 'browsers', browserFlag: '--only' },
  profile: { split: 'browsers', browserFlag: '--only' },
  // The 1 GB CSV.
  selection: { split: 'browsers', browserFlag: '--only', heavy: true },
  command: { split: 'whole' },
  view: { split: 'whole' },
  smoke: { split: 'whole' },
  lockdown: { split: 'whole', port: true },
};

// ---------------------------------------------------------------- the flags

const args = process.argv.slice(2);
const VALUED = ['--browsers', '--at-once', '--limit', '--port'];
const flag = (name: string) => {
  const at = args.indexOf(name);
  return at < 0 ? undefined : args[at + 1];
};
const named = args.filter((arg, at) => !arg.startsWith('--') && !VALUED.includes(args[at - 1] ?? ''));
const stray = args.filter((arg) => arg.startsWith('--') && ![...VALUED, '--list', '--control'].includes(arg));
const browsers = flag('--browsers')?.split(',').filter(Boolean) ?? ALL_BROWSERS;
const atOnce = Number(flag('--at-once') ?? 4);
const limit = Number(flag('--limit') ?? 25) * 60_000;
const PORT = Number(flag('--port') ?? 4500);
const control = args.includes('--control');
const refuse = (why: string): never => {
  console.error(`${why}\ntakes [check | check:scenario,… …] [--browsers …] [--at-once n] [--limit minutes] [--port n] [--list] [--control]; the checks: ${Object.keys(CHECKS).join(', ')}`);
  process.exit(2);
};
if (stray.length) refuse(`unknown flag ${stray.join(', ')}`);
if (!(atOnce >= 1) || !(limit > 0) || !(PORT > 0)) refuse('--at-once, --limit, and --port take a number above 0');
const badBrowser = browsers.filter((name) => !ALL_BROWSERS.includes(name));
if (badBrowser.length) refuse(`--browsers takes ${ALL_BROWSERS.join(', ')}; got ${badBrowser.join(', ')}`);

// ----------------------------------------------------------------- the jobs

interface Job {
  /** `remote webkit held`: its name in every line, and its key in the times. */
  label: string;
  check: string;
  heavy: boolean;
  /** The command at a place in the queue: its address and its ports. */
  command: (app: string, port: number) => string[];
  /** Its seconds on the last run it passed; never timed, it goes first. */
  last: number | undefined;
  runs: { ok: boolean; seconds: number; log: string; why: string }[];
}

const times: Record<string, number> = existsSync(TIMES) ? (JSON.parse(readFileSync(TIMES, 'utf8')) as Record<string, number>) : {};
const job = (label: string, check: string, heavy: boolean, command: Job['command']): Job => ({ label, check, heavy, command, last: times[label], runs: [] });

function jobsOf(name: string): Job[] {
  const [check, picked] = name.split(':') as [string, string | undefined];
  const spec = CHECKS[check] ?? refuse(`no check "${check}"`);
  const script = join(PERF, `${check}.ts`);
  const command = (flags: string[]) => (app: string, port: number) => ['node', script, ...(spec.serves ? [] : [app]), ...flags, ...(spec.extra ?? []), ...(spec.port ? ['--port', String(port)] : [])];
  const heavy = (part: string) => spec.heavy === true || !!spec.heavy?.includes(part);
  if (spec.split === 'whole') {
    if (picked) refuse(`${check} can't be split: name it alone`);
    return [job(check, check, spec.heavy === true, command([]))];
  }
  if (spec.split === 'browsers') {
    if (picked) refuse(`${check} is split by browser alone: --browsers`);
    return browsers.map((browser) => job(`${check} ${browser}`, check, heavy(browser), command([spec.browserFlag!, browser])));
  }
  const all = spec.names!(readFileSync(script, 'utf8'));
  if (all.length < 2 || new Set(all).size !== all.length) misread(`${check}.ts's scenarios (${all.join(', ') || 'none'})`);
  const scenarios = picked?.split(',').filter(Boolean) ?? all;
  const unknown = scenarios.filter((scenario) => !all.includes(scenario));
  if (unknown.length) refuse(`${check} has no scenario ${unknown.join(', ')}; it has ${all.join(', ')}`);
  return browsers.flatMap((browser) => scenarios.map((scenario) => job(`${check} ${browser} ${scenario}`, check, heavy(scenario), command(['--only', scenario, spec.browserFlag ?? '--browsers', browser]))));
}

const PLANTED = (ok: boolean) => job(`planted ${ok ? 'pass' : 'failure'}`, 'planted', false, () => ['node', '-e', ok ? "console.log('ok   planted')" : "console.log('FAIL planted: as meant'); process.exit(1)"]);
const jobs = control ? [PLANTED(true), PLANTED(false)] : (named.length ? named : Object.keys(CHECKS)).flatMap(jobsOf);
// The longest first, so the last jobs to end are short ones; a job never
// timed is taken as the longest.
jobs.sort((a, b) => (b.last ?? Infinity) - (a.last ?? Infinity));

const seconds = (ms: number) => `${(ms / 1000).toFixed(0)} s`;
if (args.includes('--list')) {
  for (const j of jobs) console.log(`${j.label.padEnd(34)}${j.last === undefined ? 'not timed' : `${j.last} s`}${j.heavy ? '  heavy' : ''}`);
  const known = jobs.reduce((sum, j) => sum + (j.last ?? 0), 0);
  console.log(`\n${jobs.length} jobs; ${(known / 60).toFixed(0)} minutes one after another, by the times kept (${jobs.filter((j) => j.last === undefined).length} not timed)`);
  process.exit(0);
}

// ------------------------------------------------------------------ the run

const logs = mkdtempSync(join(tmpdir(), 'tycho-checks-'));
const places = Math.min(atOnce, jobs.length);
/** A place's ports: the app's, then ten after it for the check's host. */
const appPort = (place: number) => PORT + place * 20;
const servers: AppServer[] = [];
if (!control) {
  if (!existsSync(join(WEB, 'dist/index.html'))) throw new Error('web/dist is missing: just tycho build');
  for (let place = 0; place < places; place++) servers.push(await serveApp(undefined, { webDir: WEB, port: appPort(place) }));
}

const live = new Set<ChildProcess>();
/** Ends a job with its browsers: its whole group. One that has just ended
 *  has no group left, which is no failure. */
const end = (child: ChildProcess) => {
  try {
    if (child.pid) process.kill(-child.pid, 'SIGKILL');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ESRCH') console.error(`couldn't end job ${child.pid}: ${(error as Error).message}`);
  }
};
// However the runner ends, its jobs end with it: each is a group of its
// own, which a signal to the runner doesn't reach.
for (const [signal, code] of [['SIGINT', 130], ['SIGTERM', 143], ['SIGHUP', 129]] as const)
  process.on(signal, () => {
    for (const child of live) end(child);
    process.exit(code);
  });
process.on('uncaughtException', (error) => {
  for (const child of live) end(child);
  console.error(error);
  process.exit(1);
});
process.on('unhandledRejection', (error) => {
  for (const child of live) end(child);
  console.error(error);
  process.exit(1);
});

/** macOS's memory level: 1 normal, 2 its warning, 4 critical. */
const memoryLevel = () => {
  if (process.platform !== 'darwin') return 1;
  try {
    return Number(execFileSync('sysctl', ['-n', 'kern.memorystatus_vm_pressure_level'], { encoding: 'utf8' }));
  } catch {
    return 1;
  }
};
/** What macOS says of the whole machine's memory now: the share it calls
 *  free, the swap used, and its level. Other programs' use is in it. */
const memoryNow = () => {
  if (process.platform !== 'darwin') return null;
  try {
    const [free, swap, level] = execFileSync('sysctl', ['-n', 'kern.memorystatus_level', 'vm.swapusage', 'kern.memorystatus_vm_pressure_level'], { encoding: 'utf8' }).trim().split('\n');
    return { free: Number(free), swap: Number(swap!.match(/used = ([\d.]+)M/)?.[1] ?? NaN), level: Number(level) };
  } catch {
    return null;
  }
};
async function roomToStart(label: string) {
  for (let said = false; memoryLevel() >= 4; said = true) {
    if (!said) console.log(`     ${label} waits: memory is critical`);
    // wait: poll
    await new Promise((resolve) => setTimeout(resolve, 5000));
  }
}

function run(j: Job, place: number, alone: boolean): Promise<void> {
  const log = join(logs, `${j.label.replace(/ /g, '.')}${alone ? '.alone' : ''}.log`);
  const out = createWriteStream(log);
  const [command, ...rest] = j.command(`http://localhost:${appPort(place)}/`, appPort(place) + 10);
  const began = Date.now();
  return new Promise((resolve) => {
    // A group of its own, so a job past its limit ends with its browsers.
    const child = spawn(command!, rest, { stdio: ['ignore', 'pipe', 'pipe'], detached: true });
    live.add(child);
    child.stdout.pipe(out, { end: false });
    child.stderr.pipe(out, { end: false });
    let late = false;
    // wait: deadline
    const timer = setTimeout(() => {
      late = true;
      end(child);
    }, limit);
    child.on('close', (code) => {
      clearTimeout(timer);
      live.delete(child);
      out.end();
      const ok = code === 0 && !late;
      const took = Date.now() - began;
      const why = late ? `ended at its limit of ${limit / 60_000} minutes` : `exit ${code}`;
      j.runs.push({ ok, seconds: Math.round(took / 1000), log, why });
      console.log(`${ok ? 'ok  ' : 'FAIL'} ${j.label}${alone ? ', alone' : ''}: ${seconds(took)}${ok ? '' : `, ${why}`} (load ${loadavg()[0]!.toFixed(0)}${memoryNow() ? `, memory ${memoryNow()!.free}% free` : ''})`);
      if (!ok) {
        const lines = readFileSync(log, 'utf8').split('\n');
        const failed = lines.filter((line) => /\bFAIL\b|^Error|^\w*Error:/.test(line));
        for (const line of (failed.length ? failed : lines.filter(Boolean).slice(-6)).slice(0, 12)) console.log(`       ${line.slice(0, 600)}`);
        console.log(`       its log: ${log}`);
      }
      resolve();
    });
  });
}

const started = Date.now();
console.log(`${jobs.length} jobs, ${places} at once; logs in ${logs}`);
// The machine's memory through the run, read every 5 s: its lowest free
// share, its most swap, its highest level.
const before = memoryNow();
const worst = before && { ...before };
// wait: poll
const sampler = setInterval(() => {
  const now = memoryNow();
  if (!now || !worst) return;
  worst.free = Math.min(worst.free, now.free);
  worst.swap = Math.max(worst.swap, now.swap);
  worst.level = Math.max(worst.level, now.level);
}, 5000);
const queue = [...jobs];
let heavyNow = 0;
/** The next job a place may start: the first that isn't a heavy one beside
 *  another. */
const take = () => {
  const at = queue.findIndex((j) => !j.heavy || heavyNow === 0);
  return at < 0 ? undefined : queue.splice(at, 1)[0];
};
await Promise.all(
  Array.from({ length: places }, async (_, place) => {
    while (queue.length) {
      const j = take();
      if (!j) {
        // Only heavy jobs are left, and one is running.
        // wait: poll
        await new Promise((resolve) => setTimeout(resolve, 1000));
        continue;
      }
      if (j.heavy) heavyNow += 1;
      await roomToStart(j.label);
      await run(j, place, false);
      if (j.heavy) heavyNow -= 1;
    }
  }),
);
const besides = Date.now() - started;
clearInterval(sampler);

const failed = jobs.filter((j) => !j.runs[0]!.ok);
if (failed.length) console.log(`\n${failed.length} failed; each again, alone`);
for (const j of failed) {
  await roomToStart(j.label);
  await run(j, 0, true);
}
await Promise.all(servers.map((server) => server.close()));

for (const j of jobs) if (j.runs[0]!.ok && j.check !== 'planted') times[j.label] = j.runs[0]!.seconds;
if (!control) {
  mkdirSync(join(PERF, 'results/raw'), { recursive: true });
  writeFileSync(TIMES, `${JSON.stringify(Object.fromEntries(Object.entries(times).sort(([a], [b]) => a.localeCompare(b))), null, 1)}\n`);
}

const twice = failed.filter((j) => !j.runs[1]!.ok);
const once = failed.filter((j) => j.runs[1]!.ok);
console.log(`\n${jobs.length} jobs in ${(besides / 60_000).toFixed(1)} minutes (${(jobs.reduce((sum, j) => sum + j.runs[0]!.seconds, 0) / 60).toFixed(1)} minutes of jobs)${failed.length ? `, then ${failed.length} again alone` : ''}`);
if (before && worst) console.log(`the machine's memory, every program's: ${before.free}% free at the start, ${worst.free}% at its lowest; swap ${before.swap.toFixed(0)} MB at the start, ${worst.swap.toFixed(0)} MB at its most; level ${worst.level} at its highest (1 normal, 2 the warning, 4 critical)`);
for (const j of once) console.log(`failed beside others, passed alone: ${j.label} (${j.runs[0]!.log})`);
for (const j of twice) console.log(`FAILED twice: ${j.label} (${j.runs[1]!.log})`);
console.log(`Logs, and in them each check's own list of what it left on disk: ${logs}`);

if (control) {
  const [pass, failure] = [jobs.find((j) => j.label === 'planted pass')!, jobs.find((j) => j.label === 'planted failure')!];
  const right = pass.runs.length === 1 && pass.runs[0]!.ok && failure.runs.length === 2 && failure.runs.every((r) => !r.ok) && twice.length === 1 && once.length === 0;
  console.log(right ? '\nPASS: the control (the planted failure failed twice, the planted pass passed once)' : '\nFAIL: the control');
  process.exit(right ? 0 : 1);
}
console.log(twice.length ? `\nFAIL: ${twice.length} job(s)` : once.length ? `\nPASS, ${once.length} only alone` : '\nPASS');
process.exit(twice.length ? 1 : 0);
