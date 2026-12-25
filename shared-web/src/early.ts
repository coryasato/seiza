/**
 * What first paint waits on, fetched by an inline script at the head's
 * start, each answer kept for the code that wants it (`earlyFetch` in
 * `vite.ts`). In place of `<link rel=preload as=fetch>`, which WebKit
 * downloads and then downloads again for the `fetch()`.
 */

/** The script, its addresses on its own `data-early` so its text is the
 *  same in every build. A failed fetch is its taker's to say, so nothing
 *  is reported unhandled before that. */
export const EARLY_SCRIPT = "window.__seizaEarly=new Map(document.currentScript.dataset.early.split(' ').map(function(u){var p=fetch(u);p.catch(function(){});return[new URL(u,location.href).href,p]}))";

/** `url`'s answer, once: the head's fetch where it made one, else a new
 *  one (dev, and any later ask). */
export function takeEarly(url: string): Promise<Response> {
  const early = (globalThis as { __seizaEarly?: Map<string, Promise<Response>> }).__seizaEarly;
  const href = new URL(url, location.href).href;
  const answer = early?.get(href);
  early?.delete(href);
  return answer ?? fetch(url);
}
