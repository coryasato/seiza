---
paths:
  - "apps/tycho/crate/src/written.rs"
  - "apps/tycho/crate/src/written/**"
  - "apps/tycho/crate/src/workbench/keeping.rs"
  - "apps/tycho/crate/src/workbench/linking.rs"
  - "apps/tycho/web/src/frame/kept.ts"
  - "apps/tycho/web/src/frame/keptfiles.tsx"
  - "apps/tycho/web/src/frame/link.tsx"
  - "apps/tycho/perf/kept.ts"
---

# Kept views and the link (Tycho)

A view written down, kept on the device, and carried by a link; the page's settings; their check. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`. Why each choice: `docs/DECISIONS.md`, "Scope", the entries of 2026-12-19 from "A view is written in a short form of its own…" on; how each module does it, its header.

## In the crate

- **One written form, `crate/src/written.rs`'s `Written`,** for a link and a kept view alike: what the visitor did, never the file, with what Tycho set by itself left out (`Controller::as_opened`). `ViewState` stays the probe's and the log's form. **A field added to a view's state is added here too, with the version's rule** (`VERSION`): a test of `written/tests.rs` that fails without it, and an older build's text still read.
- **Everything from outside goes through one reader** (`written::read`, then `Written::over` against the file): one cap (`VIEW_MOST`, also on what a link inflates to), every type refusing a field it doesn't know, each refusal whole before anything is built. Never read a state from a link, a kept entry, or another tab any other way. A change to the reader or the check runs the model test (`written/model.rs`: no state that opens yields SQL naming anything but the file's columns and literals).
- **The address** (`written/address.rs`): `#view=<view>`, or after a remote file's address and a second `#`; zlib (its checksum), base64url, `LINK_MOST` characters for the whole link, one constant. **The store** (`written/entry.rs`): one `localStorage` entry a file under `key` (where it came from and its name; a CSV and a JSON Lines file are the device's, as a Parquet file is, told apart by their names and the source's kind), the settings' entry, the caps (`ENTRY_MOST`, `FILES_MOST`), tombstones bounded, a later version's entry left alone. Whether a file is kept is asked of `keeps` alone, so a device's setting can answer it later.
- **Two tabs are one merge** (`written/merge.rs`, pure): every write is the stored entry read, this tab's own changes merged, the whole written back; views matched by kept id, the later change kept, order and the view in front the tab's own. A change to it runs its model test long (`just tycho models`, `perf/CLAUDE.md`).
- **Every word is the crate's** (`written/keep.rs`, `written/link.rs`; the section's in `trust.rs`). A name from a link or a file is text from outside: said through `command::said`, or drawn by the page as data.
- **The workbench's side** (`workbench/keeping.rs`, `workbench/linking.rs`): writes coalesced after the frame shows a change, never in a frame, flushed as the tab is hidden; kept views and a link's view made once the file's columns are known, the kept ones first; another tab's write heard through the `storage` event and carried out on GPUI's next turn. **A view the rows' machine closes** (`Effect::ViewClosed`: its first rows failed or were stopped) goes through `close_unopened`, never `close_view` alone: one brought back stays kept (`docs/DECISIONS.md`, "Scope", 2026-12-26). **Rows a view loses to a failure** (`rows::lost`: a sort that couldn't be kept, a kept version's rows refused or stopped) stay kept until the visitor changes the view: `written/lost.rs` remembers them, and **every state given to the tab goes through its `LostRows::given`** (`feed_tab`, `kept_fed`), or a retry that fails too takes them out. A link's view over an open file is offered, never applied by itself.

## On the page (`web/src/frame/`)

- **`kept.ts` is the one module that touches `localStorage`** (`web/scripts/page-rules.ts` holds it there): it stores what the app hands it, every key and text the crate's, read inside a `try` (a browser may give `null` or throw). **`navigator.storage.persist` is never called** (Firefox prompts). The settings are applied once, after the first frame (`core.ts`' `applySettings`).
- **The first screen** draws the kept files under its group (`keptfiles.tsx`, one piece the page can move) and a link's block over the box's rows, which stay unseen and `inert` under it (`link.tsx`), so the heading never moves as either arrives; their presses are `data-action`s that work before React. A remote file's view is named in its ask (`ask.tsx`).
- **The view's link in the address is `address.ts`'s** (`.claude/rules/tycho/remote.md`): taken out once the app applied or let it go, so a reload never applies a link twice.
- The keep row, the drag, and `KeptNews`: `.claude/rules/tycho/views.md`. The Connections section's kept rows: `.claude/rules/tycho/trust.md`. Copy link in Share: `.claude/rules/tycho/export.md`.

## Its check

- **Kept views and the link through the page** (`just tycho kept [url] [--only kept,unbuilt,lost,retried,caps,tabs,other,link,outside,cases,remote,rest,phone] [--browsers …]`, `perf/kept.ts`; scenarios in its header): in three browsers, wide and at a phone, every request heard, and on the release build in Chromium none before the first frame but the page's own (`perf/first-paint.ts`). About 25 minutes for the three on the release build, 10 with a process a browser. Run it on the release build after a change to the kept views, the written form, the link, the keep row, the first screen's kept list or link block, or the page's settings.
- **By hand, before the deploy:** a private window in Chrome and in Safari, each one's setting that blocks a site's data, Safari's forgetting read against the note's sentence, and links pasted through mail and chat (`PLAN.md`).
