// Turns a reply sheet (replies/, one reply under each "===== n. question"
// line) into the cases paste.mjs reads, one a reply, in the chat's order.
// Usage: node sheet.mjs replies/again/claude-web-gcat.txt > cases.json
import { readFileSync } from 'node:fs';

const sheet = readFileSync(process.argv[2], 'utf8');
const cases = [];
for (const part of sheet.split(/^===== /m).slice(1)) {
  const [head, ...rest] = part.split('\n');
  const id = head.match(/^(\d+)\./)?.[1];
  if (!id) continue;
  cases.push({ id: Number(id), text: rest.join('\n').trim() });
}
process.stdout.write(JSON.stringify(cases, null, 1));
