import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { BY_HAND, empty, folderName, old, refusal, running } from './clean-temp.ts';

/** A folder to empty beside one that must outlive it. */
function folders(): { root: string; outside: string } {
  const at = realpathSync(mkdtempSync(join(tmpdir(), 'clean-temp-test-')));
  const [root, outside] = [join(at, 'root'), join(at, 'outside')];
  mkdirSync(root);
  mkdirSync(outside);
  writeFileSync(join(outside, 'kept.txt'), 'kept');
  return { root, outside };
}

test('what is inside goes, nested and hidden, and the folder with it', () => {
  const { root } = folders();
  mkdirSync(join(root, 'profile/Default/Cache'), { recursive: true });
  writeFileSync(join(root, 'profile/Default/Cache/one'), '1234');
  writeFileSync(join(root, 'profile/.hidden'), '');
  writeFileSync(join(root, 'loose'), '12');
  const done = empty(root, []);
  assert.deepEqual(done, { removed: ['loose', 'profile'], kept: [], failed: [], bytes: 6 });
  assert.ok(!existsSync(root));
});

test('a link goes, and what it points to stays', () => {
  const { root, outside } = folders();
  mkdirSync(join(root, 'run'));
  symlinkSync(outside, join(root, 'to-folder'));
  symlinkSync(outside, join(root, 'run/to-folder'));
  symlinkSync(join(outside, 'kept.txt'), join(root, 'run/to-file'));
  symlinkSync(join(outside, 'gone'), join(root, 'run/to-nothing'));
  assert.deepEqual(empty(root, []).failed, []);
  assert.ok(!existsSync(root));
  assert.equal(readFileSync(join(outside, 'kept.txt'), 'utf8'), 'kept');
});

test('what a process has open stays whole, and a name it only begins goes', () => {
  const { root } = folders();
  for (const name of ['run', 'run-2']) {
    mkdirSync(join(root, name));
    writeFileSync(join(root, name, 'file'), '');
  }
  const done = empty(root, [join(root, 'run-2', 'file')]);
  assert.deepEqual([done.removed, done.kept], [['run'], ['run-2']]);
  assert.deepEqual(readdirSync(root), ['run-2']);
  assert.ok(existsSync(join(root, 'run-2/file')));
});

test('any folder but its own is refused', () => {
  const { root, outside } = folders();
  const uid = process.getuid!();
  assert.equal(refusal(root, root, uid), null);
  assert.match(refusal(root, outside, uid)!, /not .*root: run it as/);
  assert.match(refusal(join(root, 'no'), join(root, 'no'), uid)!, /isn't there/);
  const link = join(outside, 'link');
  symlinkSync(root, link);
  assert.match(refusal(link, link, uid)!, /isn't a folder of its own/);
  mkdirSync(join(root, 'in'));
  assert.match(refusal(join(link, 'in'), join(link, 'in'), uid)!, /through a link/);
  assert.match(refusal(root, root, uid + 1)!, /another user's/);
});

test("a session's folder is its id, and an id is never a path", () => {
  assert.equal(folderName('99dbc9c3-7973-48ba-9462-1a578293bcde'), '99dbc9c3-7973-48ba-9462-1a578293bcde');
  for (const none of [undefined, '']) assert.equal(folderName(none), BY_HAND);
  for (const bad of ['..', '../other', 'a/b', '/abs', '.hidden', '-rf', 'a b', 'a\nb']) assert.throws(() => folderName(bad), /letters, digits, and dashes/);
});

test("a process on this session's folder is seen, and another's or this one is not", () => {
  const root = '/c/seiza-tmp/one';
  const lines = [
    '  10 node /r/perf/trust.ts --only stored TERM=x TMPDIR=/c/seiza-tmp/one HOME=/h',
    '  11 vite TMPDIR=/c/seiza-tmp/one',
    '  12 node /r/perf/trust.ts TMPDIR=/c/seiza-tmp/one-more HOME=/h',
    '  13 node /r/perf/trust.ts TMPDIR=/c/seiza-tmp/two',
    '  14 node clean-temp.ts TMPDIR=/c/seiza-tmp/one',
    '  15 node x.ts OLD_TMPDIR=/c/seiza-tmp/one',
    '',
  ];
  assert.deepEqual(running(lines, root, 14), ['10 node /r/perf/trust.ts --only stored', '11 vite']);
});

test("another session's folder is only listed, and only once it is old", () => {
  const { root } = folders();
  for (const name of ['mine', 'new', 'stale']) mkdirSync(join(root, name));
  for (const name of ['mine', 'stale']) utimesSync(join(root, name), 1, 1);
  assert.deepEqual(old(root, 'mine', Date.now() - 60_000), ['stale']);
});
