// The measurement protocol's shared pieces (root CLAUDE.md, "Measurement
// protocol"), used by every app's perf scripts so they can't drift: the
// throttling profiles, the DPR shim, budgets, and how runs are summarized and
// labeled.

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { arch, cpus, release, type } from 'node:os';
import type { BrowserContext, Page } from '@playwright/test';

/**
 * An app's budgets, from its perf/budgets.json, the one place they're set
 * (root CLAUDE.md, "Docs: one home per fact"). `just <app> report` shows them
 * in the docs from the same file. Returns `limits(script, names)`, which
 * throws on a name the file doesn't have.
 */
export function budgetLimits(budgetsJson: URL): <K extends string>(script: string, names: readonly K[]) => Record<K, number> {
  const path = fileURLToPath(budgetsJson);
  return <K extends string>(script: string, names: readonly K[]) => {
    const budgets = JSON.parse(readFileSync(path, 'utf8')) as {
      limits: Record<string, Record<string, { value: number }> | undefined>;
    };
    return Object.fromEntries(
      names.map((name) => {
        const value = budgets.limits[script]?.[name]?.value;
        if (typeof value !== 'number') throw new Error(`${path} has no limits.${script}.${name}`);
        return [name, value];
      }),
    ) as Record<K, number>;
  };
}

export function flag(name: string): boolean {
  return process.argv.includes(`--${name}`);
}

export function option(name: string): string | undefined {
  const index = process.argv.indexOf(`--${name}`);
  return index > 0 ? process.argv[index + 1] : undefined;
}

/** Chrome DevTools' "Fast 4G" preset (throughput in bytes/s, latency in ms). */
export const FAST_4G = { download: (9_000_000 / 8) * 0.9, upload: (1_500_000 / 8) * 0.9, latency: 60 * 2.75 };

export interface Profile {
  name: 'reference' | 'throttled';
  cpuSlowdown: number;
  network: typeof FAST_4G | null;
}

/** Budgets apply to the reference run; the throttled run is recorded. */
export const PROFILES: Profile[] = [
  { name: 'reference', cpuSlowdown: 1, network: null },
  { name: 'throttled', cpuSlowdown: 4, network: FAST_4G },
];

/**
 * Init script for Chromium at DPR 2. Headless Chromium under
 * `deviceScaleFactor: 2` reports `devicePixelRatio` 2 but a
 * `device-pixel-content-box` in CSS pixels, so GPUI would draw 2× layout into
 * a 1× backing store. Hiding `devicePixelContentBoxSize` sends gpui_platform_web
 * down its Safari path (`contentRect × devicePixelRatio`), which gives a
 * consistent 2× backing store. Real browsers don't need it (.claude/rules/
 * perf-harness.md).
 */
export function hideDevicePixelContentBox(): void {
  // (Through `globalThis`: shared-web/scripts' project reads this module without the DOM's types.)
  delete (globalThis as unknown as { ResizeObserverEntry: { prototype: { devicePixelContentBoxSize?: unknown } } }).ResizeObserverEntry.prototype.devicePixelContentBoxSize;
}

/** Applies a profile's CPU and network throttling to a Chromium page. */
export async function throttle(context: BrowserContext, page: Page, profile: Profile): Promise<void> {
  if (profile.cpuSlowdown <= 1 && !profile.network) return;
  const cdp = await context.newCDPSession(page);
  if (profile.cpuSlowdown > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: profile.cpuSlowdown });
  if (profile.network) {
    await cdp.send('Network.enable');
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false,
      latency: profile.network.latency,
      downloadThroughput: profile.network.download,
      uploadThroughput: profile.network.upload,
    });
  }
}

export function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 ? sorted[mid]! : (sorted[mid - 1]! + sorted[mid]!) / 2;
}

/** Median, min, and max, rounded to `digits`; null for no values. */
export function summarize(values: number[], digits = 1): { median: number; min: number; max: number } | null {
  if (values.length === 0) return null;
  const round = (value: number) => Number(value.toFixed(digits));
  return { median: round(median(values)), min: round(Math.min(...values)), max: round(Math.max(...values)) };
}

/** Nearest-rank quartiles' distance (p75 − p25): of 10 runs, the 8th less the 3rd. */
export function iqr(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p: number) => sorted[Math.min(sorted.length - 1, Math.max(0, Math.ceil(p * sorted.length) - 1))]!;
  return sorted.length ? rank(0.75) - rank(0.25) : 0;
}

/**
 * The quiet-machine gate: a set of runs whose IQR over median (`spread`)
 * reaches it was too noisy to resolve a 3% difference between two medians
 * of 10 (root `docs/DECISIONS.md`, "Measurement protocol"). The IQR, not
 * the range: a median ignores one or two strays, and so does the gate.
 */
export const QUIET_SPREAD = 0.035;

/** IQR over median: what `QUIET_SPREAD` gates. 0 for no values. */
export const spread = (values: number[]): number => (values.length ? iqr(values) / median(values) : 0);

/** Nearest-rank percentiles, as the perf panel computes them (`seiza::sample_stats`). */
export function percentiles(values: number[]): { n: number; p50: number; p95: number; max: number } {
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p: number) => sorted[Math.min(sorted.length, Math.max(1, Math.ceil(p * sorted.length))) - 1] ?? 0;
  return { n: sorted.length, p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1) ?? 0 };
}

/**
 * What results record about the machine, and what the run was measured
 * with (`versions`). A label, not the hostname: results are committed to a
 * public repo. Set SEIZA_MACHINE to tell machines apart (e.g. "ci-m1"); the
 * CPU model is recorded separately.
 */
export function machineInfo(): { machine: string; cpu: string; os: string; versions: Record<string, string> } {
  return { machine: process.env.SEIZA_MACHINE ?? 'local', cpu: cpus()[0]?.model ?? 'unknown', os: `${type()} ${release()} ${arch()}`, versions: versions() };
}

/**
 * The stacks a result was measured with, as the workspace locks them
 * (`.claude/rules/comparison-protocol.md`): a bump of any re-measures what it
 * touches or labels the old numbers with these. The crates from
 * `Cargo.lock`, the packages from `package-lock.json` (one copy each, the
 * workspace's), and the Chromium Playwright drives.
 */
export const VERSIONED = {
  crates: ['gpui-kit'],
  packages: ['react', '@tanstack/react-virtual', 'apache-arrow', '@duckdb/duckdb-wasm'],
} as const;

let cachedVersions: Record<string, string> | undefined;

/** {@link VERSIONED}'s versions, and `chromium`; read once a process. */
export function versions(): Record<string, string> {
  if (cachedVersions) return cachedVersions;
  const root = fileURLToPath(new URL('../../', import.meta.url));
  const found: Record<string, string> = {};
  const lock = readFileSync(`${root}Cargo.lock`, 'utf8');
  for (const crate of VERSIONED.crates) {
    const version = new RegExp(`\\[\\[package\\]\\]\\nname = "${crate}"\\nversion = "([^"]+)"`).exec(lock)?.[1];
    if (version) found[crate] = version;
  }
  const packages = (JSON.parse(readFileSync(`${root}package-lock.json`, 'utf8')) as { packages: Record<string, { version?: string }> }).packages;
  for (const name of VERSIONED.packages) {
    const version = packages[`node_modules/${name}`]?.version;
    if (version) found[name] = version;
  }
  const browsers = (JSON.parse(readFileSync(`${root}node_modules/playwright-core/browsers.json`, 'utf8')) as { browsers: { name: string; browserVersion?: string }[] }).browsers;
  const chromium = browsers.find((browser) => browser.name === 'chromium')?.browserVersion;
  if (chromium) found.chromium = chromium;
  return (cachedVersions = found);
}

/**
 * The version of `crate` a built wasm was compiled from: under the release
 * profile's `trim-paths`, its panic locations keep `<crate>-<version>/src/…`.
 * What {@link versions} reads from `Cargo.lock` is the tree's, which a build
 * made from another lock (an A/B's) isn't. Throws unless the wasm names
 * exactly one version of it.
 */
export function wasmCrateVersion(wasmPath: string, crate: string): string {
  const text = readFileSync(wasmPath).toString('latin1');
  const escaped = crate.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const found = new Set([...text.matchAll(new RegExp(`(?<![\\w-])${escaped}-(\\d+\\.\\d+\\.\\d+)/`, 'g'))].map((match) => match[1]!));
  if (found.size !== 1) throw new Error(`${wasmPath}: names ${found.size ? [...found].join(', ') : 'no version'} of ${crate}, not one`);
  return [...found][0]!;
}

/** Today's date on this machine, `YYYY-MM-DD`, for naming results: the
 *  local date the docs' entries carry, not UTC's (`toISOString`), which
 *  runs a day ahead in the evening west of Greenwich. */
export function localDate(at = new Date()): string {
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}
