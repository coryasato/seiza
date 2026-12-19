# Tycho: a view written down, kept, and linked, tried

Research for Tycho's "Views kept on the device, and the link to a view" (`apps/tycho/PLAN.md`): what a view's state weighs as it is written, where a browser can keep it, and how it rides an address. **Everything here is a proposal with its evidence;** the owner decided each on 2026-12-19 at the milestone's boards and forms ("Decided, 2026-12-19", at the end), and the decisions are in `apps/tycho/docs/DECISIONS.md`, "Scope". Where one differs from what this file proposes, the decision holds.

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
- **What "moved" means when few columns are named:** `order` is the shortest run of the drawn order's first names after which the rest are as the file has them. The run is placed by `Controller::new`'s own ordering (named first, the rest as the file has them), so that part of the reader is unchanged. Its cases, argued from the code here and run on real drags below ("The three things the first session left"): nothing moved, no `order`; a column dragged to the front, one name; a column dragged from the front to the end of `n`, `n - 1` names (the worst case, about 22 bytes a name); over another file with a column more, the new column lands after the named run, so a column dragged to the end is no longer last. That last case is the rule's cost, and the alternative (an explicit "last") is a second rule for one gesture.
- **A pin names the columns it pins.** `pinned` is a count of the first columns drawn. Written alone, a view that pinned the file's first column would pin whatever column is first in another file. The run in `order` is never shorter than `pinned`.
- **A column's type decides nothing** (the file's is taken over it) and is 14 to 20 of each column's bytes today. Left out, as proposed.
- **More of the file's text is in a state than column names and filter values:** a pivot's carried values (`of.grouping.across`), which are also its spread columns' names (`"Low Earth"`, `"Geosynchronous"`); and a group's rows' view's name, made of the group's values (`views::Name`'s `of_values`, which the plain context leaves out for that reason). What the README says a link holds names these too.

### The three things the first session left

Run 2026-12-18 on the same build (`just tycho view-sizes`, the cases `shown` and `moved-…`):

| File | View | Today | Short | base64url | Deflate, then base64url |
|---|---|---|---|---|---|
| GCAT | a pivot's cell's "Show rows", by the `rows` line its menu runs | 1,590 | 239 | 319 | 212 |
| GCAT | the sixth column dragged to the front | 1,459 | 99 | 132 | 112 |
| GCAT | the seventh dragged to after the third | 1,459 | 129 | 172 | 136 |
| GCAT | the first dragged to after the fourth | 1,459 | 119 | 159 | 128 |

- **A cell's rows are a view of the file's rows with a long name.** Two filters, one with its period (`{"column":"launch_date","period":"year","op":"=","value":"2023-01-01"}`), and its name, 51 of its 239 bytes. The name published is the list's text, already cut to `views::NAME_MOST` with its ellipsis ("launch_date (year) = 2023-01-01, orbit…"); `views::Name` holds more than that text (the uncut base, a number, `renamed`, `of_values`).
- **The `order` run, on a real drag, reads back as drawn.** The runs were 1, 4, and 3 names (15, 45, and 35 bytes), and each, placed as `Controller::new` places a state's columns (the named first, the rest as the file has them: `a_view_finds_its_columns_by_name`), gave the drawn order over the file it was made on. Over a file with a column more, at the end or in the middle, the new column lands where its file has it among the rest, after the run. Over a file with an unnamed column gone, nothing moves.
- **A column dragged back is not in its own run.** The first column dragged to fourth is written as the three it passed (`["satcat_no","cospar","launch_tag"]`): the run names what is now in front, and the dragged column is the first of "the rest". Over a file whose columns run the other way it is drawn last, not fourth. So the rule keeps a column dragged forward where it was put and a column dragged back only as far as the files agree on what follows; and it names columns the visitor never touched, which the check against a file has to treat as settings (dropped where missing), never as columns the view needs.
- **A grouping's `"share"` default stays.** `group::Grouping` reads a missing `share` as true and writes it only when false (`duplicates`). The field is in the build before any written state exists, so a version 1 state without it was written by a build that meant true. The rule it leaves for the controller's file: a field added to a state later is read, when missing, as what the earlier builds did, or the version goes up.

### Proposed, each for the owner's forms

1. **The written form** as the script writes it: `v`, `name`, `source` (kind, name, `read`; no `rows`), `columns` (only those with a width, a format, or hidden; no type), `order` (the run above), `pinned`, `filters`, `sort`, `of`, `shade`; a pivot's `across` its column and its period alone, if its values are read again ("The file, asked for again"), which takes the carried values out of every pivot's size above. `__tychoView` and the log's entries keep today's form.
2. **What Tycho set by itself is not written:** a pivot's fitted widths and its counts' formats, a grouping's `count` and `share` formats. They are set again as the view opens; only a width or format the visitor changed since is written. It takes the pivot from 1.2 KB to about what its grouping weighs. Against it: written as today (simpler; a pivot's link is 1.6 KB of address before compression, 500 after).
3. **A kept view's size, for the open question:** 0.1 to 0.4 KB for a view of the file's rows, 0.3 KB for a grouping, and for a pivot 1.2 to 1.8 KB as written today, about a grouping's by (2). Five views are about 2 KB. The switch's estimate is the sum of the open views' short forms, which the crate can write before anything is stored.
4. **Caps follow from the worst case, in bytes:** a hundred ordinary views of a file are about 40 KB, of pivots as written today 180 KB, of a width on each of 1,000 columns 4.4 MB. Proposed: every open view kept, up to a size a file (256 KB covers the first two with room), said on the switch when passed.
5. **The name:** a kept view writes its name as drawn and, only when true, that the visitor renamed it and that it is made of the file's values; a link writes the name alone, and its reader takes a link's name as made of the file's values (text from outside: the plain context leaves it out), cut to `views::NAME_MOST`. A number is part of the text; a name met again takes the list's next number as any does.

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
- **A compressor in the wasm** was not built or sized in this run (sized since: "A compressor in the wasm, priced"). `miniz_oxide` and `flate2` are in Tycho's dependency graph already (GPUI's image crates), so the cost may be small; it is the address's part to measure if the page's own stream is not chosen. Brotli is longer than deflate on All rows, 8 to 16% shorter on the ordinary views, and more on the largest (59% on 1,000 widths); it is in no browser's stream API.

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

## A link as input from outside

Read 2026-12-18 in `crate/src/view.rs`, `filter.rs`, `group.rs`, `read.rs`, `command/plan.rs`, and `remote.rs` at `29f9e9bb`. Nothing was run but the cases above.

**No state from outside is read today.** `Controller::new` is called by tests and the export's check alone, and `Controller::restore` by the log's ways back, with states the app wrote. A link's reader is the first, as the spec says.

**What the types refuse already.** Every struct and enum a state is made of refuses a field it doesn't know (`ViewState`, `SourceView`, `ColumnView`, `Format`, `Filter`, `SortView`, `Of`, `Grouping`, `Key`, `Across`, `read::Corrections`), a summary is read through its own parser, and an operator, a period, a kind, and a shade are closed lists. So a state holds no verb, a state nested deeper than the form can't be written, and `"export"` anywhere in it refuses the whole state. `Controller::new` then refuses a missing or repeated column, a pin past the columns, a width that isn't a positive length, a format on a column that holds no numbers, every column hidden, and a filter its column's type can't take.

**What nothing checks, each the reader's to add:**

1. **A grouping.** `Controller::new` copies `of` as written and `restore` keeps the controller's own over the state's, so no path has ever taken a grouping from a state. A typed `group` is checked in the plan in five steps: each name resolved to the file's column, a key named twice refused (the plan's own, not in `Grouping::check`), summaries named twice taken once, a carried spread through `Across::carried` and `merge_alike`, then `Grouping::columns` (which refuses the rest: no key, a period or a summary its column doesn't take, a spread that is a key, more than one value, a value twice, a period's value that isn't its start). The one function for both is those five steps lifted out of `plan.rs`.
2. **A pivot's counts.** `Across::groups` feeds `Grouping::cells`, which the build's admission estimates its peak from; `Across::of` is said ("24 of 402"). From a link both are the writer's numbers. `Across::carried` keeps neither.
3. **A filter's values are not made one.** The plan gives every filter `Filter::normalize`, so two spellings of one value are one filter; a deserialized filter skips it, and `1` and `1.0` on one column would be two chips and two builds. The reader normalizes each filter against the file's column, the grouping's own filters among them.
4. **No count is bounded.** Nothing caps a state's filters, a list's values, the columns named, or a correction's names; a typed line is bounded only by `command::LINE_MOST`, 10,000 characters. And **a compressed link inflates:** deflate can return about a thousand times its input, so a link under any length limit can hold megabytes of state. Proposed: one cap, on the state's text after it is inflated (the stream read no further than the cap, then refused), and nothing counted apart; 64 KiB a view covers every view measured, a width on each of 1,000 columns (44 KB) among them. It is a view's cap, a link's and a kept one's alike; a kept file's entry has its own, over all its views ("What the decisions leave open"). It stands in place of refusals by number: a thousand short filters that fit are read.
5. **A width has no upper bound, and a format is free text.** `Refused::Width` takes any finite positive number; `Format::decimals` is any `u8` and `Format::suffix` any string, drawn in every cell of its column. No press of the page's sets a suffix today (`%` is `Look::of`'s, for a share). Proposed: a width past the table's widest is refused as one that isn't a length; a suffix that isn't one Tycho writes, and decimals past a bound set where the reader is built, are refused.
6. **The source's name is any text.** `SourceKind::Url` holds no address (the type has no field for one), so "a URL in the source" can only be a name that reads as one, which opens nothing. Proposed: a name holding `/` is refused (no file's name from a device or an address's last segment holds one), so the case is a refusal with its line and not a name drawn; the characters `remote.rs`' `hidden` names (controls, direction marks and overrides, zero-width and tag characters) are taken out and the name cut, never refused, since that list holds what an emoji in a real file's name is joined with, and Copy link's own link must read. The same function cleans a view's name. Both are drawn in `<bdi>`, as a file's name is in the ask, the bar, and the Connections section.
7. **A correction's names.** A correction naming no column of the file changes nothing (`Reading::columns`, and its test), so a link's `as_text` of a column the file lacks is ignored without a word; proposed, said once in the opening's entry.

**A grouped view's state names two files' columns.** A view of a grouping has the grouped table's columns (its keys, `count`, `share`, its summaries; `Controller::made_of`), so its `columns`, `filters`, and `sort` name those, and only its `of` names the file's. The reader's order follows: the grouping against the file, the grouped table's columns from it (`Grouping::columns`), then the rest of the state against those. A pivot's columns are its values' labels, known only once the values are; and "Show all rows" holds two lists of filters, its own over the file and the grouped view's over the grouped table.

**The refusals, proposed,** each whole, before anything is built, in one line on the first screen (a link) or the list's notice (a kept view):

| Case | Line |
|---|---|
| Cut short, not base64url, not deflate, not JSON, a field no state has, a verb, a source's name holding `/` | "This link can't be read. It may have been cut short." |
| A later version | "This link was made by a newer Tycho." |
| Past the cap | "This link holds more than a view can." |
| A column the view needs is missing | "This file doesn't have the column mass_kg, which the view filters by. It's open as All rows." |
| A filter, a key, or a summary its column's type no longer takes | "mass_kg is text in this file, so the view's filter on it can't apply. It's open as All rows." |
| A grouping the plan would refuse | the plan's own sentence (`GroupRefused`) |

**An empty name:** a filter's, a key's, or a column's empty name is a column the file doesn't have, named as any missing one is; a view's empty name is `views::Refused::Empty` at a rename and, from outside, takes the automatic name; a source's empty name is refused as unreadable.

**A format, in two places.** The form's check refuses a suffix or decimals no build writes, whatever the file (5). The check against a file drops a format the form allows on a column that no longer holds numbers ("The file, asked for again"). `Refused::Format` stays the log's ways back's.

**Each row of the list and the table is a test of the reader,** natively, with the model over generated states the plan names.

**What a link starts without a press:** proposed as the spec has it. The view is said before the drop in the words the log and the preview already write (`views::view_line`, `plan::holds_line`), and its builds wait their turn and admission (`peak::Build`). A pivot's admission then rests on a count Tycho read itself (2).

## The file, asked for again

Read in the same files, and `workbench.rs`, `workbench/recovering.rs`, `views.rs`, `log.rs`.

- **"The columns the view uses" is two lists, and the reader that tells them apart is the short form's.** `Controller::new` needs every column a state names. The short form's reader applies `columns` and `order` by name after the view is made, so a missing one is dropped there; what the view needs is its filters', its sort's, and its grouping's columns (keys, spread, summaries, its own filters'), and for a grouped view the grouped table's columns its own filters and sort name.
- **A format on a column that no longer holds numbers** is `Refused::Format` today, and the spec lists it beside a filter that no longer applies. It is a setting and changes no row. Proposed: dropped as a missing setting's column is, the view opened; only what chooses or orders the rows refuses.
- **A CSV's corrections have their path already.** `Held::Csv` and `Workbench::open_csv` take the corrections a file is read with, built for a file opened anew by a correction. A link's or a kept entry's go in there, before the first chunk; nothing in `restore` changes.
- **A pivot's values, read again, is the cheaper and the truer.** Both paths are built: a typed `group … across` reads the values, and the recovery builds a pivot again from its state's values with no second read. But a value from outside goes through `Across::carried`, which always builds NULL's column and "Other" after the values named, so a link's pivot would open with two columns the first didn't have unless its rows fill them; read again, the columns are Tycho's choice over this file. Proposed: read again, the state's `values`, `other`, `of`, and `groups` not written at all, and the spread columns' own settings (a width the visitor dragged) matched by label after the read, dropped where the label is gone. It revises "a link reopens the same columns" (2026-11-27).
- **A view brought back needs a build where it had one.** A grouping's, a pivot's, and a sort's rows are tables DuckDB holds. The recovery brings such a view back parked and builds it when shown, the list saying "not rebuilt" until then; kept views come back the same way, so five kept views start no build but the one in front.
- **A view already open.** A `rows` line finds a view open on its filters and switches to it (`plan::rows_opened`). `Controller::same_rows` compares filters alone and has no caller outside tests, and filters alone don't tell a grouping from the file's rows (an unfiltered grouping and All rows both have none). A link's view is the same as an open one where its filters, its sort, and its `of` are; that comparison is new.
- **DuckDB stopped.** The refusal exists: `recovery::words::REFUSED`, "DuckDB is starting again. Try that when this view's rows are back."
- **The fingerprint couldn't be kept if it were wanted.** It is `std`'s `DefaultHasher` over the file's size and two ends, a hash Rust doesn't promise the same across versions. Not kept, as proposed.
- **A column the file has twice** is refused (`Refused::Repeated`) only where a state names it more times than the file has it, which stays; a state naming it once takes the first, and so does a filter. Left as it is, read again when the check against a file is built.

The rest of the spec's proposals (a kept file matched by name, a kept row's press, the sample, a file from a URL, the views made when the columns are known) read as written against the code, with nothing to add.

## What the decisions leave open

- **Caps, in UTF-8 bytes of written text.** A view: 64 KiB. A file's entry, all its views: 256 KiB (a hundred ordinary views are 40 KB; a hundred pivots, with nothing Tycho set written, about the same). Files: 10, so the worst kept list is 2.6 million bytes, and no more UTF-16 units than bytes: about half of `localStorage`'s 5,177,344, the keys and each entry's few other fields beside it. The file opened longest ago is dropped at the eleventh.
- **The Connections section needs a figure and a key of its own.** `trust::Counts::kept` is the export directory's files and `KeptRow`'s `file` and `remove` are a file's name in that storage, which `Trust::removable` checks a Remove against. A kept file's views are another list in the page's counts, with their own Forget checked the same way. Sizes there are `holds::size_text`'s whole MiB, "under 1 MiB" below one, which would be every kept list's line: a kept view's size is said in KB.
- **Nothing of the page writes `localStorage` today.** `sessionStorage` holds the tab's note (`address.ts`, read by `trust.ts`); `web/scripts/page-rules.ts` has no line about either. The store's module and its lint line are both new.
- **The density** is a module's variable in `core.ts`, Comfortable until changed and at a phone always. Read from `localStorage` right after the first frame (under 2 ms), it is set before any file can open, since the engine isn't locked yet: no table is drawn at the old density.
- **The log.** `Origin` has eight words and `Origin::named` refuses any other, so a new origin for views brought back is added on both sides. `undo` at a view's first entry is `Undo::Close`: a view brought back needs a first entry that isn't one, or `undo` there closes a kept view.
- **`Views::move_by` swaps two neighbors;** a drop is a move to a place, a new call beside it, All rows fixed as it is there.
- **The estimate** is the sum of the open views' written forms and the stored size is the entry's text, both counted in UTF-8 bytes by the crate, which writes the text the page stores.

## Met in the reading, with no decision yet

Each for the boards or the forms, with what is proposed:

- **An older build in an open tab meets a newer build's kept entry.** "An entry the reader can't read is dropped" would have it delete the newer build's views. Proposed: an entry of a later version is left as it is and not listed; only one of a version this build reads, and can't, is dropped.
- **A link that carries a pivot's `values`, `other`, `of`, or `groups` anyway.** Proposed: the written form's own type has none of them, so it is a field no state has, refused.
- **A pivot read again, with a filter or the sort on a spread column whose label is gone:** it chooses or orders the rows, so the view isn't opened and the column is named, as a missing column of the file's is. A width's is dropped.
- **A pin whose run names a missing column:** `pinned` is a count. Proposed: the pin is cut to the named columns the file has, in front, never moved to another column.
- **"Show all rows" and `duplicates`.** The plan's five steps are `group`'s; "Show all rows" of a pivot is refused only where its SQL is written (`GroupRefused::AllRows`), and `duplicates` is made by its own constructor. The one function checks an `Of` whole: both kinds, each list of filters against its own columns.
- **A link with corrections offered over an open CSV.** A correction reads the file again and may open it anew with one view. Proposed: over an open file the link's corrections are not taken, and that is said; the view is checked against the file as it is read now.
- **A column dragged back, over a file ordered otherwise,** lands where that file has it. Proposed: accepted, nothing said.


## The six read on 2026-12-19

What the second session left, read at `23c27708` in `web/src/frame/` (`share.tsx`, `views.tsx`, `view.tsx`, `core.ts`, `connections.tsx`) and `crate/src/` (`views.rs`, `trust.rs`).

- **A remembered file handle, priced.** Chromium alone hands one out (`showOpenFilePicker`, a drop's `getAsFileSystemHandle`). Tycho opens a file through an `<input type="file">` and a drop's `File` (`core.ts`, `fileInput` and `chosen`), and neither gives a handle, so both ways in would change, for one browser. A handle isn't text: it is kept in IndexedDB, a second store beside the one chosen for views. On return the page must ask leave to read it (`requestPermission`, on a press), which the browser may answer with a prompt. And what is kept is a pointer to a place on the visitor's disk. That is the price "the file itself can't be kept" rests on.
- **Forget.** With the file open, forgetting is the switch turned off: the views stay open for the session and on keeps them again, so nothing is destroyed and a "Forget them" button beside the switch is a second control for the same act. It destroys something only where the views are open nowhere: a row of the first screen's list, and "Forget everything". Close all, the one act of the list's with no undo, asks once where it is pressed, in its own menu (`views.tsx`, `ListMenu`): the same shape fits a row.
- **The switch's reach.** The frame publishes one file's views, and an entry a file is the store's form, so a file's switch needs no flag: the entry is the flag. A device's switch is one more key, and writes a file's text with no press on that file.
- **Copy link's press.** Share's copies write the clipboard in the press's own task from what the app answers at once (`copySql`, `copyContext`), and say what became of it in the item's own line and the live region (`ExportNews`); the menu's opening already calls the app (`exportCalls.room`). A link compressed by the page's stream is ready only some milliseconds after the menu opens (25 ms on WebKit's first call), so the item would need a state for "not ready"; compressed in the wasm it is an answer at once, as the SQL is, and its length is known to the crate, which writes Share's lines.
- **Every new call of the page's is listed.** The one path's rule lists each call of `core.ts`' `App` with what bounds it, and `web/scripts/page-rules.ts` fails on one missing (`.claude/rules/tycho/command.md`, "One path"). The switch, Forget, the kept list handed in, a link's text, a view moved to a place, and the settings each join it with their bounds.
- **A phone.** The views list there is the top bar's popover, headed by the file's facts, over the same foot as the panel's (`TopBarViews`, `ListFoot`): the keep row is one piece above that foot in both. The first screen at a phone is laid out from its top, so a list under the box moves nothing above it there; at a wide page the group is centered, and anything added in the flow moves the heading and the box.
- **A screen reader.** The page has a live region for each thing that speaks (an export's and the copies', the Connections section's, a read again's, the tasks', the readout's, the last answer), and none for the views list: a move says nothing today. One is new, in the frame, so it speaks with the panels shut, as the section's does (`TrustNews`).
- **The panels' state** is two variables of the page's (`core.ts`, `logOpen` and `columnsOpen`), both closed at first, the right panel opened by what needs it. Kept with the settings, they are read before a file can open, as the density is.

## A compressor in the wasm, priced

The first session left it unsized. Measured 2026-12-19 on the release build (`just tycho wasm release`, then brotli at quality 11): as it stands, 11,068,658 bytes and 3,049,710 as brotli; with one exported function that deflates a text at level 9 and inflates it back under a limit (`miniz_oxide` 0.8.9, in the lockfile already through GPUI's image crates), 11,099,899 and 3,059,539: **9,829 bytes of brotli, 9.6 KiB, 0.3%.** The function was a probe and is not in the tree.

## Decided, 2026-12-19

The owner decided each proposal above at the boards and in forms; the decisions are `apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-19, and hold wherever this file differs. Where they do: the link is deflated in the wasm, not by the page's stream; two tabs on one file are merged, where a tab that stops keeping and says so was proposed; the theme and the panels are kept with the density as the page's settings; a link's first screen has "Dismiss the link"; the built ask's 25 px is left as a bug, where it was to be mended with the link's block; the link's limit is 2,000 characters now, which the paste by hand may raise, where it was to wait for the paste; and a remembered file handle is the roadmap's, not refused.
