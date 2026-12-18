/**
 * The switch between the page's two states (`docs/DECISIONS.md`, "Scope",
 * 2026-12-10, "A file from a URL opens on the one page…"): strict, the
 * default, and remote, the visitor's choice, where a file from a URL opens.
 * One bit, kept in a cookie the server sets and reads; the page can't read
 * it (`HttpOnly`), so the server serves the page marked with its state
 * (`data-remote` on the root). The page's own script could still make a
 * cookie of that name, or post the form unpressed: what bounds that is
 * the connection policy's `script-src` (`policy.ts`; `docs/DECISIONS.md`,
 * "Scope", 2026-12-16). The Worker (`index.ts`) and the dev and
 * preview servers (`web/vite.config.ts`) share this module, so both answer
 * alike; it knows no runtime of its own.
 */

/** The endpoint that turns the switch on, and the one that turns it off:
 *  each a form's `POST` from Tycho's own page. */
export const SWITCH_ON = '/remote/on';
export const SWITCH_OFF = '/remote/off';

/** The cookie's name in production: `__Host-` makes the browser hold it
 *  to `Secure`, this host alone, and `Path=/`. */
export const COOKIE = '__Host-tycho-remote';
/** Its name on the dev and preview servers: Safari doesn't hold
 *  `http://localhost` secure, so it refuses a `Secure` cookie there, and a
 *  `__Host-` cookie must be one. */
export const LOCAL_COOKIE = 'tycho-remote';
/** The one value that means on; any other is strict. */
const ON = 'on';
/** Lasting: until "Turn off" (Chromium caps a cookie at 400 days). */
const MAX_AGE_S = 400 * 24 * 60 * 60;

/** The page's built copy marked remote, beside `index.html`; served only
 *  in place of the page, never at its own path. */
export const REMOTE_PAGE = 'index.remote.html';

/** A request's headers, read case-insensitively (a `Headers`, or Node's
 *  lowercased `IncomingHttpHeaders` behind a getter). */
export type Header = (name: string) => string | null;

/** Whether the switch is on: the cookie `name` holds exactly "on". A
 *  cookie of any other name or value is strict. */
export function isOn(header: Header, name: string): boolean {
  const cookies = header('cookie');
  if (!cookies) return false;
  return cookies.split(';').some((pair) => {
    const at = pair.indexOf('=');
    return at > 0 && pair.slice(0, at).trim() === name && pair.slice(at + 1).trim() === ON;
  });
}

/**
 * Why a request to an endpoint is refused, or null to answer it: the
 * browser must say it's a top-level navigation by a form on Tycho's own
 * page (`Sec-Fetch-Site: same-origin`, `Sec-Fetch-Mode: navigate`,
 * `Sec-Fetch-Dest: document`), and its `Origin`, where sent, must be the
 * page's. So no other site's link or form turns the switch, and no script's
 * `fetch` does: a press on the page's own form is the one way. A browser
 * that sends no `Sec-Fetch-Site` is refused too.
 */
export function refusal(method: string, header: Header, origin: string): { status: number; reason: string } | null {
  if (method !== 'POST') return { status: 405, reason: "The switch is a form's POST from Tycho's page." };
  if (header('sec-fetch-site') !== 'same-origin') return { status: 403, reason: "Refused: the switch is turned from Tycho's own page." };
  if (header('sec-fetch-mode') !== 'navigate' || header('sec-fetch-dest') !== 'document') return { status: 403, reason: "Refused: the switch is a form's press, not a request." };
  const sent = header('origin');
  if (sent !== null && sent !== origin) return { status: 403, reason: "Refused: the switch is turned from Tycho's own page." };
  return null;
}

/** The `Set-Cookie` that turns the switch on, or clears it. `local` is the
 *  dev and preview servers' name, without `Secure`. */
export function setCookie(on: boolean, local = false): string {
  const name = local ? LOCAL_COOKIE : COOKIE;
  return [`${name}=${on ? ON : ''}`, 'Path=/', `Max-Age=${on ? MAX_AGE_S : 0}`, 'HttpOnly', 'SameSite=Strict', ...(local ? [] : ['Secure'])].join('; ');
}

/** The page's HTML marked remote: `data-remote` on its root, which the
 *  page reads (`web/src/frame/core.ts`, `isRemote`) and its CSS may key on,
 *  so the one prerendered page draws either state without a shift. */
export function markRemote(html: string): string {
  const tag = /<html\b/i;
  if (!tag.test(html)) throw new Error('the page has no <html> tag to mark');
  return html.replace(tag, '<html data-remote');
}
