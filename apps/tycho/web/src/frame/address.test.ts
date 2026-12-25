// The page's address and the tab's note (`address.ts`), natively, over a
// fake `location` and `history` (which writes a hash as a browser does),
// a fake `sessionStorage`, and a clock moved by hand. Run by
// `just tycho lint`.
// Usage: node --test apps/tycho/web/src/frame/address.test.ts

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Address, ALLOW_WAIT_MS, addressOf, canonical, type Clock, FOOTER_NOTE, isAddress, type Note, OPENS_NOTE, POLL_MS, type Ready, viewOf } from './address.ts';

const A = '#https://a.example/one file.parquet';
const B = '#https://b.example/two.parquet';

function page(opts: { hash?: string; remote?: boolean; storage?: boolean } = {}) {
  // A browser writes a hash its own way: a space as `%20`.
  let hash = canonical(opts.hash ?? '');
  const writes: string[] = [];
  const posted: string[] = [];
  const store = new Map<string, string>();
  const note: Note = {
    getItem: (key) => store.get(key) ?? null,
    setItem: (key, value) => void store.set(key, value),
    removeItem: (key) => void store.delete(key),
  };
  const refusing: Note = {
    getItem: () => {
      throw new Error('refused');
    },
    setItem: () => {
      throw new Error('refused');
    },
    removeItem: () => {
      throw new Error('refused');
    },
  };
  let now = 0;
  const timers = new Set<{ ms: number; next: number; run: () => void }>();
  const clock: Clock = {
    every(ms, run) {
      const timer = { ms, next: now + ms, run };
      timers.add(timer);
      return () => timers.delete(timer);
    },
    now: () => now,
  };
  const address = new Address({
    place: { hash: () => hash, replace: (next) => void (writes.push(next), (hash = canonical(next))) },
    note: () => (opts.storage === false ? refusing : note),
    remote: () => opts.remote ?? false,
    post: (action) => void posted.push(action),
    clock,
  });
  return {
    address,
    store,
    writes,
    posted,
    hash: () => hash,
    /** A link followed in this tab: only the fragment changes. */
    follow: (next: string) => void (hash = canonical(next)),
    timers: () => timers.size,
    advance(ms: number) {
      const end = now + ms;
      for (;;) {
        const due = [...timers].filter((t) => t.next <= end).sort((a, b) => a.next - b.next)[0];
        if (!due) break;
        now = due.next;
        due.next += due.ms;
        due.run();
      }
      now = end;
    },
  };
}

test('an address on load is asked about, the note spent only for it', () => {
  const p = page({ hash: A, remote: true });
  p.store.set(OPENS_NOTE, A);
  p.store.set(FOOTER_NOTE, '5000000');
  const arrival = p.address.arrived(false);
  assert.deepEqual(arrival, { fragment: canonical(A), noted: true, footer: 5_000_000 });
  assert.equal(p.address.phase(), 'asked');
  assert.equal(p.store.size, 0, 'spent');
});

test('a note written another way still matches', () => {
  const p = page({ hash: A, remote: true });
  // The note holds the address as the app spells it, with its space.
  p.store.set(OPENS_NOTE, A);
  assert.notEqual(p.hash(), A);
  assert.equal(p.address.arrived(false)?.noted, true);
});

test('on the strict page a note opens nothing by itself', () => {
  const p = page({ hash: A, remote: false });
  p.store.set(OPENS_NOTE, A);
  assert.equal(p.address.arrived(false)?.noted, false);
});

test("a load of another address spends the note; a link's hashchange leaves the open file's", () => {
  const p = page({ hash: B, remote: true });
  p.store.set(OPENS_NOTE, A);
  assert.equal(p.address.arrived(false)?.noted, false);
  assert.equal(p.store.has(OPENS_NOTE), false, 'a load spends it');
  // Declined, then back to A: asked, never opened by itself.
  p.address.dismiss(B);
  p.follow(A);
  assert.equal(p.address.arrived(true)?.noted, false);
  const q = page({ hash: A, remote: true });
  q.address.keep(A);
  q.follow(B);
  assert.equal(q.address.arrived(true)?.noted, false);
  assert.equal(q.store.get(OPENS_NOTE), A, "a hashchange leaves the open file's");
});

test('a link declined with nothing open leaves no note', () => {
  const p = page({ hash: B, remote: true });
  p.address.arrived(false);
  p.store.set(OPENS_NOTE, A);
  p.address.dismiss(B);
  assert.equal(p.store.has(OPENS_NOTE), false);
});

test('no address, no storage', () => {
  assert.equal(page().address.arrived(false), null);
  const p = page({ hash: A, remote: true, storage: false });
  assert.deepEqual(p.address.arrived(false), { fragment: canonical(A), noted: false, footer: undefined });
});

test('an open file is kept in the address and the note, without a write when it is there', () => {
  const p = page({ hash: A, remote: true });
  p.address.arrived(false);
  p.address.keep(A, 7);
  assert.equal(p.address.phase(), 'open');
  assert.deepEqual(p.writes, [], 'the address was already the page’s');
  assert.equal(p.store.get(OPENS_NOTE), A);
  assert.equal(p.store.get(FOOTER_NOTE), '7');
  // A hashchange to the address the page holds is no arrival.
  assert.equal(p.address.arrived(true), null);
});

test('a file typed in is written into the address; a file from the device takes it off', () => {
  const p = page({ remote: true });
  p.address.keep(A);
  assert.equal(p.hash(), canonical(A));
  assert.equal(p.store.has(FOOTER_NOTE), false);
  p.address.keep(null);
  assert.equal(p.hash(), '');
  assert.equal(p.store.size, 0);
  assert.equal(p.address.phase(), 'none');
});

test("a link declined over an open file puts the file's address back, so the reload opens it", () => {
  const p = page({ hash: A, remote: true });
  p.store.set(OPENS_NOTE, A);
  p.address.arrived(false);
  p.address.keep(A);
  p.follow(B);
  const arrival = p.address.arrived(true);
  assert.equal(arrival?.noted, false);
  // Asked about: the open file's keep leaves the link's address alone.
  p.address.keep(A);
  assert.equal(p.hash(), canonical(B));
  p.address.dismiss(B);
  assert.equal(p.hash(), canonical(A));
  assert.equal(p.address.phase(), 'open');
  // The tab's reload: A, noted.
  assert.equal(p.address.arrived(false)?.noted, true);
});

test('a link declined with nothing open takes the address off', () => {
  const p = page({ hash: B, remote: false });
  p.address.arrived(false);
  p.address.keep(null);
  assert.equal(p.hash(), canonical(B));
  p.address.dismiss(B);
  assert.equal(p.hash(), '');
  assert.equal(p.address.phase(), 'none');
});

test('a link that opens replaces the file kept', () => {
  const p = page({ hash: A, remote: true });
  p.address.keep(A);
  p.follow(B);
  p.address.arrived(true);
  p.address.keep(B, 3);
  assert.equal(p.address.phase(), 'open');
  assert.equal(p.store.get(OPENS_NOTE), B);
  assert.equal(p.store.get(FOOTER_NOTE), '3');
});

test('a link refused leaves its address, so the reload asks', () => {
  const p = page({ hash: A, remote: true });
  p.address.keep(A);
  p.follow(B);
  p.address.arrived(true);
  p.address.keep(A);
  assert.equal(p.hash(), canonical(B));
  // Another file typed in afterwards takes its place.
  p.address.keep('#https://c.example/c.parquet');
  assert.equal(p.hash(), canonical('#https://c.example/c.parquet'));
});

/** A view's link (`crate/src/written/address.rs`): alone, or after A. */
const VIEW = '#view=aeJwrVkpUslIqLs7MS1eyUlCqUQIAKz0E8A';

test("a fragment's address and view are read apart, as a browser writes them", () => {
  assert.equal(addressOf(VIEW), '');
  assert.equal(viewOf(VIEW), VIEW);
  assert.equal(addressOf(`${A}${VIEW}`), canonical(A));
  assert.equal(viewOf(`${A}${VIEW}`), VIEW);
  assert.equal(addressOf(A), canonical(A));
  assert.equal(viewOf(A), '');
  // Text after a second `#` that is no view is the address's part alone.
  assert.equal(viewOf(`${A}#other`), '');
  assert.equal(addressOf(''), '');
});

test("a view alone asks nothing, and comes out of the address once the app lets the link go", () => {
  const p = page({ hash: VIEW });
  assert.deepEqual(p.address.arrived(false), { fragment: VIEW, noted: false, footer: undefined });
  assert.equal(p.address.phase(), 'none', 'no address is asked about');
  p.address.linked(VIEW);
  // A file from the device opens: nothing of the address changes while the
  // app holds the link.
  p.address.keep(null);
  assert.equal(p.hash(), VIEW);
  p.address.linked(null);
  assert.equal(p.hash(), '');
});

test("a remote file's view rides through Allow's reload, is noted by its address, and leaves once applied", () => {
  const p = page({ hash: `${A}${VIEW}` });
  p.address.arrived(false);
  p.address.linked(`${A}${VIEW}`);
  p.address.allow(A);
  assert.equal(p.store.get(OPENS_NOTE), A, 'the note names the address alone');
  assert.deepEqual(p.posted, [`/remote/on${A}${VIEW}`]);
  // The reload, on the remote page: noted by the address's part.
  const q = page({ hash: `${A}${VIEW}`, remote: true });
  q.store.set(OPENS_NOTE, A);
  assert.equal(q.address.arrived(false)?.noted, true);
  q.address.linked(`${A}${VIEW}`);
  // The file opens: its address is the page's, the view still after it.
  q.address.keep(A);
  assert.equal(q.address.phase(), 'open');
  assert.equal(q.hash(), canonical(`${A}${VIEW}`));
  assert.equal(q.store.get(OPENS_NOTE), A);
  // Applied: the view comes out, the address stays.
  q.address.linked(null);
  assert.equal(q.hash(), canonical(A));
});

test("a remote file's link turned down takes its view off with its address", () => {
  const p = page({ hash: `${A}${VIEW}` });
  p.address.arrived(false);
  p.address.linked(`${A}${VIEW}`);
  p.address.dismiss(A);
  assert.equal(p.hash(), '');
  assert.equal(p.address.phase(), 'none');
});

test("a view's link over an open file leaves the file's address, and the view comes off once taken", () => {
  const p = page({ hash: A, remote: true });
  p.address.arrived(false);
  p.address.keep(A);
  p.follow(`${A}${VIEW}`);
  assert.equal(p.address.arrived(true)?.fragment, canonical(`${A}${VIEW}`));
  p.address.linked(`${A}${VIEW}`);
  p.address.keep(A);
  assert.equal(p.hash(), canonical(`${A}${VIEW}`), 'held while offered');
  p.address.linked(null);
  assert.equal(p.hash(), canonical(A));
  assert.equal(p.store.get(OPENS_NOTE), A);
});

test("a view alone pasted over an open remote file keeps the file's address before it, and after it's taken", () => {
  const p = page({ hash: A, remote: true });
  p.address.arrived(false);
  p.address.keep(A);
  p.follow(VIEW);
  assert.equal(p.address.arrived(true)?.fragment, VIEW);
  assert.equal(p.hash(), canonical(`${A}${VIEW}`));
  p.address.linked(VIEW);
  p.address.keep(A);
  p.address.linked(null);
  assert.equal(p.hash(), canonical(A));
  assert.equal(p.store.get(OPENS_NOTE), A);
});

test('Allow writes the note, drops a footer allowance of another file, posts the form', () => {
  const p = page();
  p.store.set(FOOTER_NOTE, '9');
  p.address.allow(A);
  assert.equal(p.store.get(OPENS_NOTE), A);
  assert.equal(p.store.has(FOOTER_NOTE), false);
  assert.deepEqual(p.posted, [`/remote/on${A}`]);
});

test('Allow waiting on exports: posts once they end, one pending at a time', () => {
  const p = page();
  let ready: Ready = 'wait';
  p.address.allowWhen(A, () => ready);
  p.address.allowWhen(A, () => ready);
  assert.equal(p.address.phase(), 'allowing');
  assert.equal(p.timers(), 1, 'a second press starts nothing');
  p.advance(POLL_MS * 5);
  assert.deepEqual(p.posted, []);
  ready = 'go';
  p.advance(POLL_MS);
  assert.deepEqual(p.posted, [`/remote/on${A}`]);
  assert.equal(p.timers(), 0);
  assert.equal(p.address.allowing(), null);
});

test('a save past DuckDB is waited on with no limit, and the stop after it within one', () => {
  const p = page();
  let ready: Ready = 'saving';
  p.address.allowWhen(A, () => ready);
  p.advance(ALLOW_WAIT_MS * 3);
  assert.equal(p.address.phase(), 'allowing');
  assert.equal(p.address.givenUp(), null);
  ready = 'wait';
  p.advance(ALLOW_WAIT_MS - POLL_MS);
  assert.equal(p.address.phase(), 'allowing', "the stop's wait starts after the save");
  ready = 'go';
  p.advance(POLL_MS);
  assert.deepEqual(p.posted, [`/remote/on${A}`]);
});

test('"Not now" takes a pending allow back: nothing is posted after', () => {
  const p = page();
  let ready: Ready = 'wait';
  p.address.allowWhen(A, () => ready);
  p.address.dismiss();
  ready = 'go';
  p.advance(ALLOW_WAIT_MS);
  assert.deepEqual(p.posted, []);
  assert.equal(p.timers(), 0);
  assert.equal(p.address.givenUp(), null);
});

test('the ask leaving or changing takes a pending allow back', () => {
  for (const ask of [null, B]) {
    const p = page();
    let ready: Ready = 'wait';
    p.address.allowWhen(A, () => ready);
    p.address.watch(A);
    assert.equal(p.address.phase(), 'allowing', 'the same ask keeps it');
    p.address.watch(ask);
    ready = 'go';
    p.advance(ALLOW_WAIT_MS);
    assert.deepEqual(p.posted, [], `ask ${ask}`);
  }
});

test('DuckDB stopping, or a stop that never ends, gives a pending allow up', () => {
  const p = page();
  let ready: Ready = 'wait';
  p.address.allowWhen(A, () => ready);
  ready = 'stopped';
  p.advance(POLL_MS);
  assert.equal(p.address.givenUp(), 'stopped');
  assert.equal(p.timers(), 0);
  ready = 'wait';
  p.address.allowWhen(A, () => ready);
  assert.equal(p.address.givenUp(), null);
  p.advance(ALLOW_WAIT_MS);
  assert.equal(p.address.givenUp(), 'wait');
  assert.equal(p.timers(), 0);
  assert.deepEqual(p.posted, []);
  // Said while its ask stays, gone with it.
  p.address.watch(A);
  assert.equal(p.address.givenUp(), 'wait');
  p.address.watch(null);
  assert.equal(p.address.givenUp(), null);
});

test('Turn off takes every address off, and the pending allow', () => {
  const p = page({ hash: A, remote: true });
  p.address.keep(A, 4);
  p.address.allowWhen(B, () => 'wait');
  p.address.turnOff();
  assert.equal(p.hash(), '');
  assert.equal(p.store.size, 0);
  assert.equal(p.timers(), 0);
  assert.deepEqual(p.posted, ['/remote/off']);
  assert.equal(p.address.phase(), 'none');
});

test('listeners hear each change, and nothing for a keep that changes nothing', () => {
  const p = page({ remote: true });
  let heard = 0;
  p.address.subscribe(() => heard++);
  p.address.keep(null);
  assert.equal(heard, 0);
  p.address.keep(A);
  assert.equal(heard, 1);
  p.address.keep(A);
  assert.equal(heard, 1);
});

test('an address in the box is told as the app tells one', () => {
  for (const text of ['https://example.com/a.parquet', '  "http://example.com/a"', '<https://example.com>', '[data](https://example.com/a.parquet)', 'HTTPS:example.com', 's3://bucket/a.parquet', '\ufeffhttps://example.com']) assert.ok(isAddress(text), text);
  for (const text of ['', 'sort mass_kg', 'filter url = "https://example.com"', 'example.com/a.parquet', 'note: 3', '://a']) assert.ok(!isAddress(text), text);
});
