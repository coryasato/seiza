// Fails on a break of the page's rules that a review would otherwise have to
// catch (.claude/rules/tycho/menus.md):
// - no `scrollIntoView` call in web/src/frame/: it scrolls the page around
//   the element, so a list scrolls itself (rowview.tsx's `keepInSight`);
// - the Row tab's steps (`data-row-step`) are `aria-disabled` at the ends,
//   never `disabled`: a disabled button drops its focus to the page;
// - no HTML sink in web/src/frame/ (`innerHTML`, `outerHTML`,
//   `insertAdjacentHTML`, `dangerouslySetInnerHTML`, `document.write`,
//   `createContextualFragment`, `srcdoc`): a file's text is drawn as text,
//   never parsed as HTML (.claude/rules/tycho/frame.md);
// - no `href` built from an expression (JSX `href={…}`, `.href =`,
//   `setAttribute('href', …)`) in web/src/ but the sites `HREFS` names,
//   each with why its value can't be a file's or a link's: a stale entry
//   fails too;
// - no way out the connection policy can't stop, in web/src/: a WebRTC
//   connection (`RTCPeerConnection` and its prefixed names, which
//   src/first.ts deletes as the entry's first import, the one place they
//   may be named), a frame made or reached (an `iframe`, `contentWindow`,
//   `contentDocument`, `frames`: a fresh `about:blank` frame is a realm of
//   its own, with WebRTC's constructors whole), a window opened
//   (`window.open`, `['open']`, `open` taken from an object), or the page
//   navigated by script (an assignment to `location`, `window.location`, or
//   one of its parts, `location.assign`, `replace`, or `reload`)
//   (docs/DECISIONS.md, "Scope", 2026-12-16, "What the policy can't stop…");
// - one path for an action (.claude/rules/tycho/command.md, "One path"):
//   the app's `command` and `pivot` are called in web/src/ only by
//   core.ts' `sendCommand`, and every call of core.ts' `App` is in that
//   rule's list, as the list holds no call that's gone;
// - the page's storage of kept views and settings in one module: no
//   `localStorage` in web/src/ but src/frame/kept.ts, which stores what the
//   app hands it and nothing else (docs/DECISIONS.md, "Scope", 2026-12-19,
//   "Kept views are stored in `localStorage`…").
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

/** The hrefs built from an expression that were read and allowed: the
 *  file (relative to web/src/frame/), the text of the site, and why. */
const HREFS: { file: string; text: string; why: string }[] = [
  { file: 'view.tsx', text: 'href={`https://${site[0]}`}', why: "the credit is shown for Tycho's own sample alone (crate/src/dataset.rs, shown_credit), its bytes pinned by MANIFEST.json's SHA-256" },
  { file: 'export.ts', text: 'link.href = url;', why: 'a blob: URL the page made of an export (URL.createObjectURL)' },
];

// The fixture is the crate's JSON, read by tsc alone (crate/src/frame/fixture.rs).
const files = walk(frame).filter((file) => /\.tsx?$/.test(file) && !file.endsWith('fixture.ts'));
const src = join(web, 'src');
const srcFiles = walk(src).filter((file) => /\.tsx?$/.test(file) && !file.endsWith('fixture.ts') && !file.endsWith('.d.ts'));
const first = join(src, 'first.ts');
const RTC = /\b(?:webkit|moz)?RTCPeerConnection\b/g;
let steps = 0;
const allowed = new Set<string>();
for (const file of files) {
  const text = readFileSync(file, 'utf8');
  // A call or a reference through a property, not a mention in a comment.
  for (const match of text.matchAll(/\.scrollIntoView\b|\[\s*['"]scrollIntoView['"]\s*\]/g)) {
    hit(file, text, match.index, 'scrollIntoView scrolls the page; scroll the list itself');
  }
  for (const match of text.matchAll(/\b(?:innerHTML|outerHTML|insertAdjacentHTML|dangerouslySetInnerHTML|createContextualFragment|srcdoc)\b|\bdocument\.write(?:ln)?\b/g)) {
    hit(file, text, match.index, "an HTML sink: draw a file's text as text");
  }
  // Each opening tag that carries data-row-step.
  for (const match of text.matchAll(/<[A-Za-z][\w.]*\b(?:[^>"'{]|"[^"]*"|'[^']*'|\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\})*\bdata-row-step\b(?:[^>"'{]|"[^"]*"|'[^']*'|\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\})*>/g)) {
    steps += 1;
    const tag = match[0];
    if (/(?<![\w-])disabled\b/.test(tag)) hit(file, text, match.index, 'a row step is aria-disabled, never disabled');
    else if (!/\baria-disabled=/.test(tag)) hit(file, text, match.index, 'a row step has no aria-disabled');
  }
}
// Across web/src/: an href built from data, and the ways out the policy
// can't stop.
for (const file of srcFiles) {
  const text = readFileSync(file, 'utf8');
  for (const match of text.matchAll(/\bhref\s*=\s*\{|\.href\s*=(?!=)|setAttribute\(\s*['"]href['"]/g)) {
    const line = text.slice(text.lastIndexOf('\n', match.index) + 1, text.indexOf('\n', match.index));
    // A JSX string, `href={'…'}`, holds no data.
    if (/\bhref\s*=\s*\{\s*(['"])[^'"`$]*\1\s*\}/.test(line)) continue;
    const allow = HREFS.find((each) => file.endsWith(`/frame/${each.file}`) && line.includes(each.text));
    if (allow) allowed.add(`${allow.file}: ${allow.text}`);
    else hit(file, text, match.index, "an href built from data: a file's or a link's text can't choose where a link goes (name it in HREFS, with why, if it can't be)");
  }
  for (const match of text.matchAll(RTC)) {
    // first.ts names each in its list of what it deletes.
    if (file === first && text[match.index - 1] === "'") continue;
    hit(file, text, match.index, "a WebRTC connection reaches another host whatever the policy says: Tycho never makes one (src/first.ts deletes it)");
  }
  for (const match of text.matchAll(/\b(?:window|globalThis|self|top|parent|opener)\s*\.\s*open\s*\(|(?<![\w.$])open\(|\[\s*['"`]open['"`]\s*\]|\{[^{}]*\bopen\b[^{}]*\}\s*=\s*(?:window|globalThis|self|top|parent)\b/g)) {
    hit(file, text, match.index, 'a window opened by script: no policy stops it; a link the visitor presses is the one way to another page');
  }
  for (const match of text.matchAll(/\b(?:contentWindow|contentDocument)\b|createElement\(\s*['"`]iframe['"`]|<iframe\b|\b(?:window|globalThis|self)\s*\.\s*frames\b/gi)) {
    hit(file, text, match.index, "a frame made or reached by script: a fresh frame's realm has WebRTC's constructors whole (src/first.ts deletes the page's alone)");
  }
  for (const match of text.matchAll(/(?<![\w$])location\s*=(?!=)|\blocation\s*\.\s*(?:href|protocol|host|hostname|port|pathname|search|hash)\s*=(?!=)|\blocation\s*\.\s*(?:assign|replace|reload)\s*\(|\[\s*['"`]location['"`]\s*\]\s*=(?!=)/g)) {
    hit(file, text, match.index, "the page navigated by script: no policy stops it (the page's address changes by history.replaceState alone)");
  }
}
// The deletion itself, and that it runs first.
const firstText = readFileSync(first, 'utf8');
for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'mozRTCPeerConnection']) {
  if (!firstText.includes(`'${name}'`)) hits.push(`${relative(root, first)}: doesn't delete ${name}`);
}
if (!/^(?:\/\/[^\n]*\n)*import '\.\/first\.ts';/.test(readFileSync(join(src, 'main.ts'), 'utf8'))) {
  hits.push(`${relative(root, join(src, 'main.ts'))}: its first import isn't './first.ts', so another module could run before WebRTC is taken away`);
}

// One path: `command(` and `pivot(` called through a property only in
// core.ts' `sendCommand`, anywhere in web/src/ (main.ts's probe included).
const core = join(frame, 'core.ts');
for (const file of srcFiles) {
  const text = readFileSync(file, 'utf8');
  const own = file === core ? /export function sendCommand\([^]*?\n\}/.exec(text) : null;
  for (const match of text.matchAll(/\.(?:command|pivot)\s*\(/g)) {
    if (own && match.index >= own.index && match.index < own.index + own[0].length) continue;
    hit(file, text, match.index, "an action sent around `sendCommand`: every command goes through core.ts' one path");
  }
}
// The page's calls: `App`'s members against the rule's list.
const coreText = readFileSync(core, 'utf8');
const appBody = /export interface App \{([^]*?)\n\}/.exec(coreText)?.[1] ?? '';
const calls = new Set([...appBody.matchAll(/^ {2}([a-z_]+)\??:/gm)].map((match) => match[1]!));
const rule = join(root, '.claude', 'rules', 'tycho', 'command.md');
const listed = new Set(
  (/\n## One path\n([^]*?)(?=\n## |$)/.exec(readFileSync(rule, 'utf8'))?.[1] ?? '')
    .split('\n')
    .flatMap((line) => [.../^- \*\*(.+?):?\*\*/.exec(line)?.[1]?.matchAll(/`([a-z_]+)`/g) ?? []].map((match) => match[1]!)),
);
if (calls.size === 0) hits.push(`${relative(root, core)}: no \`App\` interface found; update page-rules.ts`);
for (const call of calls) if (!listed.has(call)) hits.push(`${relative(root, rule)}: the page's call \`${call}\` (core.ts' App) isn't in "One path": read what it takes from the page and list it`);
for (const name of listed) if (!calls.has(name)) hits.push(`${relative(root, rule)}: "One path" lists \`${name}\`, which core.ts' App doesn't have: take it out`);

// The kept views' store: `localStorage` named in kept.ts alone.
const store = join(frame, 'kept.ts');
for (const file of srcFiles) {
  if (file === store) continue;
  const text = readFileSync(file, 'utf8');
  for (const match of text.matchAll(/\blocalStorage\b/g)) {
    hit(file, text, match.index, "the page's storage touched outside src/frame/kept.ts, the one module that stores what the app hands it");
  }
}

// The rule holds nothing if the steps moved or were renamed: say so.
if (steps === 0) hits.push(`${relative(root, frame)}: no element with data-row-step found; update page-rules.ts with the Row tab's steps`);
for (const each of HREFS) {
  if (!allowed.has(`${each.file}: ${each.text}`)) hits.push(`${relative(root, join(frame, each.file))}: HREFS names \`${each.text}\`, which isn't there: take it out of page-rules.ts`);
}

if (hits.length > 0) {
  console.error(hits.join('\n'));
  console.error(`\n${hits.length} break(s) of the page's rules (each rule's why: this script's header).`);
  process.exit(1);
}
console.log(`page-rules: no scrollIntoView or HTML sink in web/src/frame/; ${steps} row steps aria-disabled; ${allowed.size} hrefs from an expression, each named; no WebRTC, frame, window opened, or navigation by script in web/src/, WebRTC deleted first; one path for an action, ${calls.size} page calls listed; localStorage in kept.ts alone`);
