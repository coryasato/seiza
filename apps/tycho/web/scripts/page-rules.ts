// Fails on a break of the page's rules that a review would otherwise have to
// catch (.claude/rules/tycho/menus.md):
// - no `scrollIntoView` call in web/src/frame/: it scrolls the page around
//   the element, so a list scrolls itself (rowview.tsx's `keepInSight`);
// - the Row tab's steps (`data-row-step`) are `aria-disabled` at the ends,
//   never `disabled`: a disabled button drops its focus to the page.
//
// Usage: node apps/tycho/web/scripts/page-rules.ts   (from anywhere)
// Prints each hit as file:line: text and exits 1.

import { readFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { walk } from '../../../../shared-web/scripts/walk.ts';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const frame = join(web, 'src', 'frame');
const root = join(web, '..', '..', '..');

const hits: string[] = [];
const hit = (file: string, text: string, at: number, why: string): void => {
  const line = text.slice(0, at).split('\n').length;
  hits.push(`${relative(root, file)}:${line}: ${why}: ${text.split('\n')[line - 1]!.trim().slice(0, 160)}`);
};

const files = walk(frame).filter((file) => /\.tsx?$/.test(file));
let steps = 0;
for (const file of files) {
  const text = readFileSync(file, 'utf8');
  // A call or a reference through a property, not a mention in a comment.
  for (const match of text.matchAll(/\.scrollIntoView\b|\[\s*['"]scrollIntoView['"]\s*\]/g)) {
    hit(file, text, match.index, 'scrollIntoView scrolls the page; scroll the list itself');
  }
  // Each opening tag that carries data-row-step.
  for (const match of text.matchAll(/<[A-Za-z][\w.]*\b(?:[^>"'{]|"[^"]*"|'[^']*'|\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\})*\bdata-row-step\b(?:[^>"'{]|"[^"]*"|'[^']*'|\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\})*>/g)) {
    steps += 1;
    const tag = match[0];
    if (/(?<![\w-])disabled\b/.test(tag)) hit(file, text, match.index, 'a row step is aria-disabled, never disabled');
    else if (!/\baria-disabled=/.test(tag)) hit(file, text, match.index, 'a row step has no aria-disabled');
  }
}
// The rule holds nothing if the steps moved or were renamed: say so.
if (steps === 0) hits.push(`${relative(root, frame)}: no element with data-row-step found; update page-rules.ts with the Row tab's steps`);

if (hits.length > 0) {
  console.error(hits.join('\n'));
  console.error(`\n${hits.length} break(s) of the page's rules (.claude/rules/tycho/menus.md).`);
  process.exit(1);
}
console.log(`page-rules: no scrollIntoView in web/src/frame/; ${steps} row steps aria-disabled`);
