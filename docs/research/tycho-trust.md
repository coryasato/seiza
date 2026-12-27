# Tycho: the connection policy, tried

Research for Tycho's "Trust" (`apps/tycho/PLAN.md`): the third layer between a visitor's file and anywhere else, a Content-Security-Policy the browser enforces whatever Tycho's code does. The security model it sits in is in [`tycho-workbench.md`](tycho-workbench.md), "Security" and "Trust". **Everything here is a proposal with its evidence;** the owner's forms decided each on 2026-12-16, mostly as proposed, and the decisions are in `apps/tycho/docs/DECISIONS.md`, "Scope" (the seven Trust entries of that day), and `engines/duckdb/docs/DECISIONS.md`. Where one differs from what this file proposes, the decision holds.

The bench is `apps/tycho/perf/policy.ts` (`just tycho policy`): a proxy of its own puts a candidate policy on the release build, a second origin (cross-site) and a third (same-site) record every request that reaches them, and every violation is heard three ways (the document's `securitypolicyviolation` event, the same event inside each worker made from a `blob:`, and the browser's own report). No context sets `bypassCSP`. Run 2026-12-16 on the build at `0416198`, in Playwright's Chromium, Firefox, and WebKit, headless, on macOS.

The same bench tried what the policy's panel and "works offline" rest on, the same day on the same build: "Offline" and "What a page can count", below.

## The policy the build runs under

The strict page's, as tried:

```
default-src 'none';
script-src 'self' 'wasm-unsafe-eval' 'sha256-<the theme script>';
style-src 'self';
style-src-attr 'unsafe-hashes' 'sha256-<five style attributes>';
img-src 'self' data:;
font-src 'self';
connect-src 'self';
worker-src blob:;
base-uri 'none';
form-action 'self';
frame-ancestors 'none'
```

568 bytes with its six hashes. The page in its remote state differs in one directive: `connect-src 'self' https: http://localhost:* http://127.0.0.1:*`. Everything that isn't the page went out with `default-src 'none'; frame-ancestors 'none'` (42 bytes).

**Under it, enforced, the whole tour ran in three browsers with no violation and no console error:** the page's load, the engine's lock, React's hydration, the theme, the sample, a filter, a sort, a grouping, the panel's tabs, the columns list, a row copied, Share's two copies of the context, `export csv` and `export parquet` saved (each by a `blob:` download), DuckDB stopped and started again, and a Parquet file and a CSV dropped in fresh pages. No request left the origin.

### What each source is there for

Read from the tour under `default-src 'none'`, report-only, which lists everything the build asks for. The three browsers agree but where noted.

| Directive | Source | What needs it |
|---|---|---|
| `script-src` | `'self'` | The entry module, React's chunk and the engine's chunk (two dynamic imports), and DuckDB's worker script, which the worker's `blob:` wrapper loads with `importScripts` by its same-origin address |
| | `'sha256-…'` | The one inline script, which sets `data-theme` before the page paints (`web/index.html`) |
| | `'wasm-unsafe-eval'` | The app's wasm on the page and DuckDB's in its worker, the Parquet extension's module with it (1,060 compilations reported from the worker in one tour: DuckDB-Wasm compiles as it links). Nothing more is needed for the extension |
| `style-src` | `'self'` | The frame's one stylesheet |
| `style-src-attr` | five hashes, `'unsafe-hashes'` | Five `style` attributes, none of them Tycho's own: below |
| `img-src` | `data:` | The page's empty favicon (`<link rel="icon" href="data:,">`), asked for by Chromium and Firefox and not by WebKit; and `perf/smoke.ts`' screenshot, decoded in the page |
| `font-src` | `'self'` | The three faces loaded by address (`new FontFace(…, 'url(…)')`: Medium, SemiBold, Mono) |
| `connect-src` | `'self'` | The app's wasm and the Regular face (fetched, then registered from bytes), DuckDB's wasm and the Parquet extension (from the worker), and the sample |
| `worker-src` | `blob:` | DuckDB's worker, made from a `blob:` wrapper; made again on each restart |

**What the code said it might meet, and didn't:**

- **`eval`: never called.** No browser reported one, on the page or in the worker. The wasm's glue imports `eval` for `wasm_thread`, which GPUI's web layer spawns threads with. Its `multithreaded` feature is compiled into Tycho's build (gpui-kit takes it by default), and `shared/src/bootstrap.rs` turns threads off as the platform starts (`false`, its first argument), so nothing is spawned: one worker is made in the whole tour, DuckDB's. DuckDB-Wasm's worker script holds five `eval` calls of Emscripten's (dynamic linking's `EM_ASM` path, `emscripten_run_script`); loading the Parquet extension reaches none of them. So no `'unsafe-eval'`, and a build that turns threads on, or an extension that links differently, would show here first.
- **Inline styles from the frame: none.** Eleven of the frame's modules write `style={…}`; React sets each through the style object once it runs, which no policy stops, and the prerendered page holds none of them.
- **A `blob:` download asks nothing of the policy** in any browser: both exports saved.
- **The worker takes its maker's policy in all three browsers.** Chromium and Firefox fire the worker's violations inside the worker; WebKit fires them at the document while the policy is report-only, and nowhere once it is enforced ("What was refused", below). Either way the engine has no policy of its own to lose: the page's is the whole of layer 3 for it.

### Five style attributes, by hash

The candidate without them (`style-src 'self'` alone) ran the tour too, and refused five `style` attributes, the same five in each browser:

- **Four are GPUI's:** its web layer measures the safe-area insets with four probes it styles by `setAttribute("style", …)` (`gpui-pre-web` 0.3.12, `viewport.rs`, `safe_area_probe`), one string an edge. Refused, the probes read 0: nothing to see on a desktop, and a wrong inset on a phone with a notch.
- **One is Base UI's:** the Autocomplete's hidden input, prerendered with its visually-hidden style as an attribute. Refused, an unstyled `<input>` shows on the first screen until React replaces it.

Each is a fixed string, so each has a hash. Three ways to carry them, each tried or priced:

1. **By hash** (`style-src-attr 'unsafe-hashes'` and five `'sha256-…'`): tried, enforced, three browsers, no violation. About 300 bytes of the header. A bump of gpui-kit or Base UI that changes a string breaks its hash, loudly: the check through the page fails on any violation.
2. **`style-src-attr 'unsafe-inline'`:** any `style` attribute applies. What that gives an attacker who can write an attribute is small here, since a style's `url(…)` is still held by `img-src` and `font-src` (the channels below: a style attribute's background to another host is refused), but it is a wider thing to say.
3. **The sources removed:** GPUI's four are an upstream ask (it sets every other style through the style object); Base UI's is its own markup.

Proposed: by hash, the hashes committed in the policy's module, and the build failing when the built page holds an inline script or style attribute whose hash the module doesn't name (GPUI's four are set at run time, so the check through the page holds those).

### Without a keyword

- **Without `'wasm-unsafe-eval'`:** all three browsers refuse to compile the app's wasm and the page never draws. WebKit enforces it though its report-only run reported nothing for it.
- **Without `data:` in `img-src`:** the tour runs; Chromium and Firefox refuse the favicon and say so in the console, which every check that hears console errors would fail on. Kept: `data:` in `img-src` fetches nothing.

### Trusted Types

`require-trusted-types-for 'script'`, report-only, over the whole tour, in three browsers (all three report it): **two sinks, both the engine's,** and nothing from React, Base UI, or the wasm's glue. The page's `new Worker(<blob: address>)` (`engines/duckdb/web/src/engine.ts`, `startWorker`), and the wrapper's `importScripts(<DuckDB's script>)` inside the worker. So it is affordable: one named policy in the engine for the worker's address and one in the wrapper for the script's, each passing only the address the engine itself built, and `trusted-types <its name>` in the header. It adds a second wall behind `script-src` (no string reaches a script sink unnamed), at the cost of a change to the engine that the observatory's build also takes. The queued spec proposed it as out if the frame couldn't run under it; the frame can.

## Where the policy is sent

Read against the build:

- **The Worker** runs first for the page, the marked copy's path (`/index.remote.html*`, a 404), `/assets/*`, and `/duckdb-ext/*` (`worker/wrangler.toml`, `run_worker_first`), answers the switch's two endpoints since no asset matches them, and puts its headers on everything it writes: its 404s, 405s, and the switch's 303 too.
- **`_headers`** covers what the Worker doesn't run for: `/llms.txt`, `/llms-actions.json`, and, once a deploy has written it, `/index.html.br` (the page's bytes as brotli, which the Worker serves at `/`; at its own path it is no document). `shared-web`'s Vite config writes `_headers` from the isolation headers and an app's own (`SeizaViteOptions.headers`), one set for every path.
- **The dev and preview servers** send the same option's headers on every answer, the page included.
- **The page is one of two files,** by the switch's cookie: the Worker picks it, and so does Tycho's own Vite plugin on the dev and preview servers.

Proposed:

1. **A response header, never a `<meta>`.** A `<meta>` can't carry `frame-ancestors`, can't be report-only, and binds nothing parsed before it.
2. **Two texts: the page's, by its state, and one for everything else** (`default-src 'none'; frame-ancestors 'none'`). Every run above sent the second on every answer that wasn't the page, the worker's script, both wasm files, the fonts, the stylesheet, the extension, and the sample among them, and nothing broke in any browser: a policy on a subresource binds nothing. What it buys is that nothing served from Tycho's origin can be opened as a document without a policy, which today guards nothing (the build holds no second HTML or SVG file, and the page's marked copy is a 404 at its own path) and tomorrow guards whatever is added. It costs 20 bytes an answer over the `frame-ancestors 'none'` sent now. Against it: the page alone.
3. **`shared-web` needs no new option, if Tycho's plugin answers its own page.** The queued spec expected one, so `_headers` could tell the page from the rest. But `_headers` never serves Tycho's page (the Worker does), so the option as it is, given the second text, is right for every path `_headers` covers, and the other apps' builds are untouched.
4. **The dev and preview servers are where that condition bites.** They send the option's one set on every answer, the page included, and the page's text depends on the cookie, which only Tycho's plugin reads. Today that plugin answers the page itself only in dev and only in its remote state; in preview it rewrites the request, and `shared-web`'s server sends the bytes with the option's headers. So with the second text in the option, the page would go out under `default-src 'none'` on both servers unless Tycho's plugin answers the page itself, in both states, on both. That is the build's part, and it is what "no new option" costs; against it, the option widened to take a second set for the document, as the queued spec had it.
5. **One module, the Worker's** (`worker/src/policy.ts`, beside `headers.ts` and `switch.ts`, which Tycho's Vite config already imports): the two states' texts, the text for the rest, dev's widening, and the hashes as committed constants. The build recomputes every inline script's and style attribute's hash from the built page and fails when one isn't named; a Worker test reads the header on the page in each state, an asset, an extension, a 404, and the 303; `worker/scripts/check.ts` reads it beside the isolation headers. Against a generated file: the Worker's tests would need a build first, and the committed text is what a reader checks the served header against.
6. **Dev sends the same policy, widened by what Vite's dev server needs** (its client's WebSocket and its injected `<style>` elements), named in the module, so a violation shows in dev first. Not tried here: the dev server's needs are read from Vite, and tried when the module is built. Against it: report-only in dev.

**The bytes.** No body changes and the wasm doesn't. The page's answer gains about 545 bytes of header and each other answer 20, before compression; five answers are in the first-paint set.

**What a policy breaks in the checks,** for the part that sends it (every script serves the release build through `vite preview`, so each runs under the policy from then on):

- **Six scripts evaluate a predicate in the page with `new Function`** (`command.ts`, `engine.ts`, `lockdown.ts`, `read.ts`, `recovery.ts`, `view.ts`): refused without `'unsafe-eval'`. Each becomes a function passed to the page.
- **`smoke.ts`' `isPainted`** decodes a screenshot from a `data:` URL in the page: allowed while `img-src` holds `data:`, which the favicon needs anyway.
- **Scripts that read a file from a host of their own on the strict page** through `?bench`'s bridge (`lockdown.ts`' remote cases, `remote-hosts.ts`, `remote-cost.ts`): refused by `connect-src 'self'`, as they should be. Each turns the switch on first, as `remote.ts` and `context.ts` do.
- **Nothing else:** no script adds a script or style tag, and Playwright's own `evaluate` and init scripts run under the policy in all three browsers (the bench is written with them).

## The page's two states, and the switch

- **The strict page refuses another host:** a `fetch` of the second origin is refused by `connect-src 'self'` in three browsers.
- **The page's policy follows its state.** With the switch turned on by its own form, the page came back marked remote under the wider `connect-src`, and a Parquet file on the second origin opened and sorted, read by range (8 to 10 requests heard there, a `HEAD` and `GET`s), in three browsers; turned off, the page was strict again. The second origin is `http://127.0.0.1`, so this ran the text's loopback source; nothing here tried an `https:` host.
- **The remote text allows fewer loopback forms than the app takes.** The app takes `localhost`, `[::1]`, and any `127.x.x.x` (`apps/tycho/crate/src/remote.rs`, `loopback`); `http://localhost:* http://127.0.0.1:*` allows the first and one of the last. An address the app accepts on `[::1]` or `127.0.0.2` would be refused by the policy, with the browser's words and none of Tycho's. To decide at the forms: the policy widened (`http://[::1]:*`; a `127.x` range can't be written), or the app narrowed to what the policy can say.
- **A `<meta>` policy can't narrow the remote state to one host,** in three browsers: once the page adds one naming the second origin alone, the page's own `fetch` of the third is refused, and so is a redirect from the second to the third (so a host that redirects each read to a CDN, as Hugging Face's does, stops working); and **the worker made before the `<meta>` isn't bound by it** (its `fetch` and its synchronous request to the third origin were both answered). So the remote state's `connect-src` names no host, as the research has it, and the narrowing is no option.
- **Every way of turning the switch on from another origin is refused,** against the Worker itself (`wrangler dev`), in three browsers, from a cross-site page and a same-site one: a form posted, a form's `GET`, a `fetch` with credentials, an image, a form in a frame, and a window opened. The page stayed strict after each. From the page itself a `fetch` `POST` is a 403, a `GET` a 405, and the marked copy at its own path a 404.
- **Two ways in from the page's own script, neither needing a press,** in Chromium and Firefox against the Worker, and in all three against the preview server, whose cookie isn't `Secure` (WebKit refuses a `Secure` cookie on `http://localhost`, so its run against the Worker shows nothing):
  - **The page's script can set the cookie itself.** `document.cookie = '__Host-tycho-remote=on; Path=/; Secure'` turned the switch on with no request to the endpoint. `HttpOnly` keeps a script from reading the server's cookie; it doesn't keep a script from making one of that name when none is there. The research's "the page can't read or set the cookie" is wrong in its second half. The same claim stands in `apps/tycho/docs/DECISIONS.md` ("Scope", 2026-12-10), `.claude/rules/tycho/remote.md`, and `worker/src/switch.ts`' comment.
  - **The page's script can post the form** with no press: `form.submit()` asks for no activation.

  What bounds both is `script-src`: only Tycho's own script runs on the page, and no command, action, or address writes script. To propose at the forms: leave it and say so (the switch is the visitor's against other sites, and against Tycho's own code it is as strong as `script-src`); or the endpoint also asks for `Sec-Fetch-User: ?1` (a press), which closes the unpressed post where a browser sends it and leaves the cookie; or the cookie's value signed by the Worker, which closes the cookie and needs a secret.
- **A shared cache can't hand one visitor the other state's page:** the page goes out `private` with `Vary: Cookie` in both states, which the Worker's tests and `worker/scripts/check.ts` already hold. Read, not run again.
- **A file from the device on the page in its remote state** is not prevented by anything: the switch is one page, so a dropped file can sit where the policy allows any `https` host. The lockdown still holds the engine to the files Tycho registers; what the remote state gives up is the browser's own guarantee. To be said by the section and `README.md`, and its cost put to the owner again at the forms.
- **Export asks nothing of the policy:** both exports were saved by a `blob:` download under it in three browsers. The save dialog and the storage's own file name no address, so no directive reads them; the dialog was hidden in these runs, since a headless browser can't press it.
- **Not run:** a real host that redirects each read to a CDN, under the remote state's policy (the bench's redirect was tried only under the `<meta>`); `https:` in `connect-src` allows it by reading. Of the switch: a script navigating while a press is still fresh, a `fetch` without credentials, and the cookie cleared by script weren't tried. Of the tour: no profile was opened, and the eight perf scripts that hand the page a string to evaluate (`export.ts`, `recovery.ts`, `peaks.ts`, `pivots.ts`, `selection.ts`, `sort-rows.ts`, `summary.ts`, `totals.ts`) weren't run under the policy.

## The headers beside the policy

- **`Referrer-Policy: same-origin`, never `no-referrer`.** Under `no-referrer` the switch's own form is refused, as the hardening audit read it: the page stayed strict in Firefox, and in Chromium and WebKit the visitor is left on the endpoint's refusal. Under `same-origin` the switch turned on and off in three browsers. What it withholds is small: a remote file's address rides after the `#`, which no `Referer` carries under any policy; the credit's link is `rel="noreferrer"` already; and a read of another host still sends `Origin`, so that host learns the page is Tycho's whatever this header says. Against it: `no-referrer` with the Worker taking `Origin: null` where `Sec-Fetch-Site` is `same-origin`, a looser test for no gain.
- **A `Permissions-Policy` that refuses what Tycho never asks for** ran the whole tour beside the policy and `Referrer-Policy: same-origin`, enforced, with no violation and no console error in three browsers: the sensors, camera, microphone, geolocation, payment, USB, serial, HID, Bluetooth, MIDI, screen capture, fullscreen, and `clipboard-read` refused, `clipboard-write` kept for the page itself. The clipboard's write is stubbed in the tour, so a real copy under it is a check by hand.
- **`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, and `frame-ancestors 'none'`** are sent on every answer already; the policy's header takes `frame-ancestors` into its own text.
- **`base-uri 'none'`, `form-action 'self'`, and `object-src`** (held by `default-src 'none'`): the page has no `<base>`, its only forms are the switch's, to its own origin, and a form to another host is refused (below).

## What the policy stops, and what it doesn't

Under the candidate, enforced, in three browsers, each way a page or a worker can ask another host for something, to a path of its own on the second origin. These runs used the candidate before the five style hashes joined it (ten directives); the hashes change no other directive.

**The other host heard nothing, from the page:** `fetch` (with `keepalive` too), `XMLHttpRequest`, a WebSocket, `sendBeacon`, an `EventSource`, an image and its `srcset`, a script and a dynamic `import()`, a stylesheet and a style's `@import`, a `style` attribute's background, a font, a frame, an `object`, an `embed`, video, audio, and a track, a prefetch, a preload, a modulepreload, a manifest, an icon, a worker, a shared worker, and a service worker from another origin, WebTransport, a link's `ping`, and a form posted or sent to a new window (`form-action`). **And from DuckDB's worker:** `fetch`, `XMLHttpRequest` (the synchronous one DuckDB-Wasm reads with, too), a WebSocket, an `EventSource`, `importScripts`, a worker of its own, and WebTransport.

Of the page's 30, a violation of the policy was reported for 23 in at least one browser. For the other seven (a frame, an `object`, an `embed`, a style's `@import`, a `style` attribute's background, a worker and a shared worker from another origin) the host heard nothing and no violation was matched to the try: a worker's script from another origin is refused by the browser's own same-origin rule before the policy, and the rest report an origin or `inline`, which the bench doesn't match to a path. "Heard nothing" is what is shown for those seven, not which rule stopped them.

**The control:** on the app's engine started without its lockdown, with no policy, a query naming a file on the second origin, an `ATTACH` of one, and a `COPY … TO` one each reached that host (3, 6, and 1 requests), so the control is live; under the policy the same three reached nothing; and with the lockdown on, each was refused by DuckDB before the policy was asked ("file system operations are disabled by configuration"). The same in three browsers. So the policy alone holds the engine, which is what makes it a layer of its own.

**Not stopped:**

| Way out | What happened | What in Tycho could cause it |
|---|---|---|
| A navigation of the page (`location.assign`, a `<meta>` refresh) | The page left for the other host, in three browsers | No directive stops a page navigating itself. Tycho's script never does but for the switch's form, to its own origin |
| A window opened, a link opened in a new tab | The other host heard it, in three browsers | The credit's link, which the visitor presses |
| **A WebRTC connection** | Six STUN datagrams reached the other host's port in Chromium and WebKit, with the policy as without it, and with `webrtc 'block'` added (not honored by either here); none from Firefox, policy or not, so its run shows nothing | Nothing in Tycho makes one, and a worker can't. But it is a way out no directive here closes: a script that ran on the page could carry data in it |
| A preconnect | WebKit opened one bare connection, policy or not; Chromium and Firefox none | A `<link>` only script or markup could add |
| A DNS hint | Added to the page and not hearable: the bench's hosts are addresses, which nothing resolves. Nothing is known of it | The same |

Each of these needs script on the page or markup written into it, which is what `script-src` and React's escaping hold; none can be caused by a command, an action, or an address. To propose at the forms: a lint line in `web/scripts/page-rules.ts` (no `RTCPeerConnection`, `window.open`, `location` assignment, or `href` built from the app's state in `web/src/`), and whether the page also takes `RTCPeerConnection` away at its start, since nothing of Tycho's uses it.

**What no policy of a page reaches:** an extension's requests, the visitor's own agent (and one that reads screenshots reads the table's cells), another tab, and the browser's own telemetry.

**What the section and `README.md` may say, proposed word for word.** The sentence can't be "nowhere else": the table above is what it would have to leave out. For the strict page: "Your browser refuses this page's requests to any site but tycho.seiza.io. That rule is the browser's, not Tycho's code, and you can read it in the page's response headers (Content-Security-Policy)." And beside it, never apart from it: "What the rule doesn't cover: a link you press; a browser extension or an AI agent you run here, which can read what the page shows and send it its own way; other tabs; the browser itself. And three ways out have no rule a browser enforces here (opening another page, a WebRTC connection, a connection opened ahead of a request): those are closed by Tycho's code never using them." For the page in its remote state the first sentence is not said: "While files from the web are on, this page may send requests to any https address, and to this computer's own."

## What a Cloudflare zone could add to the page

The page goes out `no-transform`, so the zone's Web Analytics injects nothing. Under the policy an injected script would be refused and reported, so a zone feature that rewrites HTML would break the page loudly. The zone's notes (the gitignored `docs/private/zone.md`) record its WAF rules, redirects, and rate limit, and none of the settings that rewrite a page, so the list to read in the dashboard was (read 2026-12-26, before the deploy; the notes hold each setting's state since): that nothing rewrites HTML on Tycho's hostname (Rocket Loader, email obfuscation, automatic rewrites, a bot product's injected script), and that a challenge is never served in the page's place to a browser.

## Offline

The bench's `offline` scenario: the release build served by the Worker under `wrangler dev`, whose `Cache-Control` is production's (`/assets/*` immutable, the page and `/duckdb-ext/*` `no-cache`), through a gate that can hold a request and refuse every connection; each browser in a profile on disk, so its HTTP cache is a visitor's. The network was cut two ways: Playwright's `setOffline`, and the gate refusing every connection, open ones included ("the server gone"). No policy of the bench's was sent.

**What "loaded" is.** A load asks the server for 13 files: the page, the app's wasm, the stylesheet, the UI face, and the entry script before the first frame; after it React's chunk, three faces, the engine's chunk, DuckDB's worker script and wasm, and the Parquet extension. The sample is a fourteenth, on its row's press. Nothing else is fetched lazily. So the page can know it: the engine locked (the extension is loaded before the lock), React in, the three faces settled.

**After the load, a file from the device asks nothing of the network.** With the network cut, a Parquet file dropped, filtered, sorted, a column profiled, a grouping made, and a CSV dropped over it and filtered: every step ran and the browser started no request during any of them, in Chromium and Firefox under both cuts and in WebKit with the server gone. Under Playwright's `setOffline` WebKit could not read a dropped file at all ("The I/O read operation failed"): its emulation fails the read of a local file, which a real loss of the network has no reason to. To confirm by hand in Safari with the network off.

**What still needs the network, once loaded:**

| What | With no network | In whose words |
|---|---|---|
| The sample's row | "Couldn't open the sample: Failed to fetch" (Chromium), "…NetworkError when attempting to fetch resource." (Firefox), "…Load failed" (WebKit, which with the server gone was still "Downloading the sample…" 30 s on) | The browser's, raw |
| **A restart of DuckDB** (its own stop, or "Restart DuckDB") | The new worker's script and wasm come from the browser's cache; **the Parquet extension is asked of the server** (`no-cache`), so the lock fails, the open file closes, and the first screen says "The engine didn't load: couldn't lock the engine down: the Parquet extension didn't load (…)" with Retry. Chromium under both cuts, Firefox with the server gone | Tycho's, around the browser's |
| The page opened again | The navigation fails: the page is `no-cache`, and nothing registers a service worker | The browser's own error page |

With the network back, Retry loaded the engine (one request, the extension revalidated); the file that closed is not opened again by anything.

**What the two cuts show of the bench itself.** Firefox's `setOffline` is its "work offline" mode, which answers from the cache without asking the server: under it the restart worked and the page even opened again. That is not a lost network, and the server-gone cut is the one read here. And `setOffline` ends no request already under way, in any of the three.

**The network cut while the engine loads** (DuckDB's wasm held at the gate, then the cut):

- **The connection refused:** in three browsers the first screen says "The engine didn't load: DuckDB worker: …" in the browser's words ("Uncaught TypeError: Failed to fetch", "TypeError: NetworkError when attempting to fetch resource.", "TypeError: Load failed") with Retry. Nothing tries again by itself once the network is back; Retry does, and the engine loads.
- **The connection stalled** (`setOffline`, which leaves the held request open): the status bar says "Loading DuckDB" for as long as the request hangs, 45 s here, with nothing else said. The load has no deadline of Tycho's.

**The network cut right after the first frame** (everything after it held, then refused), in three browsers: the engine's chunk fails and the app knows it (`engine failed`), **but the page goes on saying "Loading DuckDB", with no Retry**, because React's chunk failed too and the prerendered page has no words for a failed engine. React's chunk is imported once and never again, and the three faces stay the browser's synthesized ones: the network back changes nothing until the page is loaded again. Nothing says so.

**`navigator.onLine` decides nothing:** it read `true` the whole time the server was gone, and `false` only under the emulation.

**What a second visit asks for.** Chromium and Firefox: two requests, the page and the extension, each a revalidation; everything under `/assets/` from the cache, DuckDB's 34 MiB wasm included (sent uncompressed here: `wrangler dev` has no brotli copies). WebKit asked for both wasm files again in full on every load, and for the app's wasm twice: over plain `http` it asks for no brotli, so it was sent 12 and 34 MiB, and kept neither. So with the server gone a restart in WebKit failed one step earlier, at DuckDB's wasm. Production sends WebKit about 3 and 5 MiB of brotli over `https`; whether it keeps those is not known from here.

Proposed, each for the owner's forms:

1. **The page says when files from this device no longer need the network,** from the moment it is true: the engine locked, React in, the faces settled, a face that failed counting as settled (the page works in the synthesized weights). In the section, and on the first screen's foot if the forms take it. The line speaks of files from the device alone: a file from the web needs the network for every read, and says so in the ledger's own words.
2. **A restart is said to need the network, and the extension stays `no-cache`.** Making its answer immutable would let a restart run from the cache, but the path can't carry what pins it: the engine pins the extension by DuckDB's version and a SHA-256, the path holds the version alone (`/duckdb-ext/v1.4.3/…`), and DuckDB fixes the path's form, so no hash can join it. The bytes at one path can change (a DuckDB-Wasm bump that stays on the same DuckDB, a hash pinned again), and a browser holding the old ones for a year would fail every lock. That is why the Worker revalidates it. Against it, to read in the engine before it is offered: the page keeps the extension's bytes from the first load and hands them to a new worker, if DuckDB-Wasm can load an extension it is given.
3. **Whichever, the offline line is withdrawn while DuckDB is down,** and "Restart DuckDB" says before it is pressed that the open file is read again only if DuckDB loads: a browser may have dropped its copy, and WebKit's is not known to keep one.
4. **The sample's row says what it needs:** "Couldn't download the sample. It needs the network; a file from your device doesn't." in place of the browser's words.
5. **The page before React says when it didn't finish loading.** Two gaps found, neither the policy's: a failed engine is drawn only by React, and React's chunk is never asked for twice. Proposed: the prerendered status bar holds the failed state's words and Retry, shown by an attribute as the remote state's are, and Retry asks for React's chunk again too, under a new query as the engine's chunk is (`engines/duckdb/web/src/bridge.ts`: Chromium remembers a failed import). Against it: named in `README.md` and left.
6. **A stalled load:** left to the browser's own timeout, and said ("Loading DuckDB" gains its size, so a long wait reads as a download). Against it: a line and Retry after a silence, as the Engine tab has for a task long unanswered.
7. **Opening the page with no network: out of the first release,** the page saying it needs the network to open, a service worker in the roadmap. What one would hold: the 13 files, 9.3 MiB as brotli (DuckDB's wasm 4.9, the app's 3.3) and 49 MiB decoded, a cache's size on disk being the browser's to choose between the two; the sample another 1.7. What it costs: every answer it serves must carry the isolation headers and the policy, so the policy has a second place to be right; a fix to the policy reaches a returning visitor a visit late unless the update is forced; it registers after the first frame, scoped to Tycho's origin; and it is storage on the device the section must then list.
8. **`navigator.onLine` is read by nothing.** The page reports what it has loaded.

**Not run:** the machine's own network turned off by hand (the bench's servers are this machine's, so that cut needs a host that isn't: production's, by hand in three browsers); WebKit's cache of DuckDB's wasm over `https` with brotli; how a stalled load ends when the browser's own timeout comes; Safari reading a dropped file with the network off.

**Answered by hand against production, 2026-12-26** (Chrome 159, Firefox 162, Safari 26.6): with the machine's network off, a dropped CSV opens, sorts, and filters in all three; and Safari takes DuckDB's wasm from its disk cache on a second visit (0 B received). How a stalled load ends is still not run.

## What a page can count

The bench's `timing`, `refused`, and `stored` scenarios, on the release build through the bench's proxy with the candidate policy enforced, in three browsers.

### What came in

**The page's own Resource Timing lists the page's own requests and no worker's.** After a visit that opened the sample: 10 entries in Chromium and Firefox, and 12 in WebKit for the same ten addresses, each with its address and sizes. The document itself is the navigation's entry, not a resource's. **DuckDB's three (its script, its wasm, the Parquet extension) are in no page's timeline, and are in the worker's own,** in all three browsers, with their sizes: the script as `other` (it comes by `importScripts`), the wasm as `fetch`, the extension as `xmlhttprequest`, a synchronous one.

**An observer registered late loses nothing.** A `PerformanceObserver` for `resource` with `buffered` returned every entry the timeline held (10 of 10, 7 of 7, 12 of 12), so it can be registered after the first frame.

**The sizes are the browser's account, and the three disagree:**

| | Chromium | Firefox | WebKit |
|---|---|---|---|
| A file sent as brotli (`transferSize`, the app's wasm) | 3,413,580 | 3,413,580 | 11,911,409: it asks for no brotli over `http` |
| The same file's `decodedBodySize` | 11,911,109 | 11,911,109 | 11,911,109 |
| A revalidated file on a second load | 300 for one, the first load's figure again for the rest | the first load's figure again; a face kept in memory has no entry | 300 / 0 / 0 |
| Another host's file, `Timing-Allow-Origin` sent | 10,300 / 10,000 / 10,000 | the same | 0 / 0 / 0 |
| …none sent | 0 / 0 / 0 | 0 / 10,000 / 10,000 | 0 / 0 / 0 |

Only the decoded size reads the same in all three, and only for Tycho's own files. Whether a file crossed the network or came from the browser's cache cannot be read consistently.

**A remote file's reads are the worker's.** A file opened from the second origin and sorted: 9 to 11 requests heard there; 3 in the page's timeline (the engine's probe, the page's own `fetch`es) and 6 in the worker's (its ranged reads, 1.4 MB of body in Chromium and Firefox, 0 in WebKit). The workbench's ledger already counts these by its own counter in the worker.

### What went out

**No browser gives a page the bytes it sent.** An entry's fields, in all three: times, the protocol, and three sizes of the *answer*. No request size, no method. A `POST` of 100,000 bytes to Tycho's own endpoint left an entry of `transferSize` 353, body 53: the refusal's, nothing of what was sent. So "0 bytes sent" is not a reading and can't become one.

### What was refused

- **A listener added after a violation hears nothing** (0 of 1, three browsers), so one refused before the listener exists is lost. A `ReportingObserver` asked for what it buffered returned the early one in Chromium alone (Firefox and WebKit: none).
- **Nothing is merged by the browser:** 500 refusals of one address made 500 events, and 500 distinct ones 500, in each. The tries took 34 to 72 ms.
- **The blocked address comes whole:** 7,038 characters of a 7,000-character address, its query kept, its fragment cut; a WebSocket's with its own scheme. It is text from outside.
- **From DuckDB's worker:** Chromium and Firefox fire each event inside the worker (200 of 200), where only a listener in the worker's own source hears it. **WebKit, the policy enforced, fires none for a connection refused in the worker,** at the worker or the document, and sends no report of its own (`fetch`, both kinds of `XMLHttpRequest`, a WebSocket; the host heard nothing, so the refusal held). Report-only, WebKit does fire them, at the document. So in Safari a refused connection of the engine's cannot be shown from the browser's events.

### The policy itself

A page can't read the headers it was served with. Two ways around were tried, both working in three browsers: a `HEAD` of the page (the header read back, 587 characters), which is a request, fails offline, and reads a new answer's header, not the page's own; and a `Server-Timing` header, whose text the page read from its navigation's entry, which is the page's own answer but a second header to keep in step. Either is still the page describing itself.

### Stored on this device

Read from the page and from the browser, in a profile on disk:

| What | When | How long | The page can read it |
|---|---|---|---|
| The switch's cookie (`on`, `HttpOnly`, `SameSite=Strict`) | While files from the web are on | 400 days, or until the switch is turned off | No: `document.cookie` is empty either way |
| The tab's note (`sessionStorage`, two keys: the address this tab opened, about 55 characters, and the bytes allowed for its footer) | Once an address is opened | Until the file closes, the switch is turned off by the page's own control, or the tab closes. The bench turned the switch off by posting the form itself, past that control, and the note was still there | Yes |
| A directory in the origin's private files (`tycho-export/`) | **From the first load,** exports or not: the start's sweep makes it | Until the site's data is cleared | Yes |
| **An export's file, whole** (the sample as CSV: 20,606,493 bytes) | After the file is saved as a download, which is every browser without a save dialog and the bench's runs, where the dialog was hidden; saved through Chrome's dialog, the copy is removed at the save (read in `export.ts`, not run) | Until the tab's next export, the file's close, or the page's next open, which sweeps it: closing the tab leaves it on the disk | This tab's, with its size; another tab's by listing the directory |

Nothing in `localStorage`, IndexedDB, or the Cache API; no service worker; the origin never asks for persistent storage. The browser's own HTTP cache holds Tycho's code and DuckDB as it does any site's.

**The storage's size is not a reading in two browsers.** `navigator.storage.estimate` followed an 8 MiB file written and removed exactly in Chromium (170 bytes with the empty directory); in Firefox it moved but rests at 573,440 with nothing held; in WebKit it went up with a file and never came down (33,554,492 after the export's file was swept). A kept file's own size, read from its handle, is exact in all three.

So the section can't say "nothing", and it can't say a file's rows are never kept: an export's copy is the rows.

### Proposed, each for the owner's forms

1. **The status bar's line stays "Local only",** a button that opens the section; "0 bytes sent" is drawn nowhere, since nothing reads it. Against it: the board's line kept as a claim.
2. **The section says what is enforced, then what was counted:** that the browser allows this page connections to this site alone; the files fetched from it, by kind with each kind's size as the files' own (the decoded size, the one figure the three browsers agree on), never called bytes received; what was read from the device, said apart, from the counter the engine already keeps; what was refused; what is kept on the device; and that nothing is sent but those requests, by Tycho's code and not by a measurement.
3. **The worker's requests come from the worker's own timeline,** read by the engine's wrapper and reported as an event that knows no app: no wrapping of `XMLHttpRequest`, and the sizes come with it. An option of the engine's, off unless a host asks.
4. **A refused connection is a row,** merged by host and directive with a count, the list capped with "and N more" (the cap's number is the forms'), the address cut to its host and drawn as text, never a link; the page's listener added as the entry module starts, and Chromium's buffered reports read once for anything earlier. The engine's wrapper carries the worker's listener, so a new worker after a restart has it and the counts carry on (against it: starting over, said). Against the early listener: one line in the head's inline script, which hears from the first byte in every browser and changes that script's hash.
5. **Safari's gap is said, not built around:** the section and `README.md` say that Safari reports no refused connection from DuckDB's worker. Against it: the engine's wrapper reporting each request it is asked to make to another origin, which sees only the calls it wraps.
6. **The policy's text is quoted from the build's module,** with where the browser shows the one it enforces. Against it: the `Server-Timing` header, or a `HEAD`.
7. **Kept on this device, each with a way to remove it:** the switch (turned off from the globe's menu), the tab's note (gone with the file, the switch, or the tab), and each export's copy in the directory, another tab's among them, with its size and a Remove. And whether that copy is kept at all once saved: it is what "Save again" reads; removing it at the save trades that button for nothing of the file left behind. Sizes from each file's handle, never the estimate.
8. **Where:** a section of the Engine tab, as the roadmap has it, opened by the status bar's line and the phone's file head; a panel of its own, as the research decided, drawn beside it as the other option.
9. **Who writes it:** the page collects (the timeline, the events, the storage are the browser's), hands the counts to the app in one call at most once a frame, and the app writes every word and publishes them with the frame.

**The words, proposed:**

- Status bar, strict: "Local only". Remote: the state's own words, as built.
- The section's rows: "Connections: this site only. Your browser enforces it." · "Fetched from tycho.seiza.io: 13 files, 51 MB" (opening to the list by kind; counted by address, since WebKit gave two entries for one address and Firefox none for a face it had in memory, so the count is of what this visit's browser reported) · "Read from your device: 1.2 MB of orders.csv" · "Blocked: none" or "Blocked: 3 connections to example.com" · "Sent: only the requests above, and the switch's own form when you turn it. A page can't measure what it sends, so Tycho draws no figure." · "Kept on this device: your last export, 20.6 MB" with Remove, or "Kept on this device: no copy of a file", true only when the directory is empty, whichever tab is asked.
- Offline: "Files from your device no longer need the network."
- Said to a screen reader, once each and politely: "Blocked a connection to example.com." for a host's first refusal, and the offline line when it becomes true.

**For what is stored later** (a kept view): the origin's storage is the place, the section lists it with its size from its own handle and a way to remove it, and a connection policy says nothing about any of it.

## For the part that builds it

- The policy's text and its hashes as above; the two sinks if Trusted Types is taken.
- The six scripts' predicates, and the three scripts that read another host from the strict page.
- A console error WebKit already prints with no policy, during the tour's restart of DuckDB or its fresh pages ("Cannot load blob:… due to access control checks", then "NotReadableError"): not the policy's, and to be traced before a check that fails on console errors runs the same steps.
