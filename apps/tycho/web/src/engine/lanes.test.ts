// The lanes, natively: queries run slice by slice on a fake worker, which
// fails a write that commits (its last slice) while another query that
// mentions its database is in DuckDB, paused between its slices: the wedge
// the lanes keep DuckDB-Wasm out of. Run by `just tycho lint`.
// Usage: node --test apps/tycho/web/src/engine/lanes.test.ts

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Lanes, mentions, writesTo } from './lanes.ts';
import { markOf } from './stream.ts';

interface Query {
  name: string;
  sql: string;
  slices: number;
  background?: boolean;
}

/** A fake worker over one `Lanes`: each query's slices in order, a tick
 *  between them, each slice logged as its query's name and number (`build:2`). */
function worker() {
  const lanes = new Lanes();
  const log: string[] = [];
  const inDuckDB = new Set<Query>();
  const run = (query: Query) =>
    lanes.run({ background: query.background ?? false, sql: query.sql, signal: new AbortController().signal }, async (between) => {
      await between();
      inDuckDB.add(query);
      try {
        const database = writesTo(query.sql);
        for (let slice = 0; slice < query.slices; slice++) {
          if (slice > 0) await between();
          if (database !== null && slice === query.slices - 1)
            for (const other of inDuckDB)
              if (other !== query && mentions(other.sql, database)) throw new Error(`${query.name} committed while ${other.name} was paused`);
          log.push(`${query.name}:${slice}`);
          await new Promise((resolve) => setTimeout(resolve, 1));
        }
      } finally {
        inDuckDB.delete(query);
      }
    });
  return { run, log };
}

const ticks = (n: number) => new Promise((resolve) => setTimeout(resolve, n));
/** Every one of `runs` answers within a second, or the lanes hold each other. */
const all = (runs: Promise<unknown>[]) => Promise.race([Promise.all(runs), ticks(1000).then(() => Promise.reject(new Error('no answer in 1 s: the lanes hold each other')))]);
const after = (log: string[], later: string, earlier: string) => log.indexOf(later) > log.indexOf(earlier) && log.includes(earlier);

const INDEX_READ = 'SELECT * FROM (SELECT __seiza_row FROM tycho_view.v0 WHERE rowid < 1024) i JOIN (SELECT 1) s ON true';

test('a write names the database it checkpoints', () => {
  assert.equal(writesTo('CREATE TABLE tycho_view.v1 AS SELECT 1'), 'tycho_view');
  assert.equal(writesTo('  DROP TABLE IF EXISTS "tycho_view".v1'), 'tycho_view');
  assert.equal(writesTo('CREATE SCHEMA IF NOT EXISTS tycho_csv.f3'), 'tycho_csv');
  assert.equal(writesTo('DROP SCHEMA IF EXISTS tycho_csv.f3 CASCADE'), 'tycho_csv');
  assert.equal(writesTo('CREATE TABLE tycho_csv.f1.c0 AS SELECT * FROM read_csv(...)'), 'tycho_csv');
  assert.equal(writesTo('CHECKPOINT tycho_view'), 'tycho_view');
  assert.equal(writesTo('/* a build */ -- its copy\n(CREATE TABLE tycho_view.x AS SELECT 1)'), 'tycho_view');
  assert.equal(writesTo('WITH s AS (SELECT 1) INSERT INTO tycho_view.t SELECT * FROM s'), 'tycho_view');
  assert.equal(writesTo('CHECKPOINT'), '');
  assert.equal(writesTo('CREATE TABLE t AS SELECT 1'), '');
  assert.equal(writesTo('SELECT 1'), null);
  assert.equal(writesTo('WITH m AS MATERIALIZED (SELECT 1) SELECT * FROM m'), null);
  assert.equal(writesTo(INDEX_READ), null);
});

test('a query mentions a database by its name, quoted or not, never a longer one', () => {
  assert.ok(mentions(INDEX_READ, 'tycho_view'));
  assert.ok(mentions('SELECT * FROM "tycho_view"."v0"', 'tycho_view'));
  assert.ok(mentions("SELECT * FROM pragma_storage_info('tycho_view.v2')", 'tycho_view'));
  assert.ok(!mentions('SELECT * FROM my_tycho_view.v0', 'tycho_view'));
  assert.ok(!mentions("SELECT * FROM read_parquet('tycho/file-1.parquet')", 'tycho_view'));
  assert.ok(mentions('SELECT 1', ''));
});

test("a write's commit waits for a reader paused between its slices", async () => {
  const { run, log } = worker();
  const read = run({ name: 'read', sql: INDEX_READ, slices: 6 });
  await ticks(2);
  const build = run({ name: 'build', sql: 'CREATE TABLE tycho_view.v1 AS SELECT 1', slices: 3 });
  await all([read, build]);
  assert.ok(after(log, 'build:2', 'read:5'), log.join(' '));
});

test('a background reader paused for the foreground is let finish before a write commits', async () => {
  const { run, log } = worker();
  const read = run({ name: 'read', sql: INDEX_READ, slices: 4, background: true });
  await ticks(2);
  const build = run({ name: 'build', sql: 'CREATE TABLE tycho_view.v1 AS SELECT 1', slices: 3 });
  await all([read, build]);
  assert.ok(after(log, 'build:2', 'read:3'), log.join(' '));
});

test("a background reader, a write parked behind it, and a foreground reader held by the write: none waits on the others for good", async () => {
  const { run } = worker();
  const background = run({ name: 'read', sql: INDEX_READ, slices: 4, background: true });
  await ticks(2);
  const drop = run({ name: 'drop', sql: 'DROP TABLE IF EXISTS tycho_view.v1', slices: 1 });
  await ticks(1);
  const page = run({ name: 'page', sql: INDEX_READ, slices: 2 });
  await all([background, drop, page]);
});

test('a drop waiting for a streamed query holds back no read, and still waits for it', async () => {
  const { run, log } = worker();
  const sheet = run({ name: 'sheet', sql: `${markOf(1)}${INDEX_READ}`, slices: 30, background: true });
  await ticks(3);
  const drop = run({ name: 'drop', sql: 'DROP TABLE IF EXISTS tycho_view.v1', slices: 1 });
  await ticks(3);
  const page = run({ name: 'page', sql: INDEX_READ, slices: 2 });
  await all([sheet, drop, page]);
  assert.ok(after(log, 'sheet:29', 'page:1'), log.join(' '));
  assert.ok(after(log, 'drop:0', 'sheet:29'), log.join(' '));
});

test('a drop waiting for a build holds back no read: reads go on beside the build', async () => {
  const { run, log } = worker();
  const build = run({ name: 'build', sql: 'CREATE TABLE tycho_view.v1 AS SELECT 1', slices: 30 });
  await ticks(3);
  const drop = run({ name: 'drop', sql: 'DROP TABLE IF EXISTS tycho_view.v0', slices: 1 });
  await ticks(3);
  const page = run({ name: 'page', sql: INDEX_READ, slices: 2 });
  await all([build, drop, page]);
  assert.ok(after(log, 'build:29', 'page:1'), `the read waited for the build: ${log.join(' ')}`);
  assert.ok(after(log, 'drop:0', 'build:29'), `the drop overlapped the build: ${log.join(' ')}`);
});

test('a write parked for readers holds back new readers of its database, not others', async () => {
  const { run, log } = worker();
  const first = run({ name: 'read', sql: INDEX_READ, slices: 6 });
  await ticks(2);
  const drop = run({ name: 'drop', sql: 'DROP TABLE IF EXISTS tycho_view.v1', slices: 1 });
  await ticks(1);
  const second = run({ name: 'second', sql: INDEX_READ, slices: 2 });
  const file = run({ name: 'file', sql: "SELECT * FROM read_parquet('tycho/file-1.parquet')", slices: 2 });
  await all([first, drop, second, file]);
  assert.ok(after(log, 'second:0', 'drop:0'), `the new reader went ahead of the parked write: ${log.join(' ')}`);
  assert.ok(after(log, 'drop:0', 'file:1'), `a read of another database waited: ${log.join(' ')}`);
});

test('a background query runs only while no foreground query is in DuckDB', async () => {
  const { run, log } = worker();
  const foreground = run({ name: 'foreground', sql: 'SELECT 1', slices: 4 });
  await ticks(1);
  const background = run({ name: 'background', sql: 'SELECT 2', slices: 2, background: true });
  await all([foreground, background]);
  assert.ok(after(log, 'background:0', 'foreground:3'), log.join(' '));
});

test("a cancel frees a write parked behind a reader, and the reader's database is free after", async () => {
  const lanes = new Lanes();
  // A reader that holds DuckDB (started, then paused) until it's let go.
  let letGo: () => void = () => {};
  const held = new Promise<void>((resolve) => (letGo = resolve));
  const reader = lanes.run({ background: false, sql: INDEX_READ, signal: new AbortController().signal }, async (between) => {
    await between();
    await held;
  });
  await ticks(1);
  const cancel = new AbortController();
  let slices = 0;
  const parked = lanes.run({ background: false, sql: 'DROP TABLE IF EXISTS tycho_view.v1', signal: cancel.signal }, async (between) => {
    await between();
    slices++;
  });
  await ticks(2);
  assert.equal(slices, 0, 'the write ran past a paused reader');
  cancel.abort();
  await assert.rejects(Promise.race([parked, ticks(100).then(() => 'still parked')]), { name: 'AbortError' });
  assert.equal(slices, 0, 'the canceled write ran');
  letGo();
  await reader;
  const next = lanes.run({ background: false, sql: 'DROP TABLE IF EXISTS tycho_view.v2', signal: new AbortController().signal }, async (between) => {
    await between();
    return 'ran';
  });
  assert.equal(await Promise.race([next, ticks(100).then(() => 'held')]), 'ran');
});
