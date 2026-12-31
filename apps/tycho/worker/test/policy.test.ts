// The connection policy's texts, where they're written (`src/policy.ts`):
// each parses as a policy, names no host but those decided, and the page's
// two states and dev's text differ from the strict page's only where
// decided (docs/DECISIONS.md, "Scope", 2026-12-16 and 2026-12-17).
// Run: node --test apps/tycho/worker/test/policy.test.ts (`just tycho worker-check` runs it too).

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { TRUSTED_TYPES_POLICIES } from '../../../../engines/duckdb/web/src/trusted-types.ts';
import { XLSX_WORKER_POLICY } from '../../web/src/xlsx/names.ts';
import { BESIDE, DEV_WIDENING, pageHeaders, pagePolicy, REMOTE_SOURCES, REST_HEADERS, REST_POLICY, SCRIPT_HASHES, STYLE_ATTRIBUTE_HASHES } from '../src/policy.ts';

/** A policy's directives by name, each with its sources, failing on what a
 *  browser would read otherwise: an empty or repeated directive, an
 *  unknown name, or a character a header can't carry. */
function parse(text: string): Map<string, string[]> {
  assert.match(text, /^[\x21-\x7e ]+$/, 'printable ASCII alone');
  const known = new Set([
    'default-src',
    'script-src',
    'style-src',
    'style-src-attr',
    'img-src',
    'font-src',
    'connect-src',
    'worker-src',
    'base-uri',
    'form-action',
    'frame-ancestors',
    'require-trusted-types-for',
    'trusted-types',
  ]);
  const directives = new Map<string, string[]>();
  for (const part of text.split(';')) {
    const [name, ...sources] = part.trim().split(/ +/);
    assert.ok(name, `an empty directive in: ${text}`);
    assert.ok(known.has(name), `an unknown directive: ${name}`);
    assert.ok(!directives.has(name), `${name} twice: a browser reads the first alone`);
    directives.set(name, sources);
  }
  return directives;
}

/** Every source that names a host or a scheme, whatever its directive. */
const hosts = (directives: Map<string, string[]>) =>
  [...directives.entries()].flatMap(([name, sources]) => (name === 'trusted-types' ? [] : sources.filter((source) => !source.startsWith("'"))));

/** A source a browser reads as a host source: scheme, host, and port
 *  alone, its host letters, digits, dots, and dashes (no IPv6 literal:
 *  every browser ignores one, the decision of 2026-12-17). */
const HOST_SOURCE = /^(?:[a-z]+:\/\/)?(?:\*\.)?[a-z0-9.-]+(?::(?:\*|\d+))?$/;
const SCHEME_SOURCE = /^[a-z]+:$/;

test('each text parses, and the page names every directive it was decided with', () => {
  for (const text of [pagePolicy('strict'), pagePolicy('remote'), pagePolicy('strict', { dev: true }), pagePolicy('remote', { dev: true }), REST_POLICY]) parse(text);
  const strict = parse(pagePolicy('strict'));
  assert.deepEqual(strict.get('default-src'), ["'none'"]);
  assert.deepEqual(strict.get('script-src'), ["'self'", "'wasm-unsafe-eval'", ...SCRIPT_HASHES]);
  assert.deepEqual(strict.get('style-src'), ["'self'"]);
  assert.deepEqual(strict.get('style-src-attr'), ["'unsafe-hashes'", ...STYLE_ATTRIBUTE_HASHES]);
  assert.deepEqual(strict.get('img-src'), ["'self'", 'data:']);
  assert.deepEqual(strict.get('font-src'), ["'self'"]);
  assert.deepEqual(strict.get('connect-src'), ["'self'"]);
  assert.deepEqual(strict.get('worker-src'), ['blob:']);
  assert.deepEqual(strict.get('base-uri'), ["'none'"]);
  assert.deepEqual(strict.get('form-action'), ["'self'"]);
  assert.deepEqual(strict.get('frame-ancestors'), ["'none'"]);
  assert.deepEqual(strict.get('require-trusted-types-for'), ["'script'"]);
  assert.deepEqual(strict.get('trusted-types'), [TRUSTED_TYPES_POLICIES.WORKER, TRUSTED_TYPES_POLICIES.SCRIPT, XLSX_WORKER_POLICY]);
  assert.equal(strict.size, 13);
});

test('each hash is a SHA-256 source, and none is named twice', () => {
  for (const hash of [...SCRIPT_HASHES, ...STYLE_ATTRIBUTE_HASHES]) assert.match(hash, /^'sha256-[A-Za-z0-9+/]{43}='$/, hash);
  assert.equal(new Set(STYLE_ATTRIBUTE_HASHES).size, STYLE_ATTRIBUTE_HASHES.length);
  assert.equal(STYLE_ATTRIBUTE_HASHES.length, 1);
});

test('the strict page names no host, and the remote state only those decided', () => {
  // `data:` and `blob:` name no host: the favicon, DuckDB's worker.
  assert.deepEqual(hosts(parse(pagePolicy('strict'))).sort(), ['blob:', 'data:']);
  assert.deepEqual(hosts(parse(REST_POLICY)), []);
  const remote = hosts(parse(pagePolicy('remote')));
  assert.deepEqual(remote.sort(), ['blob:', 'data:', 'http://127.0.0.1:*', 'http://localhost:*', 'https:'].sort());
  for (const source of REMOTE_SOURCES) assert.ok(SCHEME_SOURCE.test(source) || HOST_SOURCE.test(source), `${source} is a source every browser reads`);
  // Not bare `http:`, which would be every plain-http host.
  assert.ok(!remote.includes('http:'));
});

test('the remote state differs in connect-src alone, and dev in its widening alone', () => {
  const strict = parse(pagePolicy('strict'));
  const remote = parse(pagePolicy('remote'));
  for (const [name, sources] of strict) {
    if (name === 'connect-src') assert.deepEqual(remote.get(name), [...sources, ...REMOTE_SOURCES]);
    else assert.deepEqual(remote.get(name), sources, name);
  }
  for (const state of ['strict', 'remote'] as const) {
    const plain = parse(pagePolicy(state));
    const dev = parse(pagePolicy(state, { dev: true }));
    for (const [name, sources] of plain) {
      const widened = (DEV_WIDENING as Record<string, readonly string[]>)[name] ?? [];
      assert.deepEqual(dev.get(name), [...sources, ...widened], `${state} ${name}`);
    }
  }
  // Dev's widening is Vite's client alone: its WebSocket on this machine,
  // its injected styles.
  assert.deepEqual(Object.keys(DEV_WIDENING).sort(), ['connect-src', 'style-src']);
  for (const source of DEV_WIDENING['connect-src']) assert.match(source, /^ws:\/\/(?:localhost|127\.0\.0\.1):\*$/);
});

test('the headers beside the policy are the same on the page and the rest, and none is the policy itself', () => {
  assert.deepEqual(REST_HEADERS, { 'Content-Security-Policy': REST_POLICY, ...BESIDE });
  for (const state of ['strict', 'remote'] as const) assert.deepEqual(pageHeaders(state), { 'Content-Security-Policy': pagePolicy(state), ...BESIDE });
  assert.equal(BESIDE['Referrer-Policy'], 'same-origin');
  assert.equal(BESIDE['X-Frame-Options'], 'DENY');
  assert.equal(BESIDE['X-Content-Type-Options'], 'nosniff');
  // The clipboard's write kept for the page itself; its read refused.
  assert.match(BESIDE['Permissions-Policy'], /(?:^|, )clipboard-write=\(self\)(?:,|$)/);
  assert.match(BESIDE['Permissions-Policy'], /(?:^|, )clipboard-read=\(\)(?:,|$)/);
  // No report goes anywhere: nothing reports a blocked address.
  for (const text of [pagePolicy('strict'), pagePolicy('remote'), REST_POLICY]) assert.doesNotMatch(text, /report-(?:uri|to)/);
  assert.ok(!Object.keys(BESIDE).some((name) => /content-security-policy|reporting-endpoints|report-to/i.test(name)));
});
