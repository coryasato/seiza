/**
 * Tycho's connection policy and the headers beside it: one text, sent by
 * the Worker (`index.ts`) and by Tycho's own plugin on the dev and preview
 * servers (`web/vite.config.ts`), and read by the checks
 * (`scripts/check.ts`, `test/index.test.ts`). Why each source is here:
 * `docs/DECISIONS.md`, "Scope", 2026-12-16 ("The connection policy…"), and
 * the bench it was read from, `perf/policy.ts`.
 *
 * - The page carries the text of its state: strict, the default, where the
 *   browser allows connections to Tycho's own origin alone; or remote, the
 *   visitor's choice, where it also allows any `https:` host and this
 *   computer's own (`connect-src`, the one directive that differs).
 * - Every other answer (assets, wasm, fonts, the extension, the sample,
 *   `/llms.txt`, 404s, the switch's 303) carries `REST_POLICY`, so nothing
 *   served from the origin opens as a document without a policy.
 * - Dev sends the page's text widened by exactly what Vite's dev server
 *   needs (`DEV_WIDENING`), so a violation shows in dev first.
 *
 * A header, never a `<meta>`; no `report-to`: a report would carry a
 * blocked address to Tycho's logs. The hashes are committed: the build
 * fails on a built page whose inline script or `style` attribute isn't
 * named here (`web/vite.config.ts`, `policyHashes`), and GPUI's four,
 * set at run time, are held by the check through the page.
 */

import { TRUSTED_TYPES_POLICIES } from '../../../../engines/duckdb/web/src/trusted-types.ts';
import { XLSX_WORKER_POLICY } from '../../web/src/xlsx/names.ts';

/** The page's two inline scripts: `web/index.html`'s, which sets
 *  `data-theme` before the page paints, and the build's, which fetches the
 *  app's wasm and its face once in every browser (`shared-web/src/early.ts`,
 *  its addresses on its own attribute, so its text is every build's). A
 *  change to a text changes its hash. */
export const SCRIPT_HASHES = ["'sha256-uOvnVU7xCoxbSl90w+KmP7spZw4NEGK3AMLpkOou9og='", "'sha256-mhvxHkKrUMdX/1AIHZ42HlnAHd3XV5mZ/XBJCC1b9jA='"] as const;

/** The one `style` attribute the page meets, not Tycho's own
 *  (`'unsafe-hashes'` lets a hash name an attribute). GPUI's safe-area
 *  probes need none since gpui_platform_web 0.3.0: they're styled through
 *  CSSOM (`viewport.rs`, `safe_area_probe`), which the policy allows. */
export const STYLE_ATTRIBUTE_HASHES = [
  // Base UI's Autocomplete's hidden input, prerendered into the first screen
  // (@base-ui/utils 0.5.0's `visuallyHidden`, `margin: 0` since Base UI 1.9.0).
  "'sha256-5F9GrKBhqyaNOeYUtJnXqF6zx18El+yIK5QJdjPDOus='",
] as const;

/** Where the page in its remote state may connect besides its own origin:
 *  any `https:` host (an address's host, and any it redirects to, which no
 *  one can name ahead), and the visitor's own machine in the two forms the
 *  app takes over `http://` (`crate/src/remote.rs`, `loopback`). Not
 *  `http://[::1]:*`: a source has no IPv6 literal, and every browser
 *  ignores it (Chromium and WebKit with a console error), so the app
 *  refuses `[::1]` in its own words (`docs/DECISIONS.md`, "Scope",
 *  2026-12-17). */
export const REMOTE_SOURCES = ['https:', 'http://localhost:*', 'http://127.0.0.1:*'] as const;

/** What Vite's dev server needs beyond the page's text: its client's
 *  WebSocket, and the `<style>` elements it injects for each stylesheet a
 *  module imports. Never sent by the Worker or the preview server. */
export const DEV_WIDENING = {
  'connect-src': ['ws://localhost:*', 'ws://127.0.0.1:*'],
  'style-src': ["'unsafe-inline'"],
} as const;

export type PageState = 'strict' | 'remote';

/** The page's directives, in order, each with its sources. */
function directives(state: PageState): [string, string[]][] {
  return [
    ['default-src', ["'none'"]],
    ['script-src', ["'self'", "'wasm-unsafe-eval'", ...SCRIPT_HASHES]],
    ['style-src', ["'self'"]],
    ['style-src-attr', ["'unsafe-hashes'", ...STYLE_ATTRIBUTE_HASHES]],
    ['img-src', ["'self'", 'data:']],
    ['font-src', ["'self'"]],
    ['connect-src', ["'self'", ...(state === 'remote' ? REMOTE_SOURCES : [])]],
    ['worker-src', ['blob:']],
    ['base-uri', ["'none'"]],
    ['form-action', ["'self'"]],
    ['frame-ancestors', ["'none'"]],
    ['require-trusted-types-for', ["'script'"]],
    ['trusted-types', [TRUSTED_TYPES_POLICIES.WORKER, TRUSTED_TYPES_POLICIES.SCRIPT, XLSX_WORKER_POLICY]],
  ];
}

/** The page's policy in `state`; `dev` widens it for Vite's dev server. */
export function pagePolicy(state: PageState, { dev = false }: { dev?: boolean } = {}): string {
  return directives(state)
    .map(([name, sources]) => [name, ...sources, ...(dev ? ((DEV_WIDENING as Record<string, readonly string[]>)[name] ?? []) : [])].join(' '))
    .join('; ');
}

/** Every answer that isn't the page. */
export const REST_POLICY = "default-src 'none'; frame-ancestors 'none'";

/** Beside the policy, on every answer. `frame-ancestors` is in the
 *  policy's text, never a header of its own; `X-Frame-Options` is for a
 *  browser that doesn't read it. `same-origin`, never `no-referrer`, which
 *  makes the switch's own form send `Origin: null`, refused
 *  (`switch.ts`' `refusal`). The `Permissions-Policy` refuses what Tycho
 *  never asks for and keeps the clipboard's write for the page itself. */
export const BESIDE = {
  'X-Frame-Options': 'DENY',
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'same-origin',
  'Permissions-Policy': [
    'accelerometer=()',
    'ambient-light-sensor=()',
    'bluetooth=()',
    'camera=()',
    'display-capture=()',
    'fullscreen=()',
    'geolocation=()',
    'gyroscope=()',
    'hid=()',
    'magnetometer=()',
    'microphone=()',
    'midi=()',
    'payment=()',
    'serial=()',
    'usb=()',
    'clipboard-read=()',
    'clipboard-write=(self)',
  ].join(', '),
} as const;

/** The headers of every answer that isn't the page. */
export const REST_HEADERS = { 'Content-Security-Policy': REST_POLICY, ...BESIDE } as const;

/** The page's headers in `state`. */
export function pageHeaders(state: PageState, options: { dev?: boolean } = {}): Record<string, string> {
  return { 'Content-Security-Policy': pagePolicy(state, options), ...BESIDE };
}
