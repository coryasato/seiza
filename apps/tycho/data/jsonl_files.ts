// Builds the large JSON Lines test files, for a JSON Lines file's limits
// (`perf/jsonl-limits.ts`): DuckDB's memory a byte of file, the time to the
// first rows and the last, a chunk's time. Generated on native DuckDB into
// `drop/` (gitignored, about 4.5 GB): the same bytes from the same DuckDB
// and the same asteroid files.
//
// Three shapes, each at 100 MB and at 1 GB of JSON Lines (and at 4 GB only
// when an argument names that size: `text-4g` is read whole, just under the
// load's limit, and joined to `text-1g` it stops there
// (`.claude/rules/tycho/jsonl.md`); a bare `4g` writes all three shapes,
// 12 GB; a shape's name alone writes its two smaller files). A file whose
// source runs out first (the flat shape's asteroid rows) is shorter than its
// size, and its entry records the rows written:
// - `flat`: the asteroid rows (`fixtures/asteroids.csv` for the small one,
//   `drop/asteroids-x6.csv` for the large), eighteen flat keys, a missing
//   value written as `null`; and the same rows as a CSV beside each
//   (`flat-<size>.csv`), so a JSON Lines file's memory and time are read
//   against a CSV's of the same rows.
// - `text`: an evaluation log's long text: an id, a model, a prompt and a
//   reply of 40 to 440 words each from a vocabulary of 5,000 made-up words
//   (the common ones far more often), a score, a latency, and a time; and
//   the same rows as a CSV beside each (`text-<size>.csv`), for how DuckDB
//   compacts a CSV's long text as it loads.
// - `embeddings`: an id, a label, and a list of 768 floats, seven decimals
//   (`nested_files.ts`' embeddings, more rows).
//
// Each file's rows, bytes, and SHA-256 go into MANIFEST.json, under `drop/`.
// Needs `just tycho drop-files` (the asteroid files).
//
// Usage: node apps/tycho/data/jsonl_files.ts [name-substring…]

import { createHash } from 'node:crypto';
import { createReadStream, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';

const dataDir = dirname(fileURLToPath(import.meta.url));
const manifestPath = join(dataDir, 'MANIFEST.json');
const only = process.argv.slice(2);
const wanted = (name: string) => only.length === 0 || only.some((part) => name.includes(part));
const sql = (text: string) => text.replaceAll("'", "''");
async function sha256(path: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk as Buffer);
  return hash.digest('hex');
}

const SIZES = { '100m': 100_000_000, '1g': 1_000_000_000, '4g': 4_000_000_000 } as const;
/** Rows a size is estimated from. */
const TRIAL_ROWS = 2_000;
const WORDS = "['alpha', 'bravo', 'charlie', 'delta', 'echo', 'foxtrot', 'golf', 'hotel']";
const VOCABULARY = 5_000;
/** `words` made-up words, the common ones far more often (a square's skew). */
const prose = (seed: string) =>
  `array_to_string(list_transform(range(40 + (hash(i, '${seed}n') % 400)::INTEGER), lambda k: getvariable('vocabulary')[1 + (pow((hash(i, k, '${seed}') % 100000) / 100000.0, 2) * ${VOCABULARY})::INTEGER]), ' ')`;
const SHAPES: Record<string, { select: (size: keyof typeof SIZES, rows: number) => string; source: string; needs?: (size: keyof typeof SIZES) => string }> = {
  flat: {
    needs: (size) => join(dataDir, size === '100m' ? 'fixtures/asteroids.csv' : 'drop/asteroids-x6.csv'),
    select: (size, rows) => `SELECT * FROM read_csv('${sql(join(dataDir, size === '100m' ? 'fixtures/asteroids.csv' : 'drop/asteroids-x6.csv'))}', delim = ',', quote = '"', escape = '"', header = true, sample_size = -1) LIMIT ${rows}`,
    source: "the asteroid CSV's first rows, eighteen flat keys",
  },
  text: {
    select: (_, rows) =>
      `SELECT i AS id, 'model-' || (hash(i, 'm') % 6)::VARCHAR AS model, ${prose('p')} AS prompt, ${prose('r')} AS reply, round((hash(i, 's') % 1000) / 1000.0, 3) AS score, (hash(i, 'l') % 30000)::BIGINT AS latency_ms, (TIMESTAMP '2026-01-01 00:00:00' + to_seconds((hash(i, 't') % 31536000)::BIGINT)) AS at FROM range(${rows}) r(i)`,
    source: `generated: an id, a model, a prompt and a reply of 40 to 440 words each from ${VOCABULARY.toLocaleString('en-US')} made-up words, a score, a latency, a time`,
  },
  embeddings: {
    select: (_, rows) => `SELECT i AS id, ${WORDS}[1 + (hash(i, 'label') % 8)::INTEGER] AS label, list_transform(range(768), lambda k: round(sin(i * 131 + k), 7)::FLOAT) AS embedding FROM range(${rows}) r(i)`,
    source: 'generated: an id, a label, and a list of 768 floats',
  },
};

const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>;
const db = await (await DuckDBInstance.create(':memory:')).connect();
const version = String((await (await db.run('SELECT version()')).getRows())[0]![0]);
mkdirSync(join(dataDir, 'drop'), { recursive: true });
// The vocabulary: each word one to three syllables, by its number.
await db.run(
  `SET VARIABLE vocabulary = (SELECT list(array_to_string(list_transform(range(1 + (hash(w, 'n') % 3)::INTEGER), lambda s: 'bcdfghjklmnprstvwxyz'[1 + (hash(w * 7 + s, 'c') % 20)::INTEGER] || 'aeiou'[1 + (hash(w * 7 + s, 'v') % 5)::INTEGER] || ['', '', 'n', 'r', 's', 'l'][1 + (hash(w * 7 + s, 'e') % 6)::INTEGER]), '') ORDER BY w) FROM range(${VOCABULARY}) v(w))`,
);
const one = async (text: string) => (await (await db.run(text)).getRows())[0]![0];

for (const [shape, { select, source, needs }] of Object.entries(SHAPES)) {
  for (const [size, target] of Object.entries(SIZES) as [keyof typeof SIZES, number][]) {
    const name = `drop/${shape}-${size}.jsonl`;
    // A 4 GB file is written only when an argument names its size (`4g`,
    // `text-4g`): a load just under its memory limit. A shape's
    // name alone (`flat`) writes its 100 MB and 1 GB files.
    if (!wanted(name) || (size === '4g' && !only.some((part) => part.includes('4g') && name.includes(part)))) continue;
    const from = needs?.(size);
    if (from && !existsSync(from)) throw new Error(`${from} isn't there: run \`just tycho drop-files\` first`);
    const started = Date.now();
    // A row's bytes, from a trial of the first rows.
    const trial = Number(await one(`SELECT sum(strlen(CAST(to_json(t) AS VARCHAR)) + 1) FROM (${select(size, TRIAL_ROWS)}) t`));
    const asked = Math.floor(target / (trial / TRIAL_ROWS));
    const path = join(dataDir, name);
    // The rows the COPY wrote: a source with fewer rows than asked for (the
    // asteroid CSV under a large target) writes them all and stops short.
    const rows = Number(await one(`COPY (${select(size, asked)}) TO '${sql(path)}' (FORMAT json)`));
    if (rows < asked) console.log(`${name}: its source ran out at ${rows.toLocaleString('en-US')} of the ${asked.toLocaleString('en-US')} rows its size asked for`);
    const wrote = async (name: string, writer: string) => {
      const path = join(dataDir, name);
      const bytes = statSync(path).size;
      manifest[name] = { rows, bytes, sha256: await sha256(path), source: `${source}; ${rows.toLocaleString('en-US')} rows`, writer: `DuckDB ${version}, ${writer}` };
      console.log(`${name}: ${rows.toLocaleString('en-US')} rows, ${(bytes / 1e6).toFixed(1)} MB, ${((Date.now() - started) / 1000).toFixed(1)} s`);
    };
    await wrote(name, 'JSON Lines');
    if (shape !== 'embeddings') {
      const twin = name.replace('.jsonl', '.csv');
      await db.run(`COPY (${select(size, asked)}) TO '${sql(join(dataDir, twin))}' (FORMAT csv, HEADER)`);
      await wrote(twin, 'CSV');
    }
  }
}
writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
