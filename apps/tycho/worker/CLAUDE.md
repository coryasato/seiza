# Tycho's Worker (`worker/`)

Hosting: the Cloudflare Worker at tycho.seiza.io, R2, the deploy. Claude Code loads this file when a file under `worker/` is read. Tycho's rules and the map of its folders are in `apps/tycho/CLAUDE.md`, the repo's in the root `CLAUDE.md`; both apply here. Paths are relative to `apps/tycho/`.

## Hosting

How it works, with its numbers, is in `docs/hosting.md`.

- **Hosting:** Cloudflare, one Worker (`worker/`) + R2, at **https://tycho.seiza.io**. The Worker runs first for the page, `/assets/*`, and `/duckdb-ext/*`, and serves the quality-11 `<file>.br` that `just tycho deploy` writes beside each one, with the page `no-transform`; DuckDB's two wasm bundles are in R2 under `assets/`, served whole (their `.br` fit in static assets). The sample is a static asset like any other (`/assets/gcat-<hash>.parquet`, no `.br`). The bucket holds nothing else: no dataset goes in R2 (`docs/DECISIONS.md`, "Hosting", 2026-11-21), and `/data/*` is a 404. Why each: `.claude/rules/cloudflare.md`. The WAF guards the hostname before the Worker runs (a path allowlist and a per-IP rate limit, set in the dashboard).
- **Production is the old app until the rebuild ships** (`docs/DECISIONS.md`, "Hosting", 2026-11-23): its Worker still serves the samples from R2 by range, and `just tycho pause` sets that Worker's `DATA_PAUSED`, which this tree's Worker doesn't read. Don't deploy from this tree before then: it would take the samples away.
- **The switch between the page's two states** is the Worker's alone to read: `POST /remote/on` and `/remote/off` set and clear its cookie, refused unless a form on Tycho's own page sent them, and while it's on the Worker serves the page's marked copy in the page's place, never at its own path (`src/switch.ts`, shared with the dev and preview servers; how it answers, `docs/hosting.md`, "The page's two states"; the page's side, `.claude/rules/tycho/remote.md`). The file's address rides after the `#` and never reaches the Worker: nothing here fetches for a visitor.
- **The connection policy and the headers beside it** are `src/policy.ts`'s, sent on every answer the Worker writes (`src/index.ts`): the page's text by its state, `REST_POLICY` on everything else, never a `<meta>` and never a header of their own beside `frame-ancestors`. A source added, a hash changed, or a header beside it is a decision (`docs/DECISIONS.md`, "Scope"), held by `test/policy.test.ts`; what each is for and the checks: `.claude/rules/tycho/trust.md`. How it's sent, and what a zone setting must not do to the page: `docs/hosting.md`.
- **The instructions' two files,** `/llms.txt` and `/llms-actions.json`, are static assets of the build (`web/public/`, the crate's text: `.claude/rules/tycho/instructions.md`), served with `_headers`' headers and no Worker code, not precompressed; a path no file matches stays the Worker's 404. Both join the zone's path allowlist at "Ship the rebuild" (`docs/hosting.md`, "Abuse guards").
- **Locally,** `worker/scripts/dev.ts` puts the release build's two bundles into the local R2 (Miniflare's, under `worker/.wrangler/state/`) before it starts `wrangler dev`; nothing else goes there.
- **Neither the R2 profile's keys nor the account ID go in the repo** (`worker/scripts/deploy.ts`'s header says where each comes from).

## Files

```
worker/           # Cloudflare Worker (src/index.ts: the page in its state, assets/, duckdb-ext/ as their .br; the two oversize bundles from R2; src/switch.ts: the switch's endpoints, cookie, and the page's mark, and src/policy.ts: the connection policy, the page's in its state and the rest's, and the headers beside it, on every answer, each shared with web/vite.config.ts's dev and preview servers) + wrangler.toml; scripts/ (wrangler dev launcher that fills the local bucket, the bundle and deployed-asset checks, deploy)
```

## Commands

What each covers and its flags are in its script's header (`worker/scripts/`) and the justfile's comment above its recipe.

```
just tycho worker-check   # the Worker's unit tests, then the bundles from the local bucket, the switch (the page in each state, the endpoints), and the instructions' two files (`/llms.txt`, `/llms-actions.json`: static assets, no Worker code) under `wrangler dev` (`just tycho build` first); `node worker/scripts/check.ts --url <origin>` checks a deployed build of this tree against its web/dist, so it fails on production until the rebuild ships (production's app is checked from the `tycho-v1` tag's script)
just tycho deploy [flags] # release build, the bundles to R2, the .br copies, `wrangler deploy`, then checks production; needs `wrangler login` and TYCHO_R2_PROFILE (in the gitignored worker/.env.deploy). Refuses without `--rebuild-ships` (`--dry-run` aside): not before the rebuild ships
just tycho pause / resume # production's samples off (every /data/* a 503, the app says to drop a file) / back on, on the Worker as deployed; needs `wrangler login`
```
