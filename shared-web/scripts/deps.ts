// What the dependencies are, checked: the crates through the workspace's lock
// and cargo deny (its config, deny.toml at the root), the packages through
// each package.json and its lockfile. Why: docs/DECISIONS.md, "Toolchain and
// build" (a compromised dependency is noticed by the build first).
//
// Usage (from anywhere in the repo):
//   node shared-web/scripts/deps.ts pins         offline: every package.json's versions exact (a workspace
//                                                sibling's `*` aside); every lockfile entry from
//                                                registry.npmjs.org with its sha512, a link to a workspace, or
//                                                bundled in such an entry's tarball (`inBundle`, the nearest
//                                                ancestor not itself bundled declaring `bundleDependencies`);
//                                                each lockfile in step with its package.json files; and
//                                                `cargo deny --frozen check bans sources` (Cargo.lock in step with
//                                                the manifests, no `*` requirement, crates.io only)
//   node shared-web/scripts/deps.ts advisories   fetched: `cargo deny check advisories` (RustSec) and `npm audit`
//                                                over the root's lockfile and each other one (the data/ folders')
//   node shared-web/scripts/deps.ts --control    each check above run on a planted fault, in a new temp
//                                                directory: a floating version, a foreign source, a package
//                                                marked bundled under no ancestor that bundles, a lockfile out
//                                                of step, a `*` crate, a crate missing from Cargo.lock, and a
//                                                known advisory in each ecosystem (smallvec 1.6.0, minimist
//                                                1.2.5). Fails unless every one is caught. Fetches; leaves the
//                                                temp directory, listed at the end.
//
// An advisory that can't be fixed yet is ignored by its ID with why and the
// date it was read: a crate's in deny.toml's `[advisories] ignore`, a
// package's in IGNORED_NPM below. Needs cargo-deny (`cargo install cargo-deny --locked`).

import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

// Both of `ws`'s: one reason.
const WS_IN_WRANGLER =
  'a denial of service in ws 8.23.1, which only wrangler\'s local server holds (miniflare pins it) and nothing shipped does; it goes with wrangler (Tycho\'s PLAN.md, "`cf` in `wrangler`\'s place"), read 2026-12-30';
/** npm advisories ignored: `{ id: 'GHSA-…', reason: '…, read YYYY-MM-DD' }`. */
const IGNORED_NPM: { id: string; reason: string }[] = [
  { id: 'GHSA-rx28-c24h-x234', reason: WS_IN_WRANGLER },
  { id: 'GHSA-w7p6-25gg-jppr', reason: WS_IN_WRANGLER },
];

const REGISTRY = 'https://registry.npmjs.org/';
const EXACT = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const DEP_FIELDS = ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies'] as const;

type Json = Record<string, any>;
const readJson = (file: string): Json => JSON.parse(readFileSync(file, 'utf8'));

const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim();
const tracked = (pattern: string): string[] =>
  execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard', pattern], { cwd: root, encoding: 'utf8' })
    .split('\0')
    .filter((file) => file && !file.includes('node_modules/'));

// ---- the checks; each returns its problems, one line each ----

/** Each version exact; `*` only for a package of the repo's own (`names`). */
export function checkPins(packageFiles: string[], names: Set<string>): string[] {
  const problems: string[] = [];
  for (const file of packageFiles) {
    const manifest = readJson(file);
    for (const field of DEP_FIELDS) {
      for (const [name, version] of Object.entries<string>(manifest[field] ?? {})) {
        if (version === '*' && names.has(name)) continue;
        if (!EXACT.test(version)) problems.push(`${file}: ${field} ${name} "${version}" floats: write the exact version`);
      }
    }
  }
  return problems;
}

/**
 * Each lockfile's entries from the registry with a sha512, or links to a
 * folder of its own; and each package.json it covers in step with it (what
 * `npm ci` refuses on, read without npm).
 */
export function checkLock(lockFile: string): string[] {
  const problems: string[] = [];
  const lock = readJson(lockFile);
  const base = dirname(lockFile);
  if (lock.lockfileVersion !== 3) problems.push(`${lockFile}: lockfileVersion ${lock.lockfileVersion}, not 3`);
  for (const [key, entry] of Object.entries<Json>(lock.packages ?? {})) {
    if (!key.includes('node_modules/')) {
      // The project or one of its workspaces: its package.json in step with the lock.
      if (entry.extraneous) continue;
      const file = join(base, key, 'package.json');
      let manifest: Json;
      try {
        manifest = readJson(file);
      } catch {
        problems.push(`${lockFile}: "${key || '.'}" has no package.json`);
        continue;
      }
      for (const field of DEP_FIELDS) {
        const want = JSON.stringify(sorted(manifest[field]));
        const have = JSON.stringify(sorted(entry[field]));
        if (want !== have) problems.push(`${lockFile}: "${key || '.'}" ${field} out of step with ${file}: run npm install`);
      }
      continue;
    }
    if (entry.link) {
      if (typeof entry.resolved !== 'string' || /^[a-z]+:|^\/|(^|\/)\.\.(\/|$)/.test(entry.resolved)) {
        problems.push(`${lockFile}: ${key} links outside the project: ${entry.resolved}`);
      }
      continue;
    }
    if (entry.inBundle) {
      // Shipped inside a tarball up the tree, so that tarball's sha512
      // covers it: the nearest ancestor not itself bundled must be a
      // checked registry entry that bundles. The project bundles nothing.
      let ancestorKey = key;
      let ancestor: Json | undefined = entry;
      while (ancestor?.inBundle) {
        const at = ancestorKey.lastIndexOf('/node_modules/');
        ancestorKey = at === -1 ? '' : ancestorKey.slice(0, at);
        ancestor = ancestorKey ? lock.packages[ancestorKey] : undefined;
      }
      const checked =
        typeof ancestor?.resolved === 'string' && ancestor.resolved.startsWith(REGISTRY) && String(ancestor.integrity).startsWith('sha512-');
      if (!checked || !(ancestor!.bundleDependencies ?? []).length) {
        problems.push(`${lockFile}: ${key} is marked bundled, but ${ancestorKey || 'the project'} doesn't bundle it from ${REGISTRY}`);
      }
      continue;
    }
    if (typeof entry.resolved !== 'string' || !entry.resolved.startsWith(REGISTRY)) {
      problems.push(`${lockFile}: ${key} comes from ${entry.resolved ?? 'nowhere recorded'}, not ${REGISTRY}`);
    } else if (typeof entry.integrity !== 'string' || !entry.integrity.startsWith('sha512-')) {
      problems.push(`${lockFile}: ${key} has no sha512 integrity`);
    }
  }
  return problems;
}

function sorted(deps: Json | undefined): Json {
  return Object.fromEntries(Object.entries(deps ?? {}).sort(([a], [b]) => a.localeCompare(b)));
}

/** `cargo deny` over a manifest with the repo's deny.toml; its report on a failure. */
export function cargoDeny(manifest: string, checks: string[], cargoFlag: '--frozen' | '--locked'): string[] {
  const run = spawnSync(
    'cargo',
    ['deny', cargoFlag, '--color', 'never', '--manifest-path', manifest, '--config', join(root, 'deny.toml'), 'check', '--hide-inclusion-graph', ...checks],
    { encoding: 'utf8' },
  );
  if (run.error || /no such (sub)?command/i.test(run.stderr)) return ['cargo-deny is missing: cargo install cargo-deny --locked'];
  if (run.status === 0) return [];
  const report = run.stderr
    .split('\n')
    .filter((line) => /^(error|warning)\[|^\s+├ (ID|Solution)|FAILED|^error:/.test(line))
    .filter((line) => !line.startsWith('warning['))
    .join('\n');
  return [`cargo deny ${checks.join(' ')} failed over ${manifest}:\n${report || run.stderr.trim()}`];
}

/** `npm audit` over a lockfile's folder: every advisory not ignored, by its ID. */
export function npmAudit(dir: string): string[] {
  const run = spawnSync('npm', ['audit', '--json'], { cwd: dir, encoding: 'utf8' });
  let report: Json;
  try {
    report = JSON.parse(run.stdout);
  } catch {
    return [`npm audit in ${dir} gave no report: ${run.stderr.trim()}`];
  }
  if (report.error) return [`npm audit in ${dir}: ${report.error.summary ?? JSON.stringify(report.error)}`];
  const ignored = new Set(IGNORED_NPM.map((entry) => entry.id));
  const found = new Map<string, string>();
  for (const vulnerability of Object.values<Json>(report.vulnerabilities ?? {})) {
    for (const via of vulnerability.via ?? []) {
      if (typeof via !== 'object') continue;
      const id = String(via.url ?? '').split('/').pop() || String(via.source);
      if (!ignored.has(id)) found.set(id, `${dir}: ${via.name} ${via.range}: ${via.title} (${id}, ${via.severity})`);
    }
  }
  return [...found.values()];
}

// ---- the repo ----

function repoPackages() {
  const packageFiles = tracked('*package.json').map((file) => join(root, file));
  const lockFiles = tracked('*package-lock.json').map((file) => join(root, file));
  const names = new Set(packageFiles.map((file) => readJson(file).name as string));
  return { packageFiles, lockFiles, names };
}

function pins(): string[] {
  const { packageFiles, lockFiles, names } = repoPackages();
  return [
    ...checkPins(packageFiles, names),
    ...lockFiles.flatMap(checkLock),
    ...cargoDeny(join(root, 'Cargo.toml'), ['bans', 'sources'], '--frozen'),
  ];
}

function advisories(): string[] {
  const { lockFiles } = repoPackages();
  return [...cargoDeny(join(root, 'Cargo.toml'), ['advisories'], '--locked'), ...lockFiles.flatMap((file) => npmAudit(dirname(file)))];
}

// ---- the control: each check must catch its planted fault ----

function control(): string[] {
  const dir = mkdtempSync(join(tmpdir(), 'seiza-deps-control-'));
  const misses: string[] = [];
  const expect = (what: string, problems: string[], mark: RegExp) => {
    const caught = problems.some((problem) => mark.test(problem));
    console.log(`${caught ? 'caught' : 'MISSED'}: ${what}`);
    if (!caught) misses.push(`${what} was not caught; the check said: ${problems.join(' | ') || 'nothing'}`);
  };
  const sh = (cwd: string, command: string, args: string[]) => execFileSync(command, args, { cwd, stdio: ['ignore', 'pipe', 'pipe'] });

  // npm: a floating version, a foreign source, a lockfile out of step.
  const floating = join(dir, 'npm-floating');
  mkdirSync(floating);
  writeFileSync(join(floating, 'package.json'), JSON.stringify({ name: 'f', dependencies: { 'left-pad': '^1.3.0' } }));
  expect('a floating npm version (^1.3.0)', checkPins([join(floating, 'package.json')], new Set()), /left-pad "\^1\.3\.0" floats/);

  const source = join(dir, 'npm-source');
  mkdirSync(source);
  const base = join(root, 'apps/tycho/data');
  writeFileSync(join(source, 'package.json'), readFileSync(join(base, 'package.json')));
  const lock = readJson(join(base, 'package-lock.json'));
  const planted = Object.keys(lock.packages).find((key) => key.includes('node_modules/'))!;
  lock.packages[planted].resolved = 'https://example.com/a.tgz';
  writeFileSync(join(source, 'package-lock.json'), JSON.stringify(lock));
  expect('a package from another host', checkLock(join(source, 'package-lock.json')), /comes from https:\/\/example\.com/);

  // A package claiming to be bundled by a parent that doesn't bundle it.
  const bundled = join(dir, 'npm-bundled');
  mkdirSync(bundled);
  writeFileSync(join(bundled, 'package.json'), readFileSync(join(base, 'package.json')));
  const unbundled = readJson(join(base, 'package-lock.json'));
  unbundled.packages[`${planted}/node_modules/stowaway`] = { version: '1.0.0', inBundle: true };
  writeFileSync(join(bundled, 'package-lock.json'), JSON.stringify(unbundled));
  expect('a package marked bundled that its parent does not bundle', checkLock(join(bundled, 'package-lock.json')), /stowaway is marked bundled/);

  const step = join(dir, 'npm-step');
  mkdirSync(step);
  const manifest = readJson(join(base, 'package.json'));
  manifest.dependencies = { ...manifest.dependencies, 'left-pad': '1.3.0' };
  writeFileSync(join(step, 'package.json'), JSON.stringify(manifest));
  writeFileSync(join(step, 'package-lock.json'), readFileSync(join(base, 'package-lock.json')));
  expect('a package.json ahead of its lockfile', checkLock(join(step, 'package-lock.json')), /out of step/);

  // npm: a known advisory (GHSA-xvch-5gv4-984h, minimist < 1.2.6).
  const audit = join(dir, 'npm-advisory');
  mkdirSync(audit);
  writeFileSync(join(audit, 'package.json'), JSON.stringify({ name: 'a', private: true, dependencies: { minimist: '1.2.5' } }));
  sh(audit, 'npm', ['install', '--package-lock-only', '--ignore-scripts', '--no-audit', '--no-fund', '--silent']);
  expect('an npm advisory (minimist 1.2.5)', npmAudit(audit), /GHSA-xvch-5gv4-984h/);

  // Cargo: a `*` requirement, a crate missing from the lock, a known advisory (RUSTSEC-2021-0003, smallvec < 1.6.1).
  const crate = (name: string, deps: string) => {
    const path = join(dir, name);
    mkdirSync(join(path, 'src'), { recursive: true });
    writeFileSync(join(path, 'src/lib.rs'), '');
    writeFileSync(
      join(path, 'Cargo.toml'),
      `[package]\nname = "${name}"\nversion = "0.1.0"\nedition = "2021"\npublish = false\nlicense = "MIT"\n\n[dependencies]\n${deps}\n\n[workspace]\n`,
    );
    sh(path, 'cargo', ['generate-lockfile', '--quiet']);
    return join(path, 'Cargo.toml');
  };
  const wildcard = crate('cargo-wildcard', 'itoa = "*"');
  expect('a `*` crate requirement', cargoDeny(wildcard, ['bans', 'sources'], '--frozen'), /wildcard/);
  writeFileSync(wildcard, readFileSync(wildcard, 'utf8').replace('itoa = "*"', 'itoa = "1"\nryu = "1"'));
  expect('a crate missing from Cargo.lock', cargoDeny(wildcard, ['bans', 'sources'], '--frozen'), /cannot update the lock file/);
  const advisory = crate('cargo-advisory', 'smallvec = "=1.6.0"');
  expect('a crate advisory (smallvec 1.6.0)', cargoDeny(advisory, ['advisories'], '--locked'), /RUSTSEC-2021-0003/);

  console.log(`left for you to delete: ${dir}`);
  return misses;
}

// ---- main ----

const mode = process.argv[2] ?? '';
const runs: Record<string, () => string[]> = { pins, advisories, '--control': control };
if (!runs[mode]) {
  console.error('usage: node shared-web/scripts/deps.ts pins | advisories | --control');
  process.exit(2);
}
const problems = runs[mode]();
if (problems.length) {
  for (const problem of problems) console.error(problem);
  console.error(`deps ${mode}: ${problems.length} problem${problems.length === 1 ? '' : 's'}`);
  process.exit(1);
}
console.log(`deps ${mode}: ok`);
