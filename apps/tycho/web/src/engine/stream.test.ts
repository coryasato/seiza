// The stream's fragment, natively: run over a fake worker whose DuckDB
// answers a query's batches as DuckDB-Wasm's does, one a request, and a fake
// engine that asks for the next at each answer. Run by `just tycho lint`.
// Usage: node --test apps/tycho/web/src/engine/stream.test.ts

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { AHEAD, AHEAD_BYTES, openStream, STREAM_SOURCE, streamed, type Streamed } from './stream.ts';
import type { Attached } from './worker.ts';

type Message = { messageId?: number; requestId?: number; type?: string; data?: unknown };

/** A port the fragment posts to: what it heard, and its answers. */
class Port {
  heard: Streamed[] = [];
  closed = false;
  onmessage: (() => void) | null = null;
  postMessage(message: Streamed) {
    this.heard.push(message);
  }
  close() {
    this.closed = true;
  }
}

/** DuckDB's worker with the fragment in it: `send` a message of the page's,
 *  `answers` what the page heard back, `started` each query as DuckDB was
 *  asked it. */
function worker() {
  const listeners: ((event: { data: unknown; stopImmediatePropagation(): void }) => void)[] = [];
  const answers: Message[] = [];
  const started: unknown[][] = [];
  const self = {
    addEventListener: (_: string, listener: (typeof listeners)[number]) => void listeners.push(listener),
    postMessage: (message: Message) => void answers.push(message),
  };
  new Function('self', STREAM_SOURCE)(self);
  const send = (data: unknown) => {
    let kept = false;
    for (const listener of listeners) listener({ data, stopImmediatePropagation: () => (kept = true) });
    const asked = data as Message;
    if (!kept && asked.type === 'START_PENDING_QUERY') started.push(asked.data as unknown[]);
    return kept;
  };
  const at = { worker: { postMessage: (message: unknown) => void send(message) }, ended: false, waits: new Set() } as unknown as Attached;
  /** DuckDB's answer to request `requestId`. */
  const duckdb = (requestId: number, type: string, data: unknown) => self.postMessage({ requestId, type, data });
  return { send, answers, started, at, duckdb };
}

const batch = (n: number) => new Uint8Array([n]);

test('a marked query is streamed to its port, the page hearing that none is ready', () => {
  const { send, answers, started, at, duckdb } = worker();
  const port = new Port();
  const { mark } = openStream(at, port as unknown as MessagePort);
  assert.ok(streamed(`${mark}SELECT 1`));
  assert.ok(!streamed('SELECT 1'));
  send({ messageId: 1, type: 'START_PENDING_QUERY', data: [7, `${mark}SELECT 1`, false] });
  assert.equal(started[0]![2], true);
  duckdb(1, 'QUERY_RESULT_HEADER_OR_NULL', null);
  send({ messageId: 2, type: 'POLL_PENDING_QUERY', data: 7 });
  duckdb(2, 'QUERY_RESULT_HEADER_OR_NULL', batch(9));
  send({ messageId: 3, type: 'FETCH_QUERY_RESULTS', data: 7 });
  duckdb(3, 'QUERY_RESULT_CHUNK', batch(1));
  send({ messageId: 4, type: 'FETCH_QUERY_RESULTS', data: 7 });
  duckdb(4, 'QUERY_RESULT_CHUNK', new Uint8Array());
  assert.deepEqual(port.heard, [{ schema: batch(9) }, { batch: batch(1) }, { end: true }]);
  assert.deepEqual(
    answers.map(({ data }) => data),
    [null, batch(9), null, new Uint8Array()],
  );
});

test("another query's answers are its own, before, beside, and after on the same connection", () => {
  const { send, answers, started, at, duckdb } = worker();
  const port = new Port();
  const { mark } = openStream(at, port as unknown as MessagePort);
  send({ messageId: 1, type: 'START_PENDING_QUERY', data: [7, `${mark}SELECT 1`, false] });
  send({ messageId: 2, type: 'START_PENDING_QUERY', data: [8, 'SELECT 2', false] });
  assert.equal(started[1]![2], false);
  send({ messageId: 3, type: 'FETCH_QUERY_RESULTS', data: 8 });
  duckdb(3, 'QUERY_RESULT_CHUNK', batch(2));
  assert.deepEqual(answers.at(-1)!.data, batch(2));
  send({ messageId: 4, type: 'DISCONNECT', data: 7 });
  send({ messageId: 5, type: 'FETCH_QUERY_RESULTS', data: 7 });
  duckdb(5, 'QUERY_RESULT_CHUNK', batch(3));
  assert.deepEqual(answers.at(-1)!.data, batch(3));
  assert.deepEqual(port.heard, []);
});

test("a query's failure is the page's alone", () => {
  const { send, answers, at, duckdb } = worker();
  const port = new Port();
  const { mark } = openStream(at, port as unknown as MessagePort);
  send({ messageId: 1, type: 'START_PENDING_QUERY', data: [7, `${mark}SELECT 1`, false] });
  duckdb(1, 'ERROR', { message: 'no such column' });
  assert.deepEqual(answers.at(-1), { requestId: 1, type: 'ERROR', data: { message: 'no such column' } });
  assert.deepEqual(port.heard, []);
});

test('the next batch waits for the writer, and for nothing once the stream is closed', () => {
  const { send, answers, at, duckdb } = worker();
  const port = new Port();
  const { mark, close } = openStream(at, port as unknown as MessagePort);
  send({ messageId: 0, type: 'START_PENDING_QUERY', data: [7, `${mark}SELECT 1`, false] });
  const fetch = (id: number) => {
    send({ messageId: id, type: 'FETCH_QUERY_RESULTS', data: 7 });
    duckdb(id, 'QUERY_RESULT_CHUNK', batch(id));
  };
  for (let id = 1; id <= AHEAD; id++) fetch(id);
  assert.equal(answers.length, AHEAD - 1);
  port.onmessage!();
  assert.equal(answers.length, AHEAD);
  fetch(AHEAD + 1);
  assert.equal(answers.length, AHEAD);
  close();
  assert.equal(answers.length, AHEAD + 1);
  assert.ok(port.closed);
  // What comes after is dropped, its query still answered.
  const heard = port.heard.length;
  fetch(AHEAD + 2);
  assert.equal(port.heard.length, heard);
  assert.deepEqual(answers.at(-1), { requestId: AHEAD + 2, type: 'QUERY_RESULT_CHUNK', data: null });
});

test('the next batch waits for the bytes of the ones out, however few', () => {
  const { send, answers, at, duckdb } = worker();
  const port = new Port();
  const { mark } = openStream(at, port as unknown as MessagePort);
  send({ messageId: 0, type: 'START_PENDING_QUERY', data: [7, `${mark}SELECT 1`, false] });
  const fetch = (id: number, bytes: number) => {
    send({ messageId: id, type: 'FETCH_QUERY_RESULTS', data: 7 });
    duckdb(id, 'QUERY_RESULT_CHUNK', new Uint8Array(bytes));
  };
  fetch(1, AHEAD_BYTES - 10);
  assert.equal(answers.length, 1);
  fetch(2, 10);
  assert.equal(answers.length, 1, 'held at the limit');
  // The first is done with: the small one alone is out.
  port.onmessage!();
  assert.equal(answers.length, 2);
  // One batch past the limit by itself waits for its own writing alone.
  fetch(3, AHEAD_BYTES * 2);
  assert.equal(answers.length, 2);
  port.onmessage!();
  assert.equal(answers.length, 2, 'the large one is still out');
  port.onmessage!();
  assert.equal(answers.length, 3);
});
