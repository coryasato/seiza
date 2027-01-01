import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import type { IncomingMessage, OutgoingHttpHeaders, ServerResponse } from 'node:http';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Connect, type Plugin } from 'vite';
import tailwindcss from '@tailwindcss/vite';
import { duckdb } from '@seiza/duckdb/vite';
import { prerender } from '@seiza/web/prerender';
import { brotli } from '@seiza/web/brotli';
import { seizaViteConfig } from '@seiza/web/vite';
import type * as Prerender from './src/frame/prerender.tsx';
import { pageHeaders, pagePolicy, REST_HEADERS, SCRIPT_HASHES, STYLE_ATTRIBUTE_HASHES, type PageState } from '../worker/src/policy.ts';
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
 * `virtual:tycho-xlsx`: how large Tycho's reader of `.xlsx` is as it is
 * served (`pkg/xlsx/`, built by `just tycho wasm`; brotli, as `just tycho
 * build` prints it), for the Connections section's "Load it (195 KiB)": the
 * build's own figure, never typed. 0 where the module isn't built yet.
 */
function xlsxFacts(): Plugin {
  const id = 'virtual:tycho-xlsx';
  const wasm = fileURLToPath(new URL('./pkg/xlsx/tycho_xlsx_bg.wasm', import.meta.url));
  return {
    name: 'tycho:xlsx',
    resolveId: (source) => (source === id ? `\0${id}` : undefined),
    load(resolved) {
      if (resolved !== `\0${id}`) return;
      this.addWatchFile(wasm);
      let bytes = 0;
      try {
        bytes = brotli(readFileSync(wasm)).length;
      } catch {
        // Not built yet: no size is said.
      }
      return `export default ${JSON.stringify({ bytes })};`;
    },
  };
}

/**
 * `virtual:tycho-rule`: the page's connection policy in each state, as
 * Tycho's build writes it (`worker/src/policy.ts`), for the Connections
 * section to quote. Its text alone: imported by React's chunk, so it adds
 * no file of its own and nothing before the first frame (the module
 * itself imports the engine's Trusted Types names, which a chunk would
 * otherwise share with the engine's).
 */
function ruleText(): Plugin {
  const id = 'virtual:tycho-rule';
  return {
    name: 'tycho:rule',
    resolveId: (source) => (source === id ? `\0${id}` : undefined),
    load(resolved) {
      if (resolved !== `\0${id}`) return;
      return `export default ${JSON.stringify({ strict: pagePolicy('strict'), remote: pagePolicy('remote') })};`;
    },
  };
}

/**
 * The page in its state, and the switch between the two, as the Worker
 * answers them (`worker/src/switch.ts`, `worker/src/policy.ts`), on the dev
 * and preview servers: the switch's two endpoints, a form's `POST` from
 * the page alone, setting or clearing the cookie (`LOCAL_COOKIE`, not
 * `Secure`: Safari doesn't hold `http://localhost` secure) and sending the
 * page; and the page itself, answered here in either state with its
 * state's connection policy (dev's widened for Vite's own client), since
 * every other answer carries the policy for the rest (`REST_HEADERS`, the
 * servers' headers). The build writes the page's marked copy beside it
 * (`REMOTE_PAGE`), which the Worker and the preview serve in the page's
 * place and never at its own path; dev marks each request's page as it
 * renders it. Before every other middleware (`enforce: 'pre'`): the
 * preview's brotli and Vite's own index would otherwise answer first.
 */
function pageInItsState(): Plugin {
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
   *  the page's state if the request is for the page. */
  const handle = (req: IncomingMessage, res: ServerResponse, headers: OutgoingHttpHeaders, scheme: string): PageState | 'answered' | null => {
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
    if (!page) return null;
    return isOn(header(req), LOCAL_COOKIE) ? 'remote' : 'strict';
  };
  /** The page's own headers beside the server's, as the Worker sends them. */
  const pageAnswer = (headers: OutgoingHttpHeaders, state: PageState, dev: boolean): OutgoingHttpHeaders => ({
    ...headers,
    ...pageHeaders(state, { dev }),
    'Content-Type': 'text/html; charset=utf-8',
    'Cache-Control': 'private, no-cache, no-transform',
    Vary: 'Accept-Encoding, Cookie',
  });
  let outDir = 'dist';
  return {
    name: 'tycho:page-in-its-state',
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
          const html = await server.transformIndexHtml(req.url ?? '/', source, req.originalUrl);
          res.writeHead(200, pageAnswer(headers, handled, true));
          res.end(req.method === 'HEAD' ? undefined : handled === 'remote' ? markRemote(html) : html);
        } catch (error) {
          next(error);
        }
      }) as Connect.NextHandleFunction);
    },
    configurePreviewServer(server) {
      const headers = server.config.preview.headers ?? {};
      const scheme = server.config.preview.https ? 'https' : 'http';
      server.middlewares.use((req, res, next) => {
        const handled = handle(req, res, headers, scheme);
        if (handled === 'answered') return;
        if (handled === null) return next();
        let body: Buffer;
        try {
          body = readFileSync(join(outDir, handled === 'remote' ? REMOTE_PAGE : 'index.html'));
        } catch (error) {
          return next(error);
        }
        // Brotli at quality 11, as the deploy writes it and the preview
        // sends the rest of the build.
        const br = String(req.headers['accept-encoding'] ?? '').includes('br');
        if (br) body = brotli(body);
        res.writeHead(200, { ...pageAnswer(headers, handled, false), ...(br ? { 'Content-Encoding': 'br' } : {}), 'Content-Length': body.length });
        res.end(req.method === 'HEAD' ? undefined : body);
      });
    },
    writeBundle(_options, bundle) {
      const page = bundle['index.html'];
      if (page?.type !== 'asset') throw new Error('the build wrote no index.html to mark remote');
      writeFileSync(join(outDir, REMOTE_PAGE), markRemote(String(page.source)));
    },
  };
}

/** `text` with the character references a prerender writes in an
 *  attribute read back, as the browser hashes the attribute's value. */
const unescapeAttribute = (text: string) =>
  text.replace(/&(?:quot|amp|lt|gt|#39|#x27);/g, (entity) => ({ '&quot;': '"', '&amp;': '&', '&lt;': '<', '&gt;': '>', '&#39;': "'", '&#x27;': "'" })[entity]!);
const sha256 = (text: string) => `'sha256-${createHash('sha256').update(text).digest('base64')}'`;

/**
 * The build fails on a built page the connection policy would refuse a
 * part of (`worker/src/policy.ts`): an inline script or a `style`
 * attribute whose hash the policy doesn't name (a change to
 * `index.html`'s theme script, or to Base UI's hidden input, without its
 * hash), an inline `<style>`, or an inline event handler. GPUI's four
 * `style` attributes are set at run time, never in the built page.
 */
function policyHashes(): Plugin {
  return {
    name: 'tycho:policy-hashes',
    apply: 'build',
    writeBundle(_options, bundle) {
      const page = bundle['index.html'];
      if (page?.type !== 'asset') throw new Error('the build wrote no index.html to read against the connection policy');
      const html = String(page.source);
      const refused: string[] = [];
      for (const match of html.matchAll(/<script\b(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/gi)) {
        const hash = sha256(match[1]!);
        if (!(SCRIPT_HASHES as readonly string[]).includes(hash)) refused.push(`an inline script, ${hash}: ${match[1]!.trim().slice(0, 80)}`);
      }
      for (const match of html.matchAll(/\sstyle=(?:"([^"]*)"|'([^']*)')/gi)) {
        const value = unescapeAttribute(match[1] ?? match[2]!);
        const hash = sha256(value);
        if (!(STYLE_ATTRIBUTE_HASHES as readonly string[]).includes(hash)) refused.push(`a style attribute, ${hash}: ${value.slice(0, 80)}`);
      }
      for (const match of html.matchAll(/<style\b[^>]*>/gi)) refused.push(`an inline <style>: ${match[0]}`);
      for (const match of html.matchAll(/<[a-z][^>]*\son[a-z]+\s*=/gi)) refused.push(`an inline event handler: ${match[0].slice(0, 80)}`);
      if (refused.length > 0) {
        throw new Error(
          `the built page holds what its connection policy would refuse (worker/src/policy.ts names each hash it allows; add one there only for a source read and decided):\n  ${refused.join('\n  ')}`,
        );
      }
    },
  };
}

const INSTRUCTIONS_TYPE = 'text/plain; charset=utf-8';

/**
 * The instructions (`/llms.txt`) with UTF-8 said in their type (the text
 * holds a "…"), which Vite's own static servers leave off, and Cloudflare's
 * in production too, though `wrangler dev` adds it. On the dev and preview
 * servers, from `public/` and the build's copy; in the build, by a rule of
 * their own in `_headers`. The schema's JSON needs nothing.
 */
function instructionsType(): Plugin {
  const serve = (dir: () => string, headers: () => OutgoingHttpHeaders): Connect.NextHandleFunction => (req, res, next) => {
    const path = new URL(req.url ?? '/', 'http://x').pathname;
    if (path !== '/llms.txt' || (req.method !== 'GET' && req.method !== 'HEAD')) return next();
    const body = readFileSync(join(dir(), 'llms.txt'));
    res.writeHead(200, { ...headers(), 'Content-Type': INSTRUCTIONS_TYPE, 'Content-Length': body.length, 'Cache-Control': 'no-cache' });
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
    generateBundle: {
      // After shared-web's plugin has written the file.
      order: 'post',
      handler(_options, bundle) {
        const file = bundle['_headers'];
        if (file?.type !== 'asset') throw new Error("the build has no `_headers` to name the instructions' type in");
        file.source = `${String(file.source)}/llms.txt\n  Content-Type: ${INSTRUCTIONS_TYPE}\n`;
      },
    },
  };
}

export default defineConfig(
  seizaViteConfig(
    {
      // What first paint waits on. DuckDB's bundles and React (`src/main.ts`)
      // load after it and must not be listed here.
      preload: ['tycho_bg.wasm', 'IBMPlexSans-Regular.ttf'],
      // By a script of the head's, not links: Safari downloads a preloaded
      // one twice.
      earlyFetch: true,
      // Every answer but the page's carries the policy for the rest, with
      // the headers beside it, on every server and in `_headers` as on the
      // Worker; the page is answered with its own (`pageInItsState`).
      headers: REST_HEADERS,
    },
    {
      plugins: [
        tailwindcss(),
        sampleFacts(),
        ruleText(),
        xlsxFacts(),
        // The frame, as HTML: the page before the wasm and before React.
        prerender<typeof Prerender>({ module: '/src/frame/prerender.tsx', render: ({ render }) => render(), plugins: [sampleFacts(), xlsxFacts()] }),
        // The page in its state, with its policy, and the switch's endpoints.
        pageInItsState(),
        policyHashes(),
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
