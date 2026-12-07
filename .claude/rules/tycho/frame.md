---
paths:
  - "apps/tycho/crate/src/frame.rs"
  - "apps/tycho/crate/src/row.rs"
---

# The frame's seam (Tycho)

`frame.rs`, what the workbench publishes to the page and the page's calls into it, and `row.rs`, a row's values. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

- **The canvas holds the table alone;** the top bar, the first screen, the command bar, the log, the panels, and the status bar are the page's (`web/CLAUDE.md`). The workbench describes all of it as one `FrameView`, published from its render each time it changes (`Workbench::publish_frame`). What the frame says is written in Rust (`Workbench::message`, `frame::facts`); the page only shows it.
- **A press the page answers goes as an event, never as state:** the sink's `press` (`frame::Press`, from `Workbench::table_pressed`). A popover opened on a cell outside the selection selects that cell first (`Workbench::select_popover_cell`); its button and the cell menu's "Focus row in panel" (`open_row`) send `open` only after the frame carrying the selection is published (`open_after_frame`), since the Row tab drops a focus ask for a row it isn't on (`docs/DECISIONS.md`, "Scope", 2026-11-25). A range of columns leaves no active cell.
- **The page's calls are `#[wasm_bindgen]` functions,** each run on GPUI's next turn with the window and the app, the window redrawn after; `copy` alone runs at once (`send_now`), so the clipboard's write opens in the press's task. Calls before the workbench exists wait (`PENDING`). **Never run one inside the workbench's update** unless it's the workbench's own (`on_workbench`): one that sets a global the workbench observes (the engine's status, the panel's) panics (`.claude/rules/gpui-web.md`, "A call into the app from the page").
- **The calls that answer at once** (`complete`, `filter_line`, `group_line`, `duplicates_line`, `group_periods`, `group_words`, `spread_words`, `line_preview`, `filter_bins`) read the copy of the open file's view the workbench leaves in `frame.rs` (`set_catalog`, from its render, compared in place since the table renders every frame of a scroll), never the workbench; `spread_words` reads the profile's counts left beside it (`set_distincts`).
- The page's menus act through `command` (a click's line, `About::Click`, a refusal said in the notice), `fit`, and `copy`. The frame's `columns` carries each column's name as a command writes it (`typed`).
- `spread_values` answers with a promise too (the group editor's read, `.claude/rules/tycho/grouping.md`), and `pivot` is `command` with the editor's switch.
- `row` answers with a promise: one row's values from the page the table holds or one row's query (`Workbench::row_values`), each cut at `row::MOST_CHARS`; `row_text` reads it uncut for the Row tab's copies (`row::copy_text`, quoted as the table's copy quotes). `select` (the Row tab's Previous and Next) selects and scrolls through the table's `select_in_view`, focus left on the page.
- **A refusal is published apart from a line of progress:** with a file open, `Workbench::notice` goes out as the frame's `notice` (`frame::NoticeView`: a number new each time one is said, so a dismissed refusal shows again; its tone, `error`, `accent` for the views' ceiling, or `plain`; its button's words), and `message` holds only what's loading and the engine's state; with none open the notice is the first screen's line. A refusal for DuckDB's budget (`refusal_words`, `FULL_MEMORY`) or a build's peak (`peak::refusal`) is said in Tycho's words, with "What it holds" (`peak::FREE_SOME`).
