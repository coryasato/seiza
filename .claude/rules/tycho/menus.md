---
paths:
  - "apps/tycho/web/src/frame/menus.tsx"
  - "apps/tycho/web/src/frame/rowview.tsx"
  - "apps/tycho/perf/table.ts"
---

# The menus and the row view (Tycho)

A column's and a cell's menus and the row view on the page, and the check of the menus, the column list, the popover, and the row view. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## On the page (`web/src/frame/`)

- **The menus** (`menus.tsx`) are drawn from the frame's `columns` (so a column pinned or hidden since the press shows as it is now) and hold only what runs. In a grouped view a cell's menu leads with its group's "Show 1,364 rows" (`App.group_rows`, read before the menu opens): the one way to a group's rows from the table. Every word of it is the crate's (`group::CellRows`): a pivot's spread cell has its own head (its row's keys and its column), its own item (none on a cell with no rows), and a line under the items saying what opens. A column's two grouping items are there only where the frame's `tools.groupable` says they run, and "Show its profile" only where that profile isn't open. The table's presses open them (`subscribePress`: a canvas's coordinates moved into the page by the canvas's offset; a `tap` on a header only at a phone after a finger's press). A wide page's is Base UI's Menu with no trigger, a phone's a Drawer sheet, its rows 44 px.
- **A keep or leave out of a value** (a cell's menu, a Row tab field's) is one call, `App.keep_value`, with the press's `rows` or the Row tab's values' (`core.ts`'s `keepValue`): the crate reads the value whole and writes the filter. Every call that names a row from a press or a read carries its `rows` (`.claude/rules/tycho/frame.md`).
- **An action is a click's command or the table's call:** `core.ts`'s `act` with the column's `typed` name (**never quote a name here**), or `fitColumn`, `copySelection`. `App.copy` is never queued (`.claude/rules/tycho/frame.md`).
- Each menu holds its own open state, keyed by a count of menus opened, and is dropped once its closing has played (`onOpenChangeComplete`); every menu closes when another file opens.
- **Focus:** acting gives the table focus through the popup's `finalFocus` (focusing it from the item's handler leaves focus on `<body>` once the menu closes). An item that places focus itself (`Item.focuses`) has `finalFocus` `false`: a focus chosen at the closing's start is applied at its end, over the field's. Escape or a press outside gives focus back where it was. **A panel's own keys** (Escape, select-all) skip a key from outside its DOM: React passes a portal's events (a menu's) up to it.
- **The row view** (`rowview.tsx`): the Row tab, following the frame's `active` cell (none for a range of columns). Its row is read through `App.row` when the row, the view, or the file changes, and let go (`App.row_let_go`, its nested values with it) only as the row, the rows, or the file does or the tab closes, never where the same row is read again (a column hidden); the active field is kept in sight only when the row or the active column changes, scrolling the fields alone (`keepInSight`, **never `scrollIntoView`**, which scrolls the page around them; lint fails on one anywhere in `web/src/frame/`, `web/scripts/page-rules.ts`). The table's `double`, `enter`, and `open` presses open it (`core.ts`'s `openRow`); each but the double press asks for focus at its field (`docs/DECISIONS.md`, "Scope", 2026-11-25), taken once that row is drawn (`takeRowFocus`).
- **A nested value in the Row tab is a tree** (`nested.tsx`; `.claude/rules/tycho/nested.md`): the row before stays, faded, until the new row's values are in and its trees are or 100 ms have passed, and nothing moves as a tree lands.
- **The Row tab counts the view's rows** (the frame's `rowCount`, the shown table's own), never the toolbar's count, which can still be on its way. As it opens it says "Row 5 of 62,823" in its live region. Opening it narrows the table: `showActiveAfterResize` moves the active cell back into view once the canvas has its new width (`App.show_active`).
- **A menu whose column is gone closes itself** (`Menus`), or it opened again when a view with that column came back.
- **Previous row and Next row are `aria-disabled` at the ends, never `disabled`:** a disabled button drops its focus to the page (lint holds it, `page-rules.ts`). Its copies (`copyRowText`) open the clipboard's write in the press's task with `App.row_text`'s whole text, or write the value the tab holds at once where a browser has no ClipboardItem. A field's menu (`openFieldMenu`) closes when the tab moves to another row (`closeFieldMenuOff`).

## Its check

- **The table's menus, the column list, the popover, and the row view** (`just tycho table [url] [--only <browsers>]`, `perf/table.ts`; steps in its header): in three browsers, wide and at a phone. Next row's column is the drawn place, not the index (an unpinned column stays first), and a tap on a header off the screen lands nowhere. Run it on the release build after a change to the menus, the panels, the popover's settings, or the presses the table sends the page.
- **A change to the Row tab runs `just tycho nested` too** (`.claude/rules/tycho/nested.md`).
