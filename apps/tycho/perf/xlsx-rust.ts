// How a reader in Rust (`calamine`, `xlsx-rust/`) reads a workbook: every
// test workbook (`data/fixtures-src/xlsx/`) held to its cells written by
// hand by the judge DuckDB's extension is held to (`xlsx-judge.ts`), its
// sheets to their names and states. On native, and as a wasm module in a
// worker of a bare page in Chromium, Firefox, and WebKit. By hand; gates
// nothing (the notes, `docs/research/tycho-excel.md` at the repo root).
//
// `just tycho xlsx-rust` builds the module first.
//
// Usage: node apps/tycho/perf/xlsx-rust.ts [--browsers native,chromium,firefox,webkit]
//        [--case <regex>] [--quiet] [--out file] [--bin <the native build>]

import { execFileSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType } from '@playwright/test';
import { EXPECTED, headerOf } from '../data/xlsx-expected.ts';
import { judge, print } from './xlsx-judge.ts';

const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const DIR = join(import.meta.dirname, '../data/fixtures-src/xlsx');
const CRATE = join(import.meta.dirname, 'xlsx-rust');
const RAW = join(import.meta.dirname, 'results/raw');
const only = flag('case') ? new RegExp(flag('case')!) : null;
const quiet = process.argv.includes('--quiet');
const browsers = (flag('browsers') ?? 'native,chromium,firefox,webkit').split(',');
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const out = flag('out') ?? join(RAW, `xlsx-rust-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

type Read = (name: string, sheet?: string) => Promise<string>;
const WORKER = `import init, { read } from '/pkg/xlsx_rust.js';
const ready = init();
onmessage = async ({ data: [bytes, sheet] }) => {
  await ready;
  try { postMessage(read(bytes, sheet)); } catch (error) { postMessage(JSON.stringify({ error: error.message ?? String(error) })); }
};`;
const TYPE: Record<string, string> = { '.js': 'text/javascript', '.wasm': 'application/wasm', '.xlsx': 'application/octet-stream' };
async function inBrowser(name: string): Promise<{ read: Read; close(): Promise<void> }> {
  const server = createServer((req, res) => {
    const path = decodeURIComponent((req.url ?? '/').slice(1));
    if (path === '') return void res.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>xlsx</title>');
    if (path === 'worker.js') return void res.writeHead(200, { 'content-type': 'text/javascript' }).end(WORKER);
    const file = path.startsWith('pkg/') ? join(CRATE, path) : join(DIR, path);
    if (!existsSync(file)) return void res.writeHead(404).end();
    res.writeHead(200, { 'content-type': TYPE[extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file));
  });
  await new Promise<void>((done) => server.listen(0, 'localhost', done));
  const browser = await TYPES[name]!.launch();
  const page = await browser.newPage();
  await page.goto(`http://localhost:${(server.address() as AddressInfo).port}/`);
  await page.evaluate(() => void ((globalThis as { w?: Worker }).w = new Worker('/worker.js', { type: 'module' })));
  return {
    read: (file, sheet) =>
      page.evaluate(
        async ([file, sheet]) => {
          const bytes = new Uint8Array(await (await fetch(`/${file}`)).arrayBuffer());
          const worker = (globalThis as unknown as { w: Worker }).w;
          return new Promise<string>((done, failed) => {
            worker.onmessage = ({ data }) => done(data as string);
            worker.onerror = (event) => failed(new Error(event.message));
            worker.postMessage([bytes, sheet]);
          });
        },
        [file, sheet] as const,
      ),
    close: async () => {
      await browser.close();
      server.close();
    },
  };
}

for (const browser of browsers) {
  const engine =
    browser === 'native'
      ? { read: async (name: string, sheet?: string) => execFileSync(flag('bin') ?? join(CRATE, 'target/release/xlsx'), [join(DIR, name), ...(sheet ? [sheet] : [])], { encoding: 'utf8', maxBuffer: 1 << 28 }), close: async () => {} }
      : await inBrowser(browser);
  let wrong = 0;
  try {
    for (const [name, expected] of Object.entries(EXPECTED)) {
      if ((only && !only.test(name)) || !existsSync(join(DIR, name))) continue;
      const answer = JSON.parse(await engine.read(name, expected.sheet)) as { error?: string; sheets: string[]; rows: string[][]; merged: number[][] };
      if (answer.error !== undefined) {
        if (!quiet) console.log(`${name}: REFUSED ${answer.error}`);
        record({ browser, name, error: answer.error });
        continue;
      }
      const verdict = judge(expected, answer.rows, 0, headerOf(name));
      const sheets = JSON.stringify(answer.sheets) === JSON.stringify(expected.sheets);
      const [first, ...rest] = print(verdict);
      if (rest.some((line) => line.startsWith('!')) || !sheets) wrong += 1;
      if (!quiet) console.log([`${name}: ${first}${sheets ? '' : `; ! sheets ${JSON.stringify(answer.sheets)}`}${answer.merged.length ? `; merged ${JSON.stringify(answer.merged)}` : ''}`, ...rest.map((line) => `    ${line}`)].join('\n'));
      record({ browser, name, sheets: answer.sheets, ...verdict });
    }
    console.log(`${browser}: ${wrong} workbooks with a cell or a sheet not right`);
  } finally {
    await engine.close();
  }
}
