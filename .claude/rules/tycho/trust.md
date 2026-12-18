---
paths:
  - "apps/tycho/worker/src/policy.ts"
  - "apps/tycho/worker/test/policy.test.ts"
  - "apps/tycho/web/src/first.ts"
  - "apps/tycho/web/src/trust.ts"
  - "apps/tycho/web/src/engine/watch.ts"
  - "apps/tycho/web/src/frame/connections.tsx"
  - "apps/tycho/crate/src/trust.rs"
  - "apps/tycho/crate/src/trust/**"
  - "apps/tycho/perf/trust.ts"
  - "apps/tycho/perf/policy.ts"
---

# Trust (Tycho)

The connection policy the browser enforces on the page, the Engine tab's Connections section that says what it enforces and what was counted, its doors, the offline line, and their checks. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`. Why each choice: `docs/DECISIONS.md`, "Scope", the Trust entries of 2026-12-16 and 2026-12-17; how each was found, [the notes](../../../docs/research/tycho-trust.md) at the repo root.

## The policy (`worker/src/policy.ts`)

- **One module, one text a state:** the strict page's (`connect-src 'self'`), the remote state's (`connect-src` widened to `https:`, `http://localhost:*`, and `http://127.0.0.1:*`, every other directive the same), `REST_POLICY` (`default-src 'none'; frame-ancestors 'none'`) on every answer that isn't the page, dev's widening (`DEV_WIDENING`: Vite's WebSocket and its injected styles, never sent by the Worker or the preview), and the headers beside it (`BESIDE`: `X-Frame-Options`, `nosniff`, `Referrer-Policy: same-origin`, the `Permissions-Policy`). The Worker sends it on every answer it writes (`worker/src/index.ts`), Tycho's plugin answers the page in its state on dev and preview (`web/vite.config.ts`, `pageInItsState`), and `_headers` carries the rest's text to the static files (`/llms.txt`, `/llms-actions.json`). A header, never a `<meta>`; no `report-to`, since a report would carry a blocked address to Tycho's logs.
- **Every source has its reason in the module's comments,** and a change to one is a decision (`docs/DECISIONS.md`, "Scope"). The bench (`just tycho policy`) is where a new source shows first: run it after a bump of gpui-kit, Base UI, React, or DuckDB-Wasm.
- **A hash is the build's to hold:** the theme script's, and the one `style` attribute's (Base UI's hidden input) under `'unsafe-hashes'`; GPUI's safe-area probes are styled through CSSOM since gpui_platform_web 0.3.0 and need none. The build fails on an inline script, a `style` attribute, an inline `<style>`, or an event handler the module doesn't name (`policyHashes`); what's set at run time is held by the checks through the page, whose console fails on a refusal. Base UI's own `<style>` is off (`CSPProvider` with `disableStyleElements`, its rule in `frame.css`).
- **Trusted Types name the engine's two policies** (`engines/duckdb/web/src/trusted-types.ts`, the engine's `trustedTypes` option): its `blob:` worker and the worker's `importScripts`. The page's is kept on the global, so a Retry that imports the engine's chunk again makes none twice.
- **What the policy can't stop is closed in the code:** a navigation, a window opened, and a WebRTC connection. `web/src/first.ts`, the entry's first import, deletes WebRTC's constructors before any other module runs (a fresh `about:blank` frame's realm keeps them whole), and `web/scripts/page-rules.ts` fails on a use of them, a frame made or reached, a window opened, a `location` assigned, or an `href` built from the app's state (`web/CLAUDE.md`). **The switch is bounded by `script-src` alone** against the page's own script: a cookie of its name set by script, or its form posted with no press, turns it on (decided left, 2026-12-16).

## The section

- **The page collects, the app writes:** `web/src/trust.ts` (the entry's second import) hears the page's refusals from its start and reads Chromium's buffered reports once; after the first frame it observes the page's Resource Timing (buffered), takes DuckDB's worker's own timeline and refusals through the watch (`web/src/engine/watch.ts`, Tycho's plugin of the engine, first in `engine/plugins.ts`' list so its listener is in the worker before anything else and its port is the worker's first message), reads the export directory's files from their own handles (`export.ts`, `exportKept`), and hands it all to the app as `PageCounts` in one call at most once a frame (`App.page_counts`). **It reads the storage again** as this tab's exports change it, as the section is shown or its door pressed (`readStoredAgain`), and as the tab becomes visible: another tab may have exported or removed a copy. `crate/src/trust.rs` writes every word (natively tested, `trust/tests.rs`), published as the frame's `trust`; `connections.tsx` draws it, and `TrustNews`, in the frame, says a site's first refusal and the offline line once each.
- **What a count is:** the files this visit's browser reported, by address and decoded size. A return visit differs by browser: Firefox leaves out a face it had in memory, WebKit lists a cached file at 0 bytes, Chromium gives the sizes; `README.md` says so. A refusal of no connection (`inline`, `eval`, `data:`, `blob:`) is never counted, and a refused address is cut to its host, drawn as text, never a link. **Some WebKit versions report no refusal from DuckDB's worker** (enforced; report-only they do; 27.2 does): the section's line says it may not in WebKit, withdrawn once the worker reports one (`workerRefused`, set by the worker's path alone, and by a refusal the section counts: a worker's `blob:` or `eval` refusal proves nothing).
- **The offline line is the app's** from the page's `loaded` (React in, the faces settled) and DuckDB locked, withdrawn while DuckDB is down. A restart needs the network (the Parquet extension is `no-cache`), which "Restart DuckDB"'s ask says. `navigator.onLine` is read by nothing.
- **The doors:** the status bar's "Local only" (or the remote state's words) and the phone's file head, each a `data-action="connections"` button once a file is open (`core.ts`, `openConnections`), text before one.

## Its checks

- **Trust through the page** (`just tycho trust [--only headers,tour,refused,channels,control,stored,remote,switch,offline,load] [--browsers …] [--port n]`, `perf/trust.ts`; steps in its header): in three browsers, on the release build it serves itself through a gate that can hold, slow, refuse, or cut, with a second and a third origin that record what reaches them, judged: the policy as served (the preview's and the Worker's under `wrangler dev`, whose 404 the preview has none of), the section's words against `trust.rs`' own text and its counts against what Playwright heard, refusals merged and capped, every way out from the page and the worker, the engine without its lockdown, what is stored against the list, the remote state, the switch from elsewhere, and the network cut after the load (through the Worker, whose caching is production's) and during it. About 8 minutes. Run it on the release build after a change to the policy, the collector, the section, the doors, the switch, or the engine's start.
- **The policy's bench, by hand** (`just tycho policy`, `perf/policy.ts`): what a candidate text needs and stops; judges nothing (`perf/CLAUDE.md`).
- **The Worker's tests** (`just tycho worker-check`): each text parses, names no host but those decided, and differs only where decided (`worker/test/policy.test.ts`), and the Worker sends them (`worker/test/index.test.ts`, `worker/scripts/check.ts`).
- **By hand, at "Ship the rebuild":** the header read in production, the zone's settings that rewrite a page checked off, and a file dropped with the machine's network off (`PLAN.md`).
