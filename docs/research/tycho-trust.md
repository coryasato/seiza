# Tycho: the connection policy, tried

Research for Tycho's "Trust" (`apps/tycho/PLAN.md`): the third layer between a visitor's file and anywhere else, a Content-Security-Policy the browser enforces whatever Tycho's code does. The security model it sits in is in [`tycho-workbench.md`](tycho-workbench.md), "Security" and "Trust". **Everything here is a proposal with its evidence;** the owner's forms decide each, and the decisions go to `apps/tycho/docs/DECISIONS.md`.

The bench is `apps/tycho/perf/policy.ts` (`just tycho policy`): a proxy of its own puts a candidate policy on the release build, a second origin (cross-site) and a third (same-site) record every request that reaches them, and every violation is heard three ways (the document's `securitypolicyviolation` event, the same event inside each worker made from a `blob:`, and the browser's own report). No context sets `bypassCSP`. Run 2026-12-16 on the build at `0416198`, in Playwright's Chromium, Firefox, and WebKit, headless, on macOS.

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
- **The worker takes its maker's policy in all three browsers.** Chromium and Firefox fire the worker's violations inside the worker; WebKit fires them at the document. Either way the engine has no policy of its own to lose: the page's is the whole of layer 3 for it.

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

The page goes out `no-transform`, so the zone's Web Analytics injects nothing. Under the policy an injected script would be refused and reported, so a zone feature that rewrites HTML would break the page loudly. The zone's notes (the gitignored `docs/private/zone.md`) record its WAF rules, redirects, and rate limit, and none of the settings that rewrite a page, so the list for "Ship the rebuild" is to read in the dashboard: that nothing rewrites HTML on Tycho's hostname (Rocket Loader, email obfuscation, automatic rewrites, a bot product's injected script), and that a challenge is never served in the page's place to a browser.

## For the part that builds it

- The policy's text and its hashes as above; the two sinks if Trusted Types is taken.
- The six scripts' predicates, and the three scripts that read another host from the strict page.
- A console error WebKit already prints with no policy, during the tour's restart of DuckDB or its fresh pages ("Cannot load blob:… due to access control checks", then "NotReadableError"): not the policy's, and to be traced before a check that fails on console errors runs the same steps.
