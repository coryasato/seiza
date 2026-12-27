---
paths:
  - "engines/duckdb/host/**"
  - "engines/duckdb/checks/**"
---

# The DuckDB engine's bare host (`host/`) and its checks (`checks/`)

Where the engine is checked by itself, in a browser. This rule loads when a file under either folder is read: the two are one gate, and a change to one is read against the other. The engine's rules are in `engines/duckdb/CLAUDE.md`, the repo's in the root `CLAUDE.md`; both apply here. Paths are relative to `engines/duckdb/`.

## Architecture

`host/crate/` (package `duckdb-host`) and `host/web/` (`@seiza/duckdb-host`): `seiza-duckdb` alone, with no feature and no component, on `seiza` without the panel, in a window that draws one line of status. Never deployed. It starts the engine after the first frame (`start`, or `start_locked` over its own directory under `?lock`), publishes each `EngineEvent` and each `EngineStatus` set (`__duckdbHostLog`, `__duckdbHostStatus`), and exports each call into `Engine` by name (`__duckdbHost`: `host/crate/src/host.rs`'s doc comment lists both). The page (`host/web/src/main.ts`) makes the bridge from the URL (`?trusted`: `trustedTypes`; `?heard`: `stopped` passed to `Engine::stop_heard`; `?plugins=<mode>[,<mode>]`: the host's test plugins, one mode a load and `order` after, `host/web/src/plugins.ts`, whose header lists the modes; each fragment logs what it saw to the worker's `__hostPluginLog`, the page's side to `__duckdbHostPlugins`) and logs every call Rust makes across it (`__duckdbHostCalls`: its SQL or name, its request id, how it answered).

`checks/engine.ts` (`just duckdb browsers`) runs its cases on the release build in three browsers, each on a fresh page; its header lists them. It serves `host/web/dist` itself: it counts a URL's requests at the server (Playwright doesn't see DuckDB's), and puts the Trusted Types policy on the page for the cases that ask.

## Rules

- **The host knows no app and reads no app's file.** A case's data is written by SQL (a `COPY` read out through `readFile`, whose bytes are then the dropped `File` and the served URL). A check of something an app built over the engine stays in that app.
- **A case goes through the Rust client,** never the bridge from the page: what the page's log of bridge calls is for is telling what Rust sent. A stop asked from the page through the bridge is one Rust never hears (the gotchas, "A stopped worker rejects only the calls in flight").
- **A new call or option of the core's gets its export or URL switch here and a case in `checks/engine.ts`,** in the change that adds it.
- **An expected text is what the engine does today, read before it's pinned.** The log's order is the order the host heard: a status set in the same update as an event is logged after it (its observer runs as the update ends), so `Locked` comes before `status:ready`.

## Gotchas

- **A worker script that doesn't parse fails with a message in Chromium alone** ("Uncaught SyntaxError: …"); Firefox and WebKit fire `error` with none, so the load fails as "DuckDB's worker failed to load". And DuckDB-Wasm logs a failed worker itself ("error in duckdb worker"), which the `broken` case expects.
- **A test of a memory limit is a query the spill would save.** A sorted copy of 3 million rows is refused at 128 MB with the spill off and finishes with it on; a `GROUP BY` of 3 million is refused either way, and proves nothing.
- **What a failed read answers next is chance** (three wordings of Thrift's, by what lay in the heap): the `unread` case takes any, and holds that the client calls it a read failure (`readFailure` on the host's rejections).
- **Firefox logs a worker's uncaught error as an object,** which Playwright prints as `JSHandle@object`: expected in the cases that throw in the worker, and only before their retry.
- **The Trusted Types control fails in all three browsers** (Chromium, Firefox, and WebKit each refuse the worker's address under the policy without `?trusted`); a browser without Trusted Types would pass it saying so.
