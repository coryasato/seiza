import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import type { IncomingMessage, OutgoingHttpHeaders, ServerResponse } from 'node:http';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Connect, type Plugin } from 'vite';
import tailwindcss from '@tailwindcss/vite';
import { duckdb } from '@seiza/duckdb/vite';
import { prerender } from '@seiza/web/prerender';
import { seizaViteConfig } from '@seiza/web/vite';
import type * as Prerender from './src/frame/prerender.tsx';
import { FRAMING_HEADERS } from '../worker/src/headers.ts';
import { isOn, LOCAL_COOKIE, markRemote, refusal, REMOTE_PAGE, setCookie, SWITCH_OFF, SWITCH_ON } from '../worker/src/switch.ts';

/**
 * The sample (`src/main.ts` imports it) is built by `just tycho data` and
 * gitignored: refuse to build or serve without it, or with a file that isn't
 * the one `data/MANIFEST.json` records.
 */
function checkSample() {
  const path = fileURLToPath(new URL('../data/gcat.parquet', import.meta.url));
  const manifest = JSON.parse(readFileSync(new URL('../data/MANIFEST.json', import.meta.url), 'utf8')) as Record<string, { sha256?: string }>;
  const pinned = manifest['gcat.parquet']?.sha256;
  if (!existsSync(path)) throw new Error(`apps/tycho/data/gcat.parquet is missing: build it with \`just tycho data\``);
  if (!pinned) throw new Error(`apps/tycho/data/MANIFEST.json records no gcat.parquet: build it with \`just tycho data\`, which records it`);
  const found = createHash('sha256').update(readFileSync(path)).digest('hex');
  if (found !== pinned) {
    throw new Error(`apps/tycho/data/gcat.parquet has SHA-256 ${found}, but data/MANIFEST.json records ${pinned}: build it again with \`just tycho data\``);
  }
}
checkSample();

/**
 * `virtual:tycho-sample`: what the first screen's sample row says before
 * the download, from `data/MANIFEST.json` (its title is the design's: the
 * row names GCAT, so the credit is there before the download).
 */
function sampleFacts(): Plugin {
  const id = 'virtual:tycho-sample';
  const manifest = fileURLToPath(new URL('../data/MANIFEST.json', import.meta.url));
  return {
    name: 'tycho:sample',
    resolveId: (source) => (source === id ? `\0${id}` : undefined),
    load(resolved) {
      if (resolved !== `\0${id}`) return;
      this.addWatchFile(manifest);
      const entry = (JSON.parse(readFileSync(manifest, 'utf8')) as Record<string, { rows: number; bytes: number }>)['gcat.parquet']!;
      return `export default ${JSON.stringify({ title: 'GCAT, every object launched to orbit', rows: entry.rows, bytes: entry.bytes })};`;
    },
  };
}

/**
 * The switch between the page's two states, as the Worker answers it
 * (`worker/src/switch.ts`), on the dev and preview servers: its two
 * endpoints, a form's `POST` from the page alone, setting or clearing the
 * cookie (`LOCAL_COOKIE`, not `Secure`: Safari doesn't hold
 * `http://localhost` secure) and sending the page; and the page served
 * marked remote while it's on. The build writes the page's marked copy
 * beside it (`REMOTE_PAGE`), which the Worker and the preview serve in the
 * page's place and never at its own path; dev marks each request's page as
 * it renders it. Before every other middleware (`enforce: 'pre'`): the
 * preview's brotli and Vite's fallback would otherwise answer first.
 */
function remoteSwitch(): Plugin {
  const header = (req: IncomingMessage) => (name: string) => {
    const value = req.headers[name];
    return Array.isArray(value) ? value.join(', ') : (value ?? null);
  };
  /** The request's path, decoded as the static servers read it (so
   *  `/%69ndex.remote.html` is the copy's path); null if it won't decode. */
  const pathOf = (req: IncomingMessage) => {
    try {
      return decodeURIComponent(new URL(req.url ?? '/', 'http://x').pathname);
    } catch {
      return null;
    }
  };
  const answer = (res: ServerResponse, status: number, headers: OutgoingHttpHeaders, body = '') => {
    res.writeHead(status, { ...headers, ...(body ? { 'Content-Type': 'text/plain; charset=utf-8' } : {}) });
    res.end(body);
  };
  /** The endpoints, and the marked copy refused at its own path; else
   *  whether the request is for the page with the switch on. */
  const handle = (req: IncomingMessage, res: ServerResponse, headers: OutgoingHttpHeaders, scheme: string): 'page' | 'answered' | null => {
    const path = pathOf(req);
    if (path === null) return null;
    if (path === SWITCH_ON || path === SWITCH_OFF) {
      const refused = refusal(req.method ?? 'GET', header(req), `${scheme}://${req.headers.host}`);
      if (refused) answer(res, refused.status, { ...headers, ...(refused.status === 405 ? { Allow: 'POST' } : {}) }, refused.reason);
      else answer(res, 303, { ...headers, Location: '/', 'Set-Cookie': setCookie(path === SWITCH_ON, true), 'Cache-Control': 'no-store' });
      return 'answered';
    }
    // The copy by any name a static server takes for it: its file, its
    // `.br`, and the preview's html fallback (`/index.remote`).
    if (path.startsWith(`/${REMOTE_PAGE.replace(/\.html$/, '')}`)) {
      answer(res, 404, headers, 'Not found');
      return 'answered';
    }
    const page = (path === '/' || path === '/index.html') && (req.method === 'GET' || req.method === 'HEAD');
    return page && isOn(header(req), LOCAL_COOKIE) ? 'page' : null;
  };
  let outDir = 'dist';
  return {
    name: 'tycho:remote-switch',
    enforce: 'pre',
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    configureServer(server) {
      const headers = server.config.server.headers ?? {};
      const scheme = server.config.server.https ? 'https' : 'http';
      server.middlewares.use((async (req, res, next) => {
        const handled = handle(req, res, headers, scheme);
        if (handled === 'answered') return;
        if (handled === null) return next();
        try {
          const source = readFileSync(join(server.config.root, 'index.html'), 'utf8');
          const html = markRemote(await server.transformIndexHtml(req.url ?? '/', source, req.originalUrl));
          res.writeHead(200, { ...headers, 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-cache', Vary: 'Cookie' });
          res.end(req.method === 'HEAD' ? undefined : html);
        } catch (error) {
          next(error);
        }
      }) as Connect.NextHandleFunction);
    },
    configurePreviewServer(server) {
      const headers = server.config.preview.headers ?? {};
      const scheme = server.config.preview.https ? 'https' : 'http';
      server.middlewares.use((req, res, next) => {
        // The marked copy in the page's place; the preview's brotli and
        // static server send it.
        if (handle(req, res, headers, scheme) === 'page') req.url = `/${REMOTE_PAGE}`;
        if (!res.writableEnded) next();
      });
    },
    writeBundle(_options, bundle) {
      const page = bundle['index.html'];
      if (page?.type !== 'asset') throw new Error('the build wrote no index.html to mark remote');
      writeFileSync(join(outDir, REMOTE_PAGE), markRemote(String(page.source)));
    },
  };
}

/**
 * The instructions (`/llms.txt`) as Cloudflare's static assets serve them,
 * on the dev and preview servers: UTF-8 said in its type, which Vite's own
 * static servers leave off (the text holds a "…"). From `public/` in dev
 * and the build's copy in preview; the schema's JSON needs nothing.
 */
function instructionsType(): Plugin {
  const serve = (dir: () => string, headers: () => OutgoingHttpHeaders): Connect.NextHandleFunction => (req, res, next) => {
    const path = new URL(req.url ?? '/', 'http://x').pathname;
    if (path !== '/llms.txt' || (req.method !== 'GET' && req.method !== 'HEAD')) return next();
    const body = readFileSync(join(dir(), 'llms.txt'));
    res.writeHead(200, { ...headers(), 'Content-Type': 'text/plain; charset=utf-8', 'Content-Length': body.length, 'Cache-Control': 'no-cache' });
    res.end(req.method === 'HEAD' ? undefined : body);
  };
  let outDir = 'dist';
  return {
    name: 'tycho:instructions-type',
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    configureServer(server) {
      server.middlewares.use(serve(() => server.config.publicDir, () => server.config.server.headers ?? {}));
    },
    configurePreviewServer(server) {
      server.middlewares.use(serve(() => outDir, () => server.config.preview.headers ?? {}));
    },
  };
}

export default defineConfig(
  seizaViteConfig(
    {
      // What first paint waits on. DuckDB's bundles and React (`src/main.ts`)
      // load after it and must not be listed here.
      preload: ['tycho_bg.wasm', 'IBMPlexSans-Regular.ttf'],
      // No page may frame Tycho, on every server as on the Worker.
      headers: FRAMING_HEADERS,
    },
    {
      plugins: [
        tailwindcss(),
        sampleFacts(),
        // The frame, as HTML: the page before the wasm and before React.
        prerender<typeof Prerender>({ module: '/src/frame/prerender.tsx', render: ({ render }) => render(), plugins: [sampleFacts()] }),
        // The page's two states: the switch's endpoints and the page marked.
        remoteSwitch(),
        instructionsType(),
        duckdb(),
      ],
      build: {
        rolldownOptions: {
          output: {
            // The frame's stylesheet by a name of its own, so the size
            // report's first-paint parts tell it from the entry's JS.
            assetFileNames: ({ names }) => (names.some((name) => name.endsWith('.css')) ? 'assets/frame-[hash][extname]' : 'assets/[name]-[hash][extname]'),
          },
          // React's "use client" means nothing in a client bundle.
          onwarn: (warning, warn) => {
            if (warning.code === 'MODULE_LEVEL_DIRECTIVE' && warning.message.includes('"use client"')) return;
            warn(warning);
          },
        },
      },
    },
  ),
);
