// Prints a Grok Build session's transcript from its folder on disk
// (~/.grok/sessions/<project>/<session>/chat_history.jsonl), as the agent
// sheets hold it (replies/): what it thought (the summaries it keeps) and
// said, and each tool call with its result cut short, a screenshot left as a
// line, the browser's tab list left out, a home directory's path written as ~.
// Usage: node grok-transcript.mjs <session folder> [cut]
import { readFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';

const cut = Number(process.argv[3] ?? 260);
const tidy = (text) => text.replaceAll(homedir(), '~').replace(/\/Users\/[^/\s"'\\]+/g, '~').replace(/\/var\/folders\/[^/\s"']+\/[^/\s"']+\/T\//g, '(a temp folder)/').replaceAll(userInfo().username, 'user');
const short = (text) => {
  const line = tidy(text).replace(/\n/g, ' ⏎ ');
  return line.length > cut ? `${line.slice(0, cut)}…` : line;
};
const textOf = (content) => (typeof content === 'string' ? content : (content ?? []).map((part) => part.text ?? '').join('\n'));

let calls = 0;
let shots = 0;
const numbers = new Map();
const tabs = new Set();
const out = [];
for (const line of readFileSync(`${process.argv[2]}/chat_history.jsonl`, 'utf8').split('\n')) {
  if (!line.trim()) continue;
  const entry = JSON.parse(line);
  if (entry.type === 'system' || entry.synthetic_reason) continue;
  if (entry.type === 'user') {
    const text = textOf(entry.content);
    if (text.includes('<user_query>')) out.push(`\n## USER: ${tidy(text.trim())}\n`);
  } else if (entry.type === 'reasoning') {
    const text = textOf(entry.summary).trim();
    if (text) out.push(`\n## THINKS: ${tidy(text)}\n`);
  } else if (entry.tool_calls || entry.type === 'assistant') {
    if (entry.content?.trim()) out.push(`\n## SAYS: ${tidy(entry.content.trim())}\n`);
    for (const call of entry.tool_calls ?? []) {
      let input = call.arguments;
      let name = call.name;
      try {
        const parsed = JSON.parse(call.arguments);
        if (name === 'use_tool') {
          name = String(parsed.tool_name ?? parsed.name ?? name).replace(/^.*__/, '');
          const inner = parsed.tool_input ?? parsed;
          input = inner.code ?? JSON.stringify(inner);
        } else input = parsed.command ?? JSON.stringify(parsed);
      } catch {}
      numbers.set(call.id, ++calls);
      if (/list_tabs|tabs\b/.test(String(input))) tabs.add(call.id);
      out.push(`[${calls}] ${name}: ${tidy(String(input))}`);
    }
  } else if (entry.type === 'tool_result') {
    const n = numbers.get(entry.tool_call_id);
    const text = String(entry.content ?? '');
    if (entry.images?.length) {
      shots += entry.images.length;
      out.push(`   -> [${n}] (${entry.images.length === 1 ? 'an image' : `${entry.images.length} images`}) ${short(text)}`);
    } else if (/'targetId'|"targetId"/.test(text) || (tabs.has(entry.tool_call_id) && /https?:\/\/(?!localhost)/.test(text))) out.push(`   -> [${n}] (the browser's tab list, left out)`);
    else out.push(`   -> [${n}] ${short(text)}`);
  }
}
process.stdout.write(`${out.join('\n')}\n`);
console.error(`${calls} tool calls, ${shots} images`);
