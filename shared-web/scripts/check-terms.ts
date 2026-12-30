// Fails if milestone vocabulary appears in a file that describes the current
// state (root CLAUDE.md, "Docs: one home per fact"). Milestone IDs (M<n>,
// "part <A-G>") belong only in planning and history files; code, CLAUDE.md,
// READMEs, justfiles, and budgets text say what a thing is, not which
// milestone built it.
//
// Usage: node shared-web/scripts/check-terms.ts   (from anywhere in the repo)
// Checks every file git tracks or would track (untracked but not ignored:
// new files are checked before they're added) of these kinds: *.rs, *.ts, *.sql, *.toml, *.py,
// *.html, *.css, justfiles, CLAUDE.md, README.md, apps/<app>/perf/
// budgets.json, and the reference docs in any docs/ directory, its
// subdirectories included (data.md, research/<goal>.md, …). Skips
// docs/templates/ (their M<n> placeholders are on purpose) and docs/private/. PLAN.md, milestones.md, LESSONS.md,
// DECISIONS.md, decisions-archive.md, and perf/results/ are never checked: they are history.
// A part's ID alone (a letter A-G and a number, or a check's, with "-n")
// counts too. Exceptions: CPU names ("Apple M1")
// and SVG path data (d="M12 2v2"); and a cell's address in a file about
// workbooks (`WORKBOOKS`).
// Prints each hit as file:line: text and exits 1.

import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { basename, extname } from 'node:path';

const root = execFileSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim();
const files = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'], { cwd: root, encoding: 'utf8' })
  .split('\0')
  .filter(Boolean);

const CODE_EXTENSIONS = new Set(['.rs', '.ts', '.sql', '.toml', '.py', '.html', '.css']);
/** The docs/ files that are history or planning; the rest are reference docs. */
const HISTORY_DOCS = new Set(['milestones.md', 'LESSONS.md', 'DECISIONS.md', 'decisions-archive.md']);
const SKIPPED = [/(^|\/)docs\/templates\//, /(^|\/)docs\/private\//, /(^|\/)node_modules\//];

function isChecked(file: string): boolean {
  if (SKIPPED.some((pattern) => pattern.test(file))) return false;
  const name = basename(file);
  if (name === 'CLAUDE.md' || name === 'README.md') return true;
  if (/^\.claude\/rules\/.+\.md$/.test(file)) return true;
  if (/^apps\/[^/]+\/perf\/budgets\.json$/.test(file)) return true;
  if (/(^|\/)docs\/.+\.md$/.test(file)) return !HISTORY_DOCS.has(name);
  if (name === 'justfile' || name.endsWith('.justfile')) return true;
  return CODE_EXTENSIONS.has(extname(name));
}

const MILESTONE = /\bM\d+\b|\bpart [A-G]\d*\b|\b[A-G]\d{1,2}(?:-\d+)?\b/;
// Text that looks like a milestone but isn't, removed before matching.
const EXCEPTIONS = [/\bApple M\d+\b/g, /\bd="[^"]*"/g];
/** Files about workbooks, where a letter and a number is a cell's address
 *  (its column, its row): a part's ID alone isn't looked for there. */
const WORKBOOKS = /(^|\/)(xlsx|tycho-excel)[^/]*(\/|$)/;
const IN_WORKBOOKS = /\bM\d+\b|\bpart [A-G]\d*\b/;

const hits: string[] = [];
for (const file of files.filter(isChecked)) {
  let text: string;
  try {
    text = readFileSync(`${root}/${file}`, 'utf8');
  } catch {
    continue; // tracked but missing from the working tree
  }
  text.split('\n').forEach((line, index) => {
    let rest = line;
    for (const exception of EXCEPTIONS) rest = rest.replace(exception, '');
    if ((WORKBOOKS.test(file) ? IN_WORKBOOKS : MILESTONE).test(rest)) hits.push(`${file}:${index + 1}: ${line.trim().slice(0, 160)}`);
  });
}

if (hits.length > 0) {
  console.error(hits.join('\n'));
  console.error(
    `\n${hits.length} milestone reference(s) outside the history files. ` +
      'Say what the thing is instead (root CLAUDE.md, "Docs: one home per fact").',
  );
  process.exit(1);
}
console.log('check-terms: no milestone references outside the history files');
