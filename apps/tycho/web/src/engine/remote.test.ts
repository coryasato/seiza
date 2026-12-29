/**
 * The read counter's and the remote file's fragments, run together over a
 * fake worker as DuckDB's worker runs them (`plugins.ts`' order): a size
 * request that goes silent counted as a read refused, and an address's query
 * kept out of every error posted, whatever its path holds.
 */

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { reads } from './reads.ts';
import { remoteSize } from './remote.ts';

const SAFARI = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15';
const URL_ = 'https://h.example/a.parquet';

/** A worker with both fragments in it, whose every request fails as
 *  `fails` says, or throws nothing where it answers null. */
function worker(fails: (method: string) => string | null) {
  const listeners: ((event: unknown) => void)[] = [];
  const posted: { type?: string; data?: { message: string } }[] = [];
  const sent: string[] = [];
  class Request {
    method = '';
    readyState = 4;
    status = 206;
    response = null;
    timeout = 0;
    // On the prototype, where the fragments wrap it.
    declare open: (method: string, url: string, async: boolean) => void;
    setRequestHeader() {}
    getResponseHeader() {
      return null;
    }
    send() {
      sent.push(this.method);
      const name = fails(this.method);
      if (name) throw new DOMException('failed', name);
    }
  }
  Request.prototype.open = function (method) {
    this.method = method;
  };
  const self = {
    origin: 'https://tycho.example',
    postMessage: (message: object) => void posted.push(message),
    addEventListener: (_: string, listener: (event: unknown) => void) => void listeners.push(listener),
  };
  class Blob_ {
    slice() {}
  }
  class Reader {
    readAsArrayBuffer() {}
  }
  new Function('self', 'navigator', 'XMLHttpRequest', 'Blob', 'FileReaderSync', 'File', `${reads.fragment}\n${remoteSize.fragment}`)(self, { userAgent: SAFARI }, Request, Blob_, Reader, class {});
  const hear = (data: object) => listeners.forEach((listener) => listener({ data, stopImmediatePropagation() {} }));
  const counter = new BigInt64Array(new SharedArrayBuffer(24));
  hear({ __duckdbCountReads: { key: URL_, counter } });
  const ask = (method: string, range: string) => {
    const request = new Request() as unknown as XMLHttpRequest;
    request.open(method, URL_, false);
    request.setRequestHeader('Range', range);
    request.send();
  };
  return { self, posted, sent, counter, hear, ask };
}

test('a size never answered is a read refused, with no status', () => {
  const { counter, ask, sent } = worker(() => 'TimeoutError');
  assert.throws(() => ask('HEAD', 'bytes=0-'), { name: 'TimeoutError' });
  assert.deepEqual(sent, ['HEAD'], 'no GET after a silent HEAD');
  assert.deepEqual([counter[1], counter[2]], [1n, 0n]);
});

test("a HEAD the host refuses is the GET's to tell", () => {
  const both = worker(() => 'NetworkError');
  assert.throws(() => both.ask('HEAD', 'bytes=0-'), { name: 'NetworkError' });
  assert.deepEqual(both.sent, ['HEAD', 'GET']);
  assert.equal(both.counter[1], 1n, 'counted once, for the GET');
  const head = worker((method) => (method === 'HEAD' ? 'NetworkError' : null));
  assert.throws(() => head.ask('HEAD', 'bytes=0-'));
  assert.equal(head.counter[1], 0n, 'the GET answered');
});

test("an address's query is in no error posted, whatever its path holds", () => {
  for (const path of ['a.parquet', 'a$&b.parquet', 'a$$b.parquet', "a$`$'b.parquet"]) {
    const { self, posted, hear } = worker(() => null);
    const url = `https://h.example/${path}?token=secret`;
    hear({ __seizaRegistering: url });
    self.postMessage({ type: 'ERROR', data: { message: `Range request for ${url} failed` } });
    assert.equal(posted[0]!.data!.message, `Range request for https://h.example/${path} failed`);
  }
});
