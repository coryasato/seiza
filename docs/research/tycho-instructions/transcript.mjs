// Prints a Claude Code session's transcript from its file on disk, as the
// agent sheets hold it (replies/): what was said, and each tool call with its
// result cut at 1,500 characters, a home directory's path written as ~.
// Usage: node transcript.mjs <session.jsonl> [cut]
import { readFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';

const cut = Number(process.argv[3] ?? 1500);
const tidy = (text) => text.replaceAll(homedir(), '~').replace(/\/Users\/[^/\s"']+/g, '~').replace(/\/var\/folders\/[^/\s"']+\/[^/\s"']+\/T\//g, '(a temp folder)/').replaceAll(userInfo().username, 'user');
const short = (text) => {
  const line = tidy(text).replace(/\n/g, ' ⏎ ');
  return line.length > cut ? `${line.slice(0, cut)}…` : line;
};
const textOf = (content) =>
  typeof content === 'string'
    ? content
    : (content ?? []).map((part) => (part.type === 'text' ? part.text : part.type === 'image' ? '(an image)' : '')).join('\n');

let calls = 0;
const out = [];
for (const line of readFileSync(process.argv[2], 'utf8').split('\n')) {
  if (!line.trim()) continue;
  const entry = JSON.parse(line);
  const content = entry.message?.content;
  if (entry.isMeta || !content) continue;
  if (entry.type === 'user' && typeof content === 'string') out.push(`\n## USER: ${tidy(content)}\n`);
  else if (entry.type === 'user')
    for (const part of content) {
      if (part.type === 'text') out.push(`\n## USER: ${tidy(part.text)}\n`);
      if (part.type === 'tool_result') out.push(`   -> ${short(textOf(part.content))}\n`);
    }
  else if (entry.type === 'assistant')
    for (const part of content) {
      if (part.type === 'text' && part.text.trim()) out.push(`\n## SAYS: ${tidy(part.text)}\n`);
      if (part.type === 'tool_use') {
        const input = part.input?.code ?? part.input?.command ?? JSON.stringify(part.input);
        out.push(`[${++calls}] ${part.name.replace(/^mcp__.*__/, '')}: ${tidy(String(input))}`);
      }
    }
}
process.stdout.write(`${out.join('\n')}\n`);
console.error(`${calls} tool calls`);
