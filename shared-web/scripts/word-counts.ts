// Prints the word count of every CLAUDE.md and .claude/rules/ file under the
// paths given, as a report only: no cap, never a failure (root
// docs/DECISIONS.md, "Repo structure", 2026-12-04).
//
// Usage: node shared-web/scripts/word-counts.ts <path>...   (from the repo root)
// A path is a file (printed as is) or a directory (every CLAUDE.md under it;
// under .claude/rules/, every .md). Skips node_modules/. Words are runs of
// non-space characters, as `wc -w` counts them.

import { readFileSync, statSync } from 'node:fs';
import { basename, relative } from 'node:path';
import { walk } from './walk.ts';

const paths = process.argv.slice(2);
if (paths.length === 0) {
  console.error('usage: word-counts.ts <path>...');
  process.exit(2);
}

const isCounted = (file: string): boolean =>
  !/(^|\/)node_modules\//.test(file) && (basename(file) === 'CLAUDE.md' || (/(^|\/)\.claude\/rules\//.test(file) && file.endsWith('.md')));

const files = paths.flatMap((path) => (statSync(path).isDirectory() ? walk(path).filter(isCounted).sort() : [path]));
const counts = files.map((file) => ({ file: relative('.', file), words: readFileSync(file, 'utf8').split(/\s+/).filter(Boolean).length }));
const width = Math.max(...counts.map(({ words }) => String(words).length));
const total = counts.reduce((sum, { words }) => sum + words, 0);

console.log('word counts (a report, no cap):');
for (const { file, words } of counts) console.log(`  ${String(words).padStart(width)}  ${file}`);
console.log(`  ${String(total).padStart(width)}  total, ${counts.length} files`);
