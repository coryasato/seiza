// What first paint may wait on in the release build, by path: the document,
// the entry JS and the frame's stylesheet, the app wasm, the UI font (rule 2;
// `just tycho build`'s `--first-paint` row). Read by `smoke.ts` and
// `kept.ts`, each of which fails a request outside it that starts before
// `gpui:first-frame`.

export const FIRST_PAINT_REQUESTS = [/^\/$/, /^\/index\.html$/, /^\/assets\/index-[\w-]+\.js$/, /^\/assets\/frame-[\w-]+\.css$/, /^\/assets\/tycho_bg-[\w-]+\.wasm$/, /^\/assets\/IBMPlexSans-Regular-[\w-]+\.ttf$/];

export const firstPaintRequest = (url: string) => FIRST_PAINT_REQUESTS.some((pattern) => pattern.test(new URL(url).pathname));
