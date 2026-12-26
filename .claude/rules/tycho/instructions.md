---
paths:
  - "apps/tycho/crate/src/instructions.rs"
  - "apps/tycho/crate/src/instructions/**"
  - "apps/tycho/crate/src/workbench/contexting.rs"
  - "apps/tycho/web/public/llms.txt"
  - "apps/tycho/web/public/llms-actions.json"
  - "apps/tycho/perf/context.ts"
---

# The instructions and the context (Tycho)

What an outside assistant or a browser agent reads: the instructions (`/llms.txt`), the capability schema (`/llms-actions.json`), and the context a visitor copies; where the page draws and serves them; their check. Tycho hosts no model and takes no key: it is the tool an assistant operates, by the clipboard or by the visitor's own browser agent, through the one input (`docs/DECISIONS.md`, "Scope", 2026-12-15). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

**None of it is a boundary.** The grammar, the locked engine, and the connection policy are; the texts are help for an honest model. Never loosen a refusal because the text says an agent won't try it.

## In the crate

- **One table, three texts** (`crate/src/instructions.rs`): `verbs()` holds every verb the bar runs (`command::runs`), in the order taught, each with its JSON forms, its parts and their types, whether it's sent alone (`Alone`, `AfterClears` for the four questions a `clear` may precede), and its examples; the catalog's four are written from `catalog::ENTRIES`. `command::json_step` reads each verb's allowed keys from the parts' consts (`FILTER`, `SORT`, …), so a part added to one is added to the other. `schema()` writes it as a JSON Schema of an action, `text()` as the instructions, `context::write` as the context's fixed half (the instructions without the agent's section).
- **A new verb or part** gets its row in `verbs()` with an example, besides what `.claude/rules/tycho/command.md` lists. The tests fail without one (`instructions/tests.rs`): the verbs taught are `runs()`, each once; every example parses and plans against an example file; a verb taught as sent alone is refused after another step; an action the schema allows parses, and one it refuses is refused by the grammar or the plan (the cases a verb, held by a validator of the schema keywords used, which fails on any other).
- **The two files are committed** (`web/public/llms.txt`, `web/public/llms-actions.json`), and a test fails while either differs from the module's text: `TYCHO_INSTRUCTIONS=write cargo test -p tycho --lib instructions` writes them again. Read the text through once after a change to its words: a model and a person both read it. It quotes the refusals' own consts (`plan::OPEN_SAID`, `plan::EXPORT_ALONE`, `command::SQL_FORM`), never a copy of their words.
- **The context** (`instructions/context.rs`, called by `workbench/contexting.rs`) is written at the press from what's held, never from a read: the view in front as the actions that make it, the file's columns with their numbers, types, and the ranges and null counts the footer or an exact profile of the file's rows already holds (`Profiling::known`), and for the copy with sample rows the first five rows the table holds and the common values of exact profiles (`Profiling::common`). **It sends no query in any state of the file:** add nothing to it that reads. A column with nothing read says its type alone. The source's kind is a word (`csv`, `jsonl`, …), and a nested column's type one word, `list`, `object`, or `json` (`context::column_word`), never DuckDB's name of it.
- **The file's text in it is data, marked:** every name and value is a JSON string through `marked` (control, direction, invisible, and tag characters as `\u` escapes), cut at `NAME_MOST` (120); `COLUMNS_MOST` (200) columns listed. **The plain copy holds no cell text:** a text column's filter value, a pivot's spread labels, and a view named by its keys' values are left out and said to be (`views::Name::of_values`).
- **A column's number** in JSON names the file's columns as the last copied context listed them (`Workbench::note_context`, `Numbered::of`), noted only once the page says the clipboard took it (`context_copied`). Another file chosen lets the note go; an open again of the same handle (a `read`, DuckDB's restart) keeps it, and the names and order decide (`Opens::again`, `Workbench::replace_for`).

## On the page

- **Three presses** call `App.context(cells)` and write in the press's own task (`share.tsx`' `copyContext`, `writeText`): Share's "Copy context" and "Copy context with sample rows" (`.claude/rules/tycho/export.md`), and the sentence's answer's Copy context (`bar.tsx`' `SentenceAnswer`, its words `plan::SENTENCE`). Each outcome is said in its own line and region (`data-context-said`, Share's live region), never the bar's answer or the kept answer. A refused copy is kept nowhere and notes nothing.
- **The instructions are linked, never fetched by the page:** `index.html`'s `<link rel="alternate" type="text/plain" href="/llms.txt">` and the first screen's link (prerendered, `target="_blank" rel="noreferrer"`), in both states' documents; the context's first line names the page's origin and `instructions::PATH`. `smoke` fails a request for either file.
- **Served as static assets,** with `_headers`' isolation and framing headers, no Worker code (`worker/CLAUDE.md`); `vite.config.ts`' `instructionsType` gives `/llms.txt` its charset on the dev and preview servers, and in the build by a rule in `_headers`. Each path is in the zone's allowlist (`docs/hosting.md`).
- **What an agent reads back** is the kept answer (`.claude/rules/tycho/command.md`); the text names it (`data-last-answer`). A change to its attributes changes the text.

## Its check

- **The clipboard and agent routes** (`just tycho context [url] [--only …] [--browsers …] [--port n]`, `perf/context.ts`; scenarios in its header): in three browsers on the release build's preview, the context copied from Share and from a sentence's answer, held to the file as native DuckDB reads it (types, the footer's ranges and nulls, no cell text) and to the committed instructions; the copy with sample rows, refused, mid-load, under a haze, and with DuckDB stopped, no query sent by the press; every example in `/llms.txt` typed by keys, set by script, and pasted (an example it doesn't know fails it); what comes back refused, in the words the instructions quote; what an agent reads back; the two files; an address over an open file in each state, against its own host on `127.0.0.1`. About 5 minutes a browser, most of it `examples`. Run it after a change to the instructions, the context, the grammar's JSON, the bar, the kept answer, or Share.
