// Fails on a timer in Tycho's checks that doesn't say what it is for, so a
// fixed wait where a condition could be waited on is seen as it's written,
// not found by an audit: every `waitForTimeout(` and `setTimeout(` in
// perf/*.ts carries a tag, on its own line or in the comment lines right
// above it:
//
//   // wait: poll                 a step of a loop that tests a condition each time
//   // wait: deadline             a limit raced against a condition, or a hang's report
//   // wait: fixed, <why>         time itself is what's waited for: a press's window,
//                                 nothing happening, a fuzz's gap, a run's length
//   // wait: to convert           a condition could be waited on instead; read and
//                                 written as one when its check is next changed
//
// A `fixed` tag with no reason fails. The count of each kind is printed, so
// the number to convert is seen going down.
//
// Usage: node apps/tycho/perf/wait-rules.ts [--control]   (from anywhere)
// Prints each hit as file:line: text and exits 1. `--control` lints a
// planted untagged wait and a reasonless `fixed` (written to a temp
// directory, listed at the end) and fails unless both are refused.

import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const perf = dirname(fileURLToPath(import.meta.url));
const root = join(perf, '..', '..', '..');

const TIMER = /\b(?:waitForTimeout|setTimeout)\(/g;
const TAG = /\/\/.*\bwait: (poll|deadline|fixed|to convert)\b(.*)$/;
type Kind = 'poll' | 'deadline' | 'fixed' | 'to convert';

/** The tag of the timer on `lines[at]`: on its line, or in the run of
 *  comment lines right above it. */
function tagOf(lines: string[], at: number): { kind: Kind; rest: string } | null {
  const own = TAG.exec(lines[at]!);
  if (own) return { kind: own[1] as Kind, rest: own[2]! };
  for (let i = at - 1; i >= 0 && lines[i]!.trim().startsWith('//'); i--) {
    const above = TAG.exec(lines[i]!);
    if (above) return { kind: above[1] as Kind, rest: above[2]! };
  }
  return null;
}

/** Lints each file; returns its hits and the count of each kind. */
function lint(dir: string, files: string[]): { hits: string[]; counts: Map<Kind, number> } {
  const hits: string[] = [];
  const counts = new Map<Kind, number>();
  for (const name of files) {
    const file = join(dir, name);
    const lines = readFileSync(file, 'utf8').split('\n');
    lines.forEach((line, at) => {
      for (const _ of line.matchAll(TIMER)) {
        const where = `${relative(root, file)}:${at + 1}`;
        const tag = tagOf(lines, at);
        if (!tag) hits.push(`${where}: a timer with no \`wait:\` tag: ${line.trim().slice(0, 140)}`);
        else if (tag.kind === 'fixed' && !/^,\s*\S/.test(tag.rest)) hits.push(`${where}: \`wait: fixed\` says no reason: ${line.trim().slice(0, 140)}`);
        else counts.set(tag.kind, (counts.get(tag.kind) ?? 0) + 1);
      }
    });
  }
  return { hits, counts };
}

const own = (dir: string): string[] => readdirSync(dir).filter((f) => f.endsWith('.ts') && f !== 'wait-rules.ts').sort();

if (process.argv.includes('--control')) {
  const dir = mkdtempSync(join(tmpdir(), 'tycho-wait-rules-'));
  writeFileSync(join(dir, 'untagged.ts'), "await page.click('#sort');\nawait page.waitForTimeout(500);\n");
  writeFileSync(join(dir, 'reasonless.ts'), '// wait: fixed\nawait new Promise((r) => setTimeout(r, 300));\n');
  writeFileSync(join(dir, 'with-reason.ts'), '// wait: fixed, past the double press\'s 400 ms\nawait page.waitForTimeout(450);\n');
  const { hits } = lint(dir, ['untagged.ts', 'reasonless.ts', 'with-reason.ts']);
  const caught = (name: string) => hits.some((h) => h.includes(name));
  const ok = caught('untagged.ts') && caught('reasonless.ts') && !caught('with-reason.ts');
  for (const h of hits) console.log(`  refused: ${h}`);
  console.log(ok ? 'control: the planted waits refused, the tagged one passed' : 'control FAILED: the lint missed a planted wait or refused the tagged one');
  console.log(`left: ${dir}`);
  process.exit(ok ? 0 : 1);
}

const { hits, counts } = lint(perf, own(perf));
const kinds: Kind[] = ['poll', 'deadline', 'fixed', 'to convert'];
console.log(`perf/'s timers: ${kinds.map((k) => `${counts.get(k) ?? 0} ${k}`).join(', ')}`);
for (const h of hits) console.log(h);
process.exit(hits.length ? 1 : 0);
