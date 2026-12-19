# Tycho: a view written down, kept, and linked, tried

Research for Tycho's "Views kept on the device, and the link to a view" (`apps/tycho/PLAN.md`): what a view's state weighs as it is written, where a browser can keep it, and how it rides an address. **Everything here is a proposal with its evidence;** the owner decides each at the milestone's boards and forms, and the decisions go to `apps/tycho/docs/DECISIONS.md`, "Scope". Where one differs from what this file proposes, the decision holds.

The benches are `apps/tycho/perf/view-sizes.ts` (`just tycho view-sizes`) and `apps/tycho/perf/storage.ts` (`just tycho storage`). Run 2026-12-18 on the release build at `faf1970e`, served by the preview (cross-origin isolated, the strict page's connection policy sent), in Playwright's Chromium, Firefox, and WebKit, headless, on macOS. Nothing in the app was changed: the short form below is written by the script, before the crate has one.

## A view as it is written

### Today's form, and a shorter one

The view state the probe publishes (`__tychoView`, `Controller::view`) names every column of the file with its type. The short form is the script's: a version, the view's name, the source's kind and name (and a CSV's corrections), only the columns with a width, a format, or hidden, an `order` only where a column moved or is pinned, and the filters, sort, grouping, and shade as today. Bytes of JSON:

| File | View | Columns | Today | Short | Names written (settings, and order) |
|---|---|---|---|---|---|
| GCAT | All rows | 36 | 1,459 | 75 | 0 |
| GCAT | three filters and a sort | 36 | 1,667 | 283 | 0 |
| GCAT | a group's rows (two filters) | 36 | 1,557 | 173 | 0 |
| GCAT | the same, one pinned, two hidden | 36 | 1,706 | 385 | 3 |
| GCAT | a grouping | 4 | 439 | 348 | 2 |
| GCAT | a pivot (10 spread columns) | 12 | 1,297 | 1,186 | 14 |
| GCAT | `duplicates` | 2 | 326 | 299 | 1 |
| GCAT | a width on every column | 36 | 2,167 | 1,575 | 36 |
| 1,000-column CSV | All rows | 1,000 | 46,070 | 72 | 0 |
| 1,000-column CSV | three filters and a sort | 1,000 | 46,296 | 298 | 0 |
| 1,000-column CSV | a pivot (24 spread columns, and "Other") | 27 | 2,192 | 1,847 | 29 |
| 1,000-column CSV | a width on every column | 1,000 | 60,196 | 44,210 | 1,000 |
| A CSV with corrections | All rows | 10 | 464 | 126 | 0 |
| A CSV with corrections | three filters and a sort | 10 | 645 | 307 | 0 |
| GCAT from a URL | All rows | 36 | 1,464 | 80 | 0 |
| GCAT from a URL | a pivot | 12 | 1,302 | 1,191 | 14 |

What the numbers say:

- **Today's form grows with the file, about 40 to 46 bytes a column,** whatever the visitor did: "1 to 2 KB a view" (the decision of 2026-11-20) holds for a file of up to about 40 columns and is 46 KB at 1,000. The short form grows with what the visitor did: 72 to 400 bytes for a view of the file's rows, the same on 36 columns and on 1,000.
- **A pivot is the large ordinary view, 1.2 to 1.8 KB,** and nearly all of it is Tycho's own doing: each spread column's width (`fit_pivot`, `fit_labels`) and its `"grouping": true` format (`Look::of`, applied by `Controller::spread`), set as the view opens, and the carried values. A grouping's `count` and `share` carry formats Tycho set too. None of it is "where they differ from the default".
- **The form's worst case is a width on every column: 44 bytes a column,** 1.6 KB on GCAT and 44 KB on 1,000 columns. A cap on views by count can't bound it; a cap in bytes can.
- **A CSV's corrections are about 50 bytes,** once for the source (`"read":{"numbers":"decimal point","as_text":["order_id"]}`). A remote file's source is its kind and the address's last segment (`"kind":"url","name":"gcat-D3OkhzRb.parquet"`), 5 bytes more than a dropped file's; no address is in it.

### What the code says of the short form

- **`Controller::new` can't read it as it stands.** It places every column a state names first, in the state's order, and the rest after in the file's order. So naming a column to give it a width moves it to the front: a state that names only the widened column `c` of `a, b, c, d` draws `c, a, b, d`. The written form has to say a column's settings apart from the order: `columns` in no order, by name, and `order` only for a move. Its reader is new code: it gives `Controller::new` the `order` run as the state's columns and applies `columns` by name after.
- **What "moved" means when few columns are named:** `order` is the shortest run of the drawn order's first names after which the rest are as the file has them. The run is placed by `Controller::new`'s own ordering (named first, the rest as the file has them), so that part of the reader is unchanged. Its cases, argued from the code and not run (no case the script measured moves a column: the plan's check keeps that open): nothing moved, no `order`; a column dragged to the front, one name; a column dragged from the front to the end of `n`, `n - 1` names (the worst case, about 22 bytes a name); over another file with a column more, the new column lands after the named run, so a column dragged to the end is no longer last. That last case is the rule's cost, and the alternative (an explicit "last") is a second rule for one gesture.
- **A pin names the columns it pins.** `pinned` is a count of the first columns drawn. Written alone, a view that pinned the file's first column would pin whatever column is first in another file. The run in `order` is never shorter than `pinned`.
- **A column's type decides nothing** (the file's is taken over it) and is 14 to 20 of each column's bytes today. Left out, as proposed.
- **More of the file's text is in a state than column names and filter values:** a pivot's carried values (`of.grouping.across`), which are also its spread columns' names (`"Low Earth"`, `"Geosynchronous"`); and a group's rows' view's name, made of the group's values (`views::Name`'s `of_values`, which the plain context leaves out for that reason). What the README says a link holds names these too.

### Proposed, each for the owner's forms

1. **The written form** as the script writes it: `v`, `name`, `source` (kind, name, `read`; no `rows`), `columns` (only those with a width, a format, or hidden; no type), `order` (the run above), `pinned`, `filters`, `sort`, `of`, `shade`. `__tychoView` and the log's entries keep today's form.
2. **What Tycho set by itself is not written:** a pivot's fitted widths and its counts' formats, a grouping's `count` and `share` formats. They are set again as the view opens; only a width or format the visitor changed since is written. It takes the pivot from 1.2 KB to about what its grouping weighs. Against it: written as today (simpler; a pivot's link is 1.6 KB of address before compression, 500 after).
3. **A kept view's size, for the open question:** 0.1 to 0.4 KB for a view of the file's rows, 0.3 KB for a grouping, and for a pivot 1.2 to 1.8 KB as written today, about a grouping's by (2). Five views are about 2 KB. The switch's estimate is the sum of the open views' short forms, which the crate can write before anything is stored.
4. **Caps follow from the worst case, in bytes:** a hundred ordinary views of a file are about 40 KB, of pivots as written today 180 KB, of a width on each of 1,000 columns 4.4 MB. Proposed: every open view kept, up to a size a file (256 KB covers the first two with room), said on the switch when passed.

## Where it is stored

Each trial ran in a context of Playwright's own (kept in memory, gone with the context), in a profile on disk, in Firefox's permanent private browsing, and with storage turned off beneath the page, in two browsers of the three (Firefox's preferences `dom.storage.enabled` and `dom.indexedDB.enabled`; Chromium's flags `--disable-local-storage` and `--disable-databases`; WebKit not tried). Neither is the setting a visitor would press, which is left by hand, below.

| | `localStorage` | IndexedDB | A private file |
|---|---|---|---|
| There, isolated and under the policy | All three | All three | All three on a profile |
| Firefox, private browsing | Works; gone when the browser closes | Works; gone | **Refused:** `SecurityError` from `getDirectory` |
| Storage off by a preference or a flag (Firefox, Chromium) | **`localStorage` is `null`:** any touch throws a `TypeError` | Still there | Still there |
| 400 kB written / read back | 0.07 to 0.34 ms / under 0.01 | 0.24 to 0.92 / 0.08 to 0.24 | 0.86 to 2.8 / 0.44 to 0.72 |
| 4 MB written / read back | 0.8 to 6 ms / under 0.2 | 2 to 22 / 0.2 to 13.6 | 5 to 7 / 2.3 to 4.5 |
| First read after the browser starts, 400 kB | 0.04 to 1.9 ms | 1.5 to 12 | 1.3 to 6.7 |
| A write started as the tab is left | **There after, every time** | Seen once: Chromium, after the close (see below) | Never |
| Its limit | Between 5,177,344 and 5,242,880 characters in all three (written in blocks of 65,536; the 80th refused); `QuotaExceededError`; a refused rewrite keeps the old value | The origin's (10 GB; WebKit 1 GB in memory, 20 GB on disk) | The origin's |
| Its size | Counted from what is stored (a string's length): reasoned, not a trial | Counted the same | The file's own, from its handle (read in `timed`: the bytes written) |
| Another tab hears a write | `storage`, 0 to 2 ms | A `BroadcastChannel`, 0 to 1 ms | A `BroadcastChannel` |

Beside the table:

- **No request was heard** during the trials that leave the page loaded (`there`, `timed`, `quota`, `persist`: 0 in every context); the trials that load the page again (`leaving`, `tabs`, `cold`) weren't listened to. None blocked a frame: the longest read, a cold one, was 12.1 ms, and `localStorage`'s synchronous read of 400 kB was under 2 ms.
- **The first read after a restart comes after Tycho's page has loaded,** and the page's own sweep of the export directory has opened the private file system by then: the private file's figure is not its store's first touch.
- **Only `localStorage` keeps a write made in `pagehide` or `visibilitychange`.** IndexedDB's was there once, in Chromium, after the tab's close; the close follows a round that navigated away, whose own late write it may have been, so even that one isn't sure. The close is a tab's (`page.close`), not the browser quitting. An asynchronous store has to write at each change and can lose the last one; `localStorage` can also write as the tab is hidden.
- **`navigator.locks` and `BroadcastChannel` work in all three,** and a lock one tab holds is refused to the other. WebKit's in-memory context heard no `storage` event; its profile on disk did (a trait of Playwright's context, not of Safari's storage).
- **`navigator.storage.persist()`** answered `false` with no prompt in Chromium and WebKit, and never answered in Firefox within 3 s (MDN: Firefox asks the visitor in a popup; Chrome and Safari decide by themselves). Proposed: never called. A permission prompt for a few KB of view definitions costs more trust than it buys.
- **With `localStorage` off beneath the page it is `null`, not a store that throws on write** (a preference in Firefox, a flag in Chromium; what Chrome's and Safari's own settings do is by hand). The store's module reads it inside a `try`, once, and treats `null` as no storage.

**What each browser deletes by itself,** read on 2026-12-18 from WebKit's pages and MDN, not seen happen:

- Safari deletes "all cookies created in JavaScript and all other script-writeable storage after 7 days of no user interaction with the website", counted in days of Safari use; the list names IndexedDB, LocalStorage, and service worker registrations and cache ([Tracking Prevention in WebKit](https://webkit.org/tracking-prevention/)). The text gates it on no classification as a tracker, so it reads as applying to any site. A click, tap, or key on the site counts; scrolling doesn't. A web app on the Home Screen is exempt.
- **A private file isn't named in that list,** and no page read says whether "all script-writeable storage" covers it. Not known; not a reason to choose it.
- Whether `persist()` exempts an origin from the 7-day rule isn't stated ([Updates to Storage Policy](https://webkit.org/blog/14403/updates-to-storage-policy/) says an origin "in persistent mode" may be excluded from eviction, and that WebKit grants it by heuristics such as being a Home Screen web app).
- Chrome and Firefox delete an origin's storage only under storage pressure, the least recently used origin first, or when the visitor clears it ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria)). A private window's storage "is usually deleted when the private browsing mode ends".

**Not run, each by hand:** a private window in Chrome and in Safari (Playwright has neither; its in-memory context is the nearest); Chrome's and Safari's own "block site data" setting; and Safari's deletion after seven days, read by hand against the section's sentence before the work closes.

### Proposed, each for the owner's forms

1. **`localStorage`.** A kept list at the caps above is well under its 5.17 million characters, it is the one store whose last write survives the tab closing, it works in a private window in Firefox where a private file is refused, it reads in under 2 ms after first paint, and it needs no schema. Against it: IndexedDB (asynchronous, a schema and its upgrades, loses a write made as the tab closes in two browsers of three) and a private file (refused in Firefox's private browsing, loses that write in all three; its one advantage is a size from its own handle).
2. **Its size is counted from what the store returns,** by any tab, never from `navigator.storage.estimate`. Trust's notes proposed a kept view's size "from its own handle" ([`tycho-trust.md`](tycho-trust.md), "Proposed", its last line); the decision (2026-12-16) ties a size "from its own file" to an export's copy alone, so a count revises nothing. Two things it leaves for the forms: **what is counted** (a string's length is UTF-16 units; proposed, the text's UTF-8 bytes, which is what the visitor's views weigh, not what a browser's disk format takes), and **the unit:** the section's sizes are whole MiB and "under 1 MiB" below one (`holds.rs`, `size_text`), which would say "under 1 MiB" of every kept list measured. Kept views need KB, or the section says a count and no size.
3. **One key a file's entry** (the file's name in the key), so a write rewrites one file's views and a second tab's write of another file touches nothing of this one. The list is the keys with Tycho's prefix.
4. **Two tabs:** each tab hears the other's write of the same file by the `storage` event, says so, and stops writing that file until its visitor chooses, as the spec proposes. A removal is heard the same way (`newValue` null: Forget in another tab): this tab's views stay for the session and it stops writing, or it would write the views back. No lock is needed for a synchronous write of one key.
5. **A write that fails** (`QuotaExceededError`, or `localStorage` `null` or throwing) leaves the old entry whole, as measured, and is said on the switch: "Couldn't keep these views: this browser's storage is full" or "…is turned off". The switch is not drawn as on.
6. **A private window:** nothing tells a page it is in one, so the switch can't say so there. The note's sentence carries the limit for every browser instead: "Your browser may clear this: a private window does when it closes, and Safari after seven days in which you didn't click or type here."
7. **Never `persist()`.**

## How a view rides a link

### Its length

Characters after the `#`, for the short form of each view (base64url of the JSON; then the JSON compressed first):

| View | Percent-encoded | base64url | Deflate, then base64url | Brotli 11, then base64url |
|---|---|---|---|---|
| GCAT, All rows | 133 | 100 | 86 | 99 |
| GCAT, three filters and a sort | 505 | 378 | 230 | 207 |
| GCAT, one pinned, two hidden, filtered | 689 | 514 | 288 | 254 |
| GCAT, a grouping | 614 | 464 | 263 | 239 |
| GCAT, a pivot | 1,996 | 1,582 | 500 | 459 |
| 1,000 columns, a pivot of 24 | 3,255 | 2,463 | 479 | 403 |
| GCAT, a width on every column | 2,671 | 2,100 | 636 | 550 |
| 1,000 columns, a width on each | 68,438 | 58,947 | 4,502 | 1,855 |
| GCAT, 30 filters, each unlike the others | | 2,315 | 786 | 716 |
| GCAT, 100 filters | | 7,303 | 1,703 | 1,472 |
| GCAT, 240 filters | | 17,242 | 3,338 | 2,739 |

- **Percent-encoding the JSON is always the longest** (every quote and brace is three characters).
- **Compression is worth it past about 250 characters:** nothing on All rows, a third off three filters, two thirds off a pivot. With it, every view of the cases driven is under 800 characters but a width on each of 1,000 columns (4,502); a hundred unlike filters are 1,703 and 240 are 3,338.
- **The page's `CompressionStream('deflate-raw')` is in all three browsers,** wrote text of zlib's length at level 9, and read it back whole; under 2 ms in Chromium and Firefox, 25 ms on WebKit's first call. It is asynchronous, and Share's copies write the clipboard in the press's own task: so the link is written when the Share menu opens (which "too large for a link" said before the press needs anyway), never between the press and the write.
- **A compressor in the wasm** was not built or sized. `miniz_oxide` and `flate2` are in Tycho's dependency graph already (GPUI's image crates), so the cost may be small; it is the address's part to measure if the page's own stream is not chosen. Brotli is longer than deflate on All rows, 8 to 16% shorter on the ordinary views, and more on the largest (59% on 1,000 widths); it is in no browser's stream API.

### What an address survives

- **Every browser took a fragment of 1,000,000 characters whole,** the page drawing its first frame; at 2,100,000 Chromium and Firefox refused the navigation and WebKit took it. A browser's limit is far past any view.
- **The switch's form carries the fragment through its redirect,** whole at 32,000 characters in all three, the page coming back remote. The fragment tried held no second `#`; an address with a view after one is the check's to run through the page once it is built.
- **What cuts a link is what carries it** (a mail client, a chat app, a document), and that is **not run: by hand, by the owner,** once, with the date: a link of about 500, 2,000, 4,000, and 8,000 characters pasted through each and followed. `just tycho view-sizes` prints forms to build them from.

### With a remote file's address

Read in `crate/src/remote.rs` and `web/src/frame/address.ts`:

- **The address parser already cuts an address at a second `#`** (`Address::read`: `rest.split_once('#')`), and no address it writes holds one (`Address::fragment` is `#` and the `href`, query included). So `#https://host/file.parquet#<view>` reads today as the file's address alone: a build that reads no view opens the file and ignores the view: on the open it rewrites the page's address to the file's own, and on the strict page Allow posts the ask's address alone. A view of a dropped file has no address before the mark, so the same build says it can't read the link (`LINK_UNREAD`): unreadable, said, nothing opened.
- **The page compares whole fragments** (`address.ts`, `canonical`): the tab's note, the open file's address, and a `hashchange` are matched as the whole text after the first `#`. With a view after the address, "is this the open file's address" has to compare the address's part alone, or a link to another view of the open file reads as a link to another file and asks to replace it; and the tab's own reload, with a view still after its address, isn't known as this tab's and asks again where it opens at once today. That module's change, with its test.

### When a link's words can be drawn

A link to a remote file on the strict page, as built today (nothing is asked of the host), cold, unthrottled:

| | First paint | GPUI's first frame | The link's ask drawn | After the first paint | What moved |
|---|---|---|---|---|---|
| Chromium | 89 ms | 240 ms | 620 ms | 531 ms | The first box, up 25 px; a layout shift of 0.004 |
| Firefox | 123 ms | 445 ms | 524 ms | 401 ms | The first box, up 25 px |
| WebKit | 178 ms | 528 ms | 619 ms | 441 ms | The first box, up 25 px |

- **The ask is React's** (`ask.tsx`), so it is drawn after the wasm and React's chunk, 400 to 530 ms after the first paint here (80 to 380 after GPUI's first frame), and far later on a slow connection. Until then the first screen is the plain one.
- **It moves the first box today.** The link's ask already shifts the first screen by 25 px as it arrives; the owner's rule of no layout shift is not met by the built ask, before any view is added to it.
- **A view's words can't be earlier than the wasm:** they are written from a state only the crate reads. The prerendered page can't hold room for them either, since it is one page for every visitor and the policy allows no inline script to read the fragment before the first paint.

### Proposed, each for the owner's forms

1. **In the fragment, after the address:** `#https://host/file.parquet#<view>` for a remote file, `##<view>` or `#view=<view>` for a dropped one (the second `#` is the mark, since no address holds one; which spelling for a dropped file is the form's question). `<view>` is a version's letter, then the short form's JSON, deflated, as base64url.
2. **Compressed by the page's own stream,** written as the Share menu opens. Against it: a compressor in the wasm (synchronous, one implementation for the link's writer and its reader, bytes not measured).
3. **A limit Tycho won't pass,** decided after the paste by hand. The candidates: 2,000 characters for the whole link (every view measured fits but 240 filters and a width on each of 1,000 columns) or 8,000 (those too). Past it, Share's line says so before the press.
4. **The link's block takes the place of something already on the first screen,** at its size, never a block pushed in above the box: the one way a view's words arrive with no shift. And the built ask's 25 px is mended with it, since it is the same block. Drawn at the boards.
5. **`address.ts` compares the address's part,** and the view's part is spent once it is applied (the spec's proposal), so the tab's reload opens the file as All rows.
