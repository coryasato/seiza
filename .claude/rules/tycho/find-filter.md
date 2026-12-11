---
paths:
  - "apps/tycho/crate/src/find.rs"
  - "apps/tycho/web/src/frame/toolbar.tsx"
  - "apps/tycho/web/src/frame/find.tsx"
  - "apps/tycho/perf/filter.ts"
---

# Find and the toolbar (Tycho)

Find's half in the crate, the toolbar and find's bar on the page, and the check of sort, filter, and find. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **Find** (`crate/src/find.rs`; the page draws its bar): the term goes to the table's `set_find`, a step to `find_next` or `find_previous`. The count and the current match's place are each a query (`ViewRows::find_count_sql`, `find_place_sql`), sent again when what it counts differs from what it was asked of (`Finding::sync`, from the render: the term, the shown columns in order, the filters, the rows, the sort and current match for the place; a CSV's rows don't count while it loads, so its count is sent once as it loads and again when it's done); the one out is canceled as it's replaced (`find::Out`). A count that fails or is canceled from elsewhere is sent again after `find::retry_after` (5 s, doubling to a minute while what it counts stays the same). A match in a column hidden since isn't landed. **On a remote file past the line find is refused** (`Workbench::find_refusal`, `remote::find_refusal`): a typed term highlights and counts nothing, its words said once in the notice as it starts to be refused and taken off once it isn't (`About::Find`, URL 11; the bar's count's place left empty, `Finding::refused`), and the bar's `find` refuses its action whole. **Don't hang a recount on the table's events:** a hide or a move with no step out sends none.

## On the page (`web/src/frame/`)

- **The toolbar** (`toolbar.tsx`), drawn from the frame's `tools` and `columns` while a file is open: at a wide page a Base UI Popover on each control, at a phone a Drawer sheet. **A trigger keeps one shape whatever its state:** a remounted trigger loses an open popover's anchor. Everything acts through `act`. The filter editor's operators and words are `App.complete`'s (`in` and `not in` both take the list, a checklist where the values are known), its command `App.filter_line`'s (**the crate quotes each value: never quote one here**), and Apply runs on the bar's preview of that command. Its preview is the column's profile, asked for while it's on the column (`askProfileFor`) and never read again by typing, with the bars the command keeps from `App.filter_bins`; every word but the checklist's count line is the app's.
- **An action that ends a popup or a sheet closes it through itself** (the `Close` context), so its closing plays and gives the table focus (`finalFocus`); Escape gives focus back where it was.
- **A chip still building** (the frame names a header arrow's sort before the controller has it, `table::sort_chip`; the control alone while rows build after a filter was removed, `tools.rebuilding`) carries the ring once its wait is 0.4 s old, as a task's (`tasks.md`; `useShownAfter`, kept by name and shown view, so the control and its list draw it from the same moment); while it waits its × stops it (`stopChip`, or `stopFilter` with the filter's `line`, that filter alone), else it's the chip's command.
- **The count is never cut** (`useFit`): the chips sit in a box that clips (`[data-clip]`), and when it overflows the toolbar steps down, measured before it paints and stepped back once the row holds what the step before needed: the sort's note goes, then the controls take their icon form, then the values' chip is cut, then "from …" goes. A grouped view's toolbar leads with its keys and values (`docs/DECISIONS.md`, "Scope", 2026-11-28); a pivot's has its spread's chip between them (the frame's `grouped.across`), and its values' chip, "Cells: count" with the shade's icon where a grouping's reads "# count" (`docs/DECISIONS.md`, "Scope", 2026-12-07, "The pivot's values chip"), is a control whose popover holds the shade's switch (`ValuesChip`, `App.set_shade`; at a phone the spread's icon chip opens it as a sheet with the pivot's words, `PivotFacts`), open through the toolbar's own store (`kind: 'values'`), so find and another file close it. Its controls run by `onClick`: the toolbar is drawn only with a file, after React.
- **Find's bar** (`find.tsx`), opened by Cmd/Ctrl+F (`findKey`: taken once the toolbar is drawn, and let through from find's own input, so the second press is the browser's, which the tag under the input and a live region say), the Find button, or the bar's `find` (the frame's `find.opens`). Opened over the command bar it closes the bar and takes its way back; over a menu, popover, or sheet each closes itself (`subscribeFind`). Its buttons don't take focus, so Enter goes on stepping; Escape and Close put focus on the table once a step has landed, else back where it opened.

## Its check

- **Sort, filter, and find** (`just tycho filter [url] [--only <browsers>]`, `perf/filter.ts`; steps in its header): in three browsers, wide and at a phone, and in Chromium the chips' wait on `data/drop/asteroids-x3.parquet` (`skip` without it). Run it on the release build after a change to the toolbar, the editors, find, the filter or sort verbs, or the view's rows.
