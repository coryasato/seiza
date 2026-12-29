/**
 * The toolbar over the table, as the design canvas's Toolbar page draws it
 * (`docs/DECISIONS.md`, "Scope", 2026-11-21: one control a kind, never a
 * chip a filter, the count beside them): Filter, Sort, and Columns
 * outlined with nothing applied (Toolbar 0); a chip a kind with something
 * ("Filters · 5", "launch_date ↓" with its remove, "3 hidden"; Toolbar 1,
 * Option 1); the rows in view beside them. At a phone, the icons with
 * their counts (Option 3 at a phone, Toolbar 0 at a phone). Find at its
 * right (`find.tsx`): while it's open the chips step down to those icons
 * at a wide page (Find inline), and at a phone it takes a second row.
 *
 * What each control opens: the filters' chip their list (Option 1, its
 * list open), each filter read in words and removed alone, and "Add a
 * filter"; Filter, and "Filter this column" in a column's menu, the filter
 * editor (Filter 1 to 3, its preview drawn from the column's profile); the
 * sort's the sort editor (Columns 3); the hidden chip, or Columns, the
 * show-and-hide list (Columns 4). At a wide page each is a popover under
 * its control; at a phone a sheet from the bottom, but Columns, which
 * turns the panels' sheet to its Columns tab. Everything acts through the
 * page's `command` as a click (`core.ts`, `act`): the crate reads, checks,
 * and logs it, and the editors' foot is the command as the bar reads it.
 *
 * A grouped view's toolbar (Grouping 1, Duplicates 1) leads with its keys'
 * chip ("Group: orbit") and its values' ("count · sum(mass_kg)"), then the
 * filter and sort controls as any view's (one control a kind, so its own
 * filters are the same list), no Columns, what it was made of, and its
 * groups; with filters of its own, "Show all 511 rows" (`rows all`) at its
 * right, before Find. A pivot's (Pivot 1 and 5) has its spread's chip
 * between them ("Across: orbit", "Across: vehicle · 24 of 402"), and its
 * values' chip is a control: a popover holding the view's switch for its
 * cells' shade, the group editor's own row (`docs/DECISIONS.md`, "Scope",
 * 2026-12-07). At a phone (Pivot at a phone) the spread's icon chip opens
 * a sheet that says what the pivot is, in the words the icons leave out,
 * over the same switch.
 *
 * A sort or a filter still building (Task 2; `docs/DECISIONS.md`, "Scope",
 * 2026-12-01, the chips' wait): the rows stay as they were, and the chip
 * that asked carries the ring in its icon's place once the wait is 0.4 s
 * old (`useShownAfter`), so the chip is one width whether it waits or not
 * ("sorting" is its name's, for a screen reader), the sort's label the
 * asked sort, and the count "shown as they were until it answers", the filters' list the
 * ring on the asking filter's row; the sort's × stops its build
 * (`stopChip`) and gives back the order on screen, a filter's row's × that
 * filter alone (`stopFilter`). The count is never cut: what's before it
 * gives way first (`useFit`).
 */

import { Drawer } from '@base-ui/react/drawer';
import { Popover } from '@base-ui/react/popover';
import { Select } from '@base-ui/react/select';
import { Switch } from '@base-ui/react/switch';
import { createContext, Fragment, type ReactNode, type RefObject, useContext, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { ShowHideList, SHOW_HIDE_POPUP } from './columns.tsx';
import { act, appNow, askProfileFor, canvasKeys, closeFind, getFind, setLogOpen, setShade, setSheetTab, stopChip, stopFilter, subscribeFind } from './core.ts';
import { FindBar, FindButton, useFind } from './find.tsx';
import { Badge, Icon, type IconName } from './icons.tsx';
import { usePhone } from './log.tsx';
import { Ring, useShownAfter } from './tasks.tsx';
import type { ColumnFacts, ColumnType, Completion, FilterFacts, FrameState, Grouped, PanelProfile } from './state.ts';

/** What the toolbar has open: the filters' list, the filter editor (on
 *  `column`, its index, or the first one shown), the sort editor, or the
 *  show-and-hide list. */
type Open =
  | { kind: 'filters' }
  /** `back`: where Escape puts focus, when not on the control (a column's
   *  menu opened it from the column list's row, or from the table). */
  | { kind: 'filter'; column: number | null; back?: HTMLElement | null }
  | { kind: 'sort' }
  | { kind: 'columns' }
  /** A pivot's values' chip: the shade's switch; at a phone, its spread's
   *  chip's sheet. */
  | { kind: 'values' };

let open: (Open & { seq: number }) | null = null;
let opened = 0;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const getOpen = () => open;
function setOpen(next: Open | null): void {
  if (next) closedByFind = false;
  open = next && { ...next, seq: ++opened };
  for (const listener of listeners) listener();
}
/** Whether find closed what was open (Cmd/Ctrl+F over it): its closing
 *  leaves focus to find. Any other closing, find open or not, puts focus
 *  where it puts it. */
let closedByFind = false;
function closeForFind(): void {
  if (!getFind() || !open) return;
  closedByFind = true;
  setOpen(null);
}
const useOpen = () => useSyncExternalStore(subscribe, getOpen, () => null);

/** A column's menu's "Filter this column": the editor on it, Escape
 *  giving focus `back` where the menu was opened from. */
export function openFilterEditor(column: number, back: HTMLElement | null): void {
  setOpen({ kind: 'filter', column, back });
}

/** The editor open, closed with nothing applied: an Escape before it took
 *  focus (`columns.tsx`, `menuTakes`). */
export function closeEditor(): void {
  if (getOpen()) setOpen(null);
}

const count = (n: number) => n.toLocaleString('en-US');

/** "29,118 of 71,431 rows", or with nothing filtered "71,431 rows"; at a
 *  phone the rows in view alone; "Rows couldn't be made" if the view's own
 *  rows failed (the list says why). */
function RowCount({ state, phone, note }: { state: FrameState; phone: boolean; note: boolean }) {
  const total = state.file?.rows ?? 0;
  const shown = state.tools.shown;
  if (state.tools.failed) return <Failed what="Rows" />;
  // Its rows couldn't be built again since DuckDB stopped, or aren't yet
  // while it's down: no count ("When DuckDB runs out" 7).
  if (state.tools.rest || state.tools.unbuilt)
    return <NotRebuilt />;
  // The filters asked for aren't counted yet: no count beside them that
  // would read as theirs.
  if (state.tools.counting)
    return (
      <span data-count className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-foreground-subtle">
        Counting rows…
      </span>
    );
  return (
    <>
      <span data-count className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-foreground-subtle tabular-nums">
        <span className="text-foreground">{count(shown ?? total)}</span>
        {shown === null || phone ? ' rows' : ` of ${count(total)} rows`}
      </span>
      {note && <SortNote />}
    </>
  );
}

const NotRebuilt = () => (
  <span data-count className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-foreground-subtle">
    Not rebuilt
  </span>
);

/** A view whose own rows or groups failed: its count's place. */
const Failed = ({ what }: { what: 'Rows' | 'Groups' }) => (
  <span data-count className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-error">
    {what} couldn't be made
  </span>
);

/** A sort's copy builds: the rows are in the order before it (Task 2).
 *  Beside the count, never in it: the checks read the count's text. */
const SortNote = () => <span data-count-note className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-foreground-subtle">shown as they were until it answers</span>;

/** A grouped view's count: "10 groups", "Reading groups…" while its table
 *  is made, "Counting groups…" while its filters are built, "Not rebuilt"
 *  while it waits for "Try again", or "Groups couldn't be made" if its
 *  table failed (the list says why); and what it was made of before it, at
 *  a wide page. */
function GroupCount({ state, grouped, note }: { state: FrameState; grouped: Grouped; note: boolean }) {
  const n = state.tools.shown ?? grouped.groups;
  if (state.tools.failed) return <Failed what="Groups" />;
  if (state.tools.rest) return <NotRebuilt />;
  return (
    <>
      <span data-count className="shrink-0 pl-1.5 text-xs whitespace-nowrap text-foreground-subtle tabular-nums">
        {grouped.reading ? (
          'Reading groups…'
        ) : state.tools.counting ? (
          'Counting groups…'
        ) : (
          <>
            <span className="text-foreground">{count(n)}</span> {n === 1 ? 'group' : 'groups'}
          </>
        )}
      </span>
      {note && !grouped.reading && !state.tools.counting && <SortNote />}
    </>
  );
}

/** What a grouped view was made from: "from All rows, 1 filter", the
 *  last of the row to give way (the fit's last step). */
function GroupFrom({ grouped }: { grouped: Grouped }) {
  return grouped.from && <span data-from className="shrink-0 pl-1 text-xs whitespace-nowrap text-foreground-subtle">{grouped.from}</span>;
}

/** The switch for a pivot's cells' shade, the group editor's own row: the
 *  view's (`App.set_shade`), an entry in the log; `big` a finger's height
 *  (a phone's sheet). */
function ShadeRow({ on, big }: { on: boolean; big: boolean }) {
  return (
    <label className={`flex cursor-pointer items-center justify-between gap-4 text-foreground ${big ? 'min-h-11 text-sm' : 'min-h-6 text-[12.5px]'}`}>
      <span>Shade the cells by value</span>
      <Switch.Root
        data-shade
        checked={on}
        onCheckedChange={setShade}
        className="relative h-4 w-7 shrink-0 cursor-pointer rounded-full bg-border-strong outline-none focus-visible:ring-2 focus-visible:ring-accent data-[checked]:bg-accent-fill"
      >
        <Switch.Thumb className="absolute top-0.5 left-0.5 size-3 rounded-full bg-foreground-muted transition-[left] duration-100 data-[checked]:left-3.5 data-[checked]:bg-accent-on motion-reduce:transition-none" />
      </Switch.Root>
    </label>
  );
}

/** What a pivot's values' chip opens: the shade's switch; at a phone, what
 *  the pivot is first, in the words its icons leave out. */
function PivotFacts({ grouped, phone }: { grouped: Grouped; phone: boolean }) {
  const row = (name: string, value: string) => (
    <div className="flex min-h-9 items-center justify-between gap-4 text-sm">
      <dt className="shrink-0 text-foreground-muted">{name}</dt>
      <dd className="m-0 min-w-0 truncate text-foreground" title={value}>
        {value}
      </dd>
    </div>
  );
  if (!phone)
    return (
      <div role="group" aria-label="The pivot's cells" className="w-[248px] px-3 py-2.5">
        <ShadeRow on={grouped.shade !== false} big={false} />
      </div>
    );
  return (
    <div role="group" aria-label="The pivot" className="w-full px-4 pt-1 pb-2">
      <dl className={`m-0 pb-1 ${grouped.shade !== null ? 'border-b border-border' : ''}`}>
        {row('Group', grouped.keys)}
        {grouped.across !== null && row('Across', grouped.across)}
        {row('Cells', grouped.values)}
      </dl>
      {/* Once its values are read: it has no cells to shade before. */}
      {grouped.shade !== null && <ShadeRow on={grouped.shade} big />}
    </div>
  );
}

/** A pivot's values' chip at a wide page, "Cells: count" with the shade's
 *  icon (a grouping's says "# count"): a control, its popover the shade's
 *  switch. One shape whatever the switch says, so it stays the popover's
 *  anchor; cut as a grouping's is when the row is narrow. */
function ValuesChip({ grouped, cut }: { grouped: Grouped; cut: boolean }) {
  const current = useOpen();
  const shown = current?.kind === 'values';
  return (
    <Popover.Root
      open={shown}
      onOpenChange={(now) => {
        if (now) setOpen({ kind: 'values' });
        else if (getOpen()?.kind === 'values') setOpen(null);
      }}
    >
      <Popover.Trigger
        data-values
        title={cut ? `Cells: ${grouped.values}` : undefined}
        aria-label={`Cells: ${grouped.values}, ${grouped.shade ? 'shaded by value' : 'not shaded'}`}
        className={`flex h-[26px] cursor-pointer items-center gap-1.5 rounded-md pr-1.5 pl-2 text-[12.5px] whitespace-nowrap outline-none focus-visible:shadow-[0_0_0_2px_var(--accent)] ${cut ? 'min-w-[60px] shrink' : 'shrink-0'} ${ON}`}
      >
        <Icon name="shade" size={13} className="shrink-0" />
        <span className="min-w-0 truncate">Cells: {grouped.values}</span>
        <Icon name="chevd" size={11} className="shrink-0" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={6} collisionPadding={8} className="z-20 outline-none">
          <Popover.Popup
            data-menu
            // Find opened over it: focus is find's; else back on the chip.
            finalFocus={() => !closedByFind}
            className="max-w-[calc(100vw-16px)] overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none select-none"
          >
            <PivotFacts grouped={grouped} phone={false} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** A grouped view's keys' and values' chips: what it is, not a control
 *  (Grouping 1); a pivot's spread's between them, and its values' a
 *  control (`ValuesChip`). At a phone its keys' icon and how many, and a
 *  pivot's spread's, which opens its sheet (`PivotFacts`). */
function GroupChips({ grouped, phone, cut }: { grouped: Grouped; phone: boolean; cut: boolean }) {
  const keys = grouped.keyCount;
  const pivot = grouped.across !== null;
  if (phone)
    return (
      <>
        <span data-grouped aria-label={`Grouped by ${keys} column${keys === 1 ? '' : 's'}`} className={`flex h-[26px] shrink-0 items-center gap-[5px] rounded-md px-2 text-[12.5px] tabular-nums ${ON}`}>
          <Icon name="group" size={13} />
          <span>{keys}</span>
        </span>
        {pivot && (
          <button type="button" data-across aria-label={`Spread across 1 column: ${grouped.across}`} onClick={() => setOpen({ kind: 'values' })} className={`${CHIP} h-[26px] gap-[5px] px-2 tabular-nums ${ON}`}>
            <Icon name="pivot" size={13} />
            <span>1</span>
          </button>
        )}
      </>
    );
  return (
    <>
      <span data-grouped className={`flex h-[26px] shrink-0 items-center gap-1.5 rounded-md pr-[9px] pl-2 text-[12.5px] whitespace-nowrap ${ON}`}>
        <Icon name="group" size={13} />
        <span>Group: {grouped.keys}</span>
      </span>
      {pivot && (
        <span data-across className={`flex h-[26px] shrink-0 items-center gap-1.5 rounded-md pr-[9px] pl-2 text-[12.5px] whitespace-nowrap ${ON}`}>
          <Icon name="pivot" size={13} />
          <span>Across: {grouped.across}</span>
        </span>
      )}
      {grouped.shade !== null ? (
        <ValuesChip grouped={grouped} cut={cut} />
      ) : (
        // A pivot's before its values are read says what it will: no switch yet.
        <span data-values title={cut ? `${pivot ? 'Cells: ' : ''}${grouped.values}` : undefined} className={`flex h-[26px] items-center gap-1.5 rounded-md pr-[9px] pl-2 text-[12.5px] whitespace-nowrap ${cut ? 'min-w-[46px] shrink' : 'shrink-0'} ${ON}`}>
          <Icon name={pivot ? 'shade' : 'hash'} size={13} className="shrink-0" />
          <span className="min-w-0 truncate">
            {pivot && 'Cells: '}
            {grouped.values}
          </span>
        </span>
      )}
    </>
  );
}

/** "Show all 511 rows" (Duplicates 1): every row of the groups in view, as
 *  a view of its own (`rows all`); "Show all rows" where their count isn't
 *  known. At a phone its icon. */
function ShowAll({ grouped, phone }: { grouped: Grouped; phone: boolean }) {
  const label = grouped.behind === null ? 'Show all rows' : `Show all ${count(grouped.behind)} row${grouped.behind === 1 ? '' : 's'}`;
  return (
    <button
      type="button"
      data-action-show-all
      aria-label={phone ? label : undefined}
      onClick={() => act('rows all')}
      className={`${CHIP} mr-1.5 h-[26px] border border-accent font-medium text-accent hover:bg-accent-tint ${phone ? 'px-2' : 'pr-[9px] pl-2'}`}
    >
      <Icon name="rows" size={13} />
      {!phone && <span>{label}</span>}
    </button>
  );
}

const CHIP = 'flex shrink-0 cursor-pointer items-center gap-1.5 rounded-md text-[12.5px] whitespace-nowrap outline-none focus-visible:shadow-[0_0_0_2px_var(--accent)]';
const ON = 'bg-accent-tint text-accent';
const OFF = 'border border-border text-foreground-muted hover:bg-surface-raised hover:text-foreground';

/** The shown view's id, whose waits the chips draw. */
const shownView = (state: FrameState) => String(state.views.find((view) => view.current)?.id ?? '');

/** A sort's arrow as the chip writes it. */
const arrow = (direction: 'asc' | 'desc') => (direction === 'asc' ? '↑' : '↓');

/** What each control says, for its label and its look. */
interface Control {
  kind: 'filter' | 'sort' | 'columns';
  icon: IconName;
  /** At a wide page. */
  label: string;
  /** At a phone, beside the icon; null for none (nothing applied). */
  short: string | null;
  /** For a screen reader. */
  aria: string;
  on: boolean;
  chevron?: boolean;
  /** Its build is under way and drawn (past the task component's 0.4 s):
   *  the ring in its icon's place (Task 2; the chips' wait, a). */
  ring: boolean;
  /** The sort's: asked, its copy still building, so its × stops it
   *  (`stopChip('sort')`) and gives back the order on screen. */
  waiting?: boolean;
}

/** `rings`: which control's wait is drawn, the filter's and the sort's. */
function controls(state: FrameState, rings: { filter: boolean; sort: boolean } = { filter: false, sort: false }): Control[] {
  const { filters, sort } = state.tools;
  const hidden = state.columns.filter((column) => column.hidden).length;
  const sortName = sort && state.columns.find((column) => column.index === sort.column)?.drawn;
  return [
    filters.length
      ? {
          kind: 'filter',
          icon: 'filter',
          label: `Filters · ${count(filters.length)}`,
          short: count(filters.length),
          aria: `${count(filters.length)} filter${filters.length === 1 ? '' : 's'}${rings.filter ? ', filtering' : ''}`,
          on: true,
          chevron: true,
          ring: rings.filter,
        }
      : { kind: 'filter', icon: 'filter', label: 'Filter', short: null, aria: rings.filter ? 'Filter, filtering' : 'Filter', on: false, ring: rings.filter },
    sort && sortName
      ? {
          kind: 'sort',
          icon: 'sort',
          label: `${sortName} ${arrow(sort.direction)}`,
          short: '1',
          aria: `${sort.waiting ? 'Sorting' : 'Sorted'} by ${sortName}, ${sort.words}`,
          on: true,
          ring: rings.sort,
          waiting: sort.waiting,
        }
      : { kind: 'sort', icon: 'sort', label: 'Sort', short: null, aria: 'Sort', on: false, ring: false },
    hidden
      ? { kind: 'columns', icon: 'eyeoff', label: `${count(hidden)} hidden`, short: count(hidden), aria: `${count(hidden)} hidden column${hidden === 1 ? '' : 's'}`, on: true, ring: false }
      : { kind: 'columns', icon: 'columns', label: 'Columns', short: null, aria: 'Columns', on: false, ring: false },
  ];
}

/** A control's icon, or its ring while its build is drawn: the ring keeps
 *  the icon's place, so a build never widens the row. */
const ControlIcon = ({ control }: { control: Control }) => (control.ring ? <Ring size={13} /> : <Icon name={control.icon} size={13} />);

/** The kind a control opens: the filters' chip their list, Filter the
 *  editor. */
const opens = (control: Control): Open =>
  control.kind === 'filter' ? (control.on ? { kind: 'filters' } : { kind: 'filter', column: null }) : { kind: control.kind };

/** Whether `current` is what `control`'s popover holds: the filter's
 *  control holds both the list and the editor ("Add a filter" swaps one
 *  for the other in place). */
const holds = (control: Control, current: Open | null) =>
  !!current && (control.kind === 'filter' ? current.kind === 'filter' || current.kind === 'filters' : current.kind === control.kind);

/** A wide page's control: its button, and the sort's remove beside it in
 *  one chip; `compact` while find is open, its icon and count alone (Find
 *  inline), the same popover on it. Its popover keeps drawing what it held
 *  while its closing plays (Base UI drops the popup once it has), so it
 *  never fades out empty. */
function Chip({ control, state, compact }: { control: Control; state: FrameState; compact: boolean }) {
  const current = useOpen();
  const shown = holds(control, current);
  const acted = useRef(false);
  const last = useRef<Open | null>(null);
  if (shown) last.current = current;
  const held = shown ? current : last.current;
  // Each opening starts unacted, however it was opened: its trigger, a
  // column's menu (`openFilterEditor`), or "Add a filter".
  const seq = shown ? current?.seq : null;
  useEffect(() => {
    if (seq != null) acted.current = false;
  }, [seq]);
  const close = (byAction: boolean) => {
    acted.current = byAction;
    setOpen(null);
  };
  const removable = control.on && control.kind === 'sort' && !compact;
  return (
    <Popover.Root
      open={shown}
      onOpenChange={(now) => {
        if (now) {
          acted.current = false;
          setOpen(opens(control));
        } else if (holds(control, getOpen())) setOpen(null);
      }}
    >
      {/* One shape whatever the state, so the trigger stays the same
          element (the popover's anchor) as a sort comes and goes. */}
      <span className={`flex h-[26px] shrink-0 items-center rounded-md ${control.on ? ON : OFF}`}>
        <Popover.Trigger
          data-tool={control.kind}
          aria-label={control.aria}
          className={`${CHIP} h-full ${compact ? 'px-2 tabular-nums' : removable ? 'pr-1 pl-2' : control.chevron ? 'pr-1.5 pl-2' : 'pr-[9px] pl-2'}`}
        >
          <ControlIcon control={control} />
          {compact ? control.short && <span>{control.short}</span> : <span>{control.label}</span>}
          {control.chevron && !compact && <Icon name="chevd" size={11} />}
        </Popover.Trigger>
        {removable && (
          <button
            type="button"
            aria-label={control.waiting ? 'Stop the sort' : 'Remove the sort'}
            // While its copy builds, × gives back the sort the rows show
            // (the chips' wait, c); at rest it clears the sort.
            onClick={() => (control.waiting ? stopChip('sort') : act('clear sort'))}
            className="mr-[5px] flex size-[18px] cursor-pointer items-center justify-center rounded hover:bg-accent-tint"
          >
            <Icon name="x" size={11} />
          </button>
        )}
      </span>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={6} collisionPadding={8} className="z-20 outline-none">
          <Popover.Popup
            data-menu
            finalFocus={() => {
              // Find opened over it: focus is find's.
              if (closedByFind) return false;
              if (acted.current) return canvasKeys();
              const back = held?.kind === 'filter' ? held.back : null;
              return back?.isConnected ? back : true;
            }}
            className={control.kind === 'columns' ? SHOW_HIDE_POPUP : 'max-w-[calc(100vw-16px)] overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none select-none'}
          >
            <Close.Provider value={close}>{held && <Inside current={held} state={state} phone={false} />}</Close.Provider>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** Closes the popup or the sheet a control's inside is drawn in, through
 *  it, so its closing plays (a sheet clears the store once it has):
 *  `byAction`, an action ended it, and focus goes to the table as the
 *  menus' does; else (Cancel) back where it was, as Escape or a press
 *  outside puts it. */
const Close = createContext<(byAction: boolean) => void>(() => setOpen(null));

/** Close what's open after an action that ends it. */
function useDone(): () => void {
  const close = useContext(Close);
  return () => close(true);
}

/** The open control's inside, at either size. */
function Inside({ current, state, phone }: { current: Open; state: FrameState; phone: boolean }) {
  switch (current.kind) {
    case 'filters':
      return <FilterList state={state} phone={phone} />;
    case 'filter':
      return <FilterEditor key={`${current.column}`} state={state} column={current.column} phone={phone} />;
    case 'sort':
      return <SortEditor state={state} phone={phone} />;
    case 'columns':
      return <ShowHideList columns={state.columns} />;
    case 'values':
      return state.tools.grouped && <PivotFacts grouped={state.tools.grouped} phone={phone} />;
  }
}

/** The filters' list (Option 1, its list open). */
function FilterList({ state, phone }: { state: FrameState; phone: boolean }) {
  const done = useDone();
  const { filters } = state.tools;
  // The control's wait, by the same name and the same test.
  const ring = useShownAfter('filter', shownView(state), state.tools.rebuilding || filters.some((filter) => filter.waiting));
  // The last filter removed: nothing left to list, and the table takes the
  // keys, as after any action that ends the list.
  useEffect(() => {
    if (filters.length === 0 && getOpen()?.kind === 'filters') done();
  }, [filters.length]);
  return (
    <div className={phone ? 'w-full' : 'w-[340px]'}>
      <div className="flex h-9 items-center justify-between border-b border-border pr-2 pl-3">
        <span className="text-[12.5px] font-medium text-foreground">Filters · {count(filters.length)}</span>
        <button
          type="button"
          onClick={() => {
            act('clear filters');
            done();
          }}
          className="h-6 cursor-pointer rounded-[5px] px-2 text-xs text-foreground-muted hover:bg-surface-raised hover:text-foreground"
        >
          Clear all
        </button>
      </div>
      <ul className="m-0 max-h-[min(320px,50dvh)] list-none overflow-y-auto px-1.5 py-1">
        {filters.map((filter, i) => (
          <FilterRow key={`${i}:${filter.line}`} filter={filter} column={state.columns.find((column) => column.index === filter.column)} phone={phone} ring={ring} />
        ))}
      </ul>
      <div className="border-t border-border p-1.5">
        <button
          type="button"
          onClick={() => setOpen({ kind: 'filter', column: null })}
          className={`flex cursor-pointer items-center gap-1.5 rounded-md px-2 text-[12.5px] text-foreground-muted hover:bg-surface-raised hover:text-foreground ${phone ? 'h-11 w-full text-sm' : 'h-7'}`}
        >
          <Icon name="plus" size={13} />
          <span>Add a filter</span>
        </button>
      </div>
    </div>
  );
}

/** A filter's values as its words read them: `1 and 10`, `mb, mww`. */
const spoken = (filter: FilterFacts) => (filter.op === 'between' ? filter.values.join(' and ') : filter.values.join(', '));

function FilterRow({ filter, column, phone, ring }: { filter: FilterFacts; column: ColumnFacts | undefined; phone: boolean; ring: boolean }) {
  if (!column) return null;
  const values = spoken(filter);
  // A group's rows compare a period of the column: `launch_date (year)`.
  const name = filter.period ? `${column.drawn} (${filter.period})` : column.drawn;
  return (
    <li className={`flex items-center gap-2 pr-0.5 pl-1.5 ${phone ? 'h-11' : 'h-8'}`}>
      {/* The filter that asked, while its build is drawn: the ring in its
          badge's place (the chips' wait, a). */}
      {ring && filter.waiting ? <Ring size={13} /> : <Badge kind={column.type} />}
      <span className="min-w-0 flex-1 truncate text-[12.5px]" title={`${name} ${filter.words}${values ? ` ${values}` : ''}`}>
        <span className="text-foreground">{name}</span> <span className="text-foreground-subtle">{filter.words}</span>
        {values && <span className="font-mono text-xs text-foreground"> {values}</span>}
      </span>
      {ring && filter.waiting && <span className="shrink-0 text-[11.5px] whitespace-nowrap text-foreground-subtle">filtering…</span>}
      <button
        type="button"
        aria-label={`${filter.waiting ? 'Stop the filter' : 'Remove the filter'}: ${name} ${filter.words}${values ? ` ${values}` : ''}`}
        // While its rows build, × stops this filter alone, the others
        // asked with it built again on their own; at rest it removes it.
        onClick={() => (filter.waiting ? stopFilter(filter.line) : act(filter.remove))}
        className={`flex shrink-0 cursor-pointer items-center justify-center rounded-[5px] text-foreground-subtle hover:bg-surface-raised hover:text-foreground ${phone ? 'size-9' : 'size-6'}`}
      >
        <Icon name="x" size={12} />
      </button>
    </li>
  );
}

/** An item of an editor's select: `detail` said beside it (a period's
 *  range), `separate` drawn after a line (a period's cycles). */
export interface ChoiceItem<T> {
  value: T;
  label: string;
  badge?: ColumnFacts['type'];
  detail?: string;
  separate?: boolean;
}

/** A select of the editors: a column (its badge and name), an operator, a
 *  direction, a key's period, a value's function; `big` a finger's
 *  height (a phone's sheet), `empty` what it reads with nothing chosen. */
export function Choice<T extends string | number>({
  label,
  value,
  items,
  onChange,
  width,
  disabled,
  big,
  empty,
  triggerRef,
}: {
  label: string;
  value: T | null;
  items: ChoiceItem<T>[];
  onChange: (value: T) => void;
  width?: number;
  disabled?: boolean;
  big?: boolean;
  empty?: string;
  triggerRef?: (element: HTMLButtonElement | null) => void;
}) {
  const shown = items.find((item) => item.value === value);
  return (
    <Select.Root value={value} onValueChange={(next) => next !== null && onChange(next as T)} disabled={disabled}>
      <Select.Trigger
        ref={triggerRef}
        aria-label={label}
        style={width ? { width } : undefined}
        className={`flex cursor-pointer items-center gap-1.5 rounded-md border border-border-strong bg-surface-raised pr-1.5 pl-2 whitespace-nowrap text-foreground outline-none focus-visible:border-accent data-[disabled]:cursor-default data-[disabled]:opacity-60 ${big ? 'h-10 text-sm' : 'h-7 text-[12.5px]'} ${width ? 'shrink-0' : 'min-w-0 flex-1'}`}
      >
        {shown?.badge && <Badge kind={shown.badge} />}
        <span className={`min-w-0 flex-1 truncate text-left ${shown ? '' : 'text-foreground-subtle'}`}>{shown?.label ?? empty ?? ''}</span>
        <Icon name="chevd" size={11} className="text-foreground-muted" />
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner side="bottom" align="start" sideOffset={4} alignItemWithTrigger={false} collisionPadding={8} className="z-40 outline-none">
          <Select.Popup className="max-w-[min(360px,var(--available-width))] max-h-[min(320px,var(--available-height))] min-w-[var(--anchor-width)] overflow-y-auto rounded-[10px] border border-border-strong bg-surface p-1 shadow-[0_16px_40px_var(--shadow)] outline-none select-none">
            <Select.List>
              {items.map((item) => (
                <Fragment key={item.value}>
                  {item.separate && <Select.Separator className="mx-1 my-[5px] h-px bg-border" />}
                  <Select.Item
                    value={item.value}
                    className={`flex cursor-pointer items-center gap-2 rounded-md px-2 text-foreground outline-none data-[highlighted]:bg-surface-active data-[selected]:text-accent ${big ? 'h-11 text-sm' : 'h-7 text-[12.5px]'}`}
                  >
                    {item.badge && <Badge kind={item.badge} />}
                    <Select.ItemText className="min-w-0 truncate" title={item.label}>
                      {item.label}
                    </Select.ItemText>
                    {item.detail && <span className="ml-auto pl-4 text-[11.5px] whitespace-nowrap text-foreground-subtle">{item.detail}</span>}
                  </Select.Item>
                </Fragment>
              ))}
            </Select.List>
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}

/** The crate's completion of `line`, its caret at the end; null before
 *  the app. */
export const completion = (line: string): Completion | null => appNow()?.complete(line, line.length) ?? null;

/** The column an editor starts on: the table's active cell's, else the
 *  first one shown. */
export function startColumn(state: FrameState): ColumnFacts | undefined {
  const shown = state.columns.filter((column) => !column.hidden);
  return shown.find((column) => column.index === state.active?.column) ?? shown[0];
}

const columnItems = (columns: ColumnFacts[]) => columns.map((column) => ({ value: column.index, label: column.drawn, badge: column.type }));

/** The editors' foot: the command as the bar reads it, and its buttons. */
function Foot({ line, children }: { line: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-2 border-t border-border bg-background py-2 pr-2 pl-3">
      <span data-line className="min-w-0 truncate font-mono text-[11.5px] text-foreground-muted" title={line}>
        {line}
      </span>
      <div className="flex shrink-0 items-center gap-1.5">{children}</div>
    </div>
  );
}

export const QUIET = 'h-[26px] cursor-pointer rounded-md px-2.5 text-[12.5px] text-foreground-muted hover:bg-surface-raised hover:text-foreground';

/** The operator a column's editor starts on, by its type, as Filter 1
 *  to 3 draw them: a number's `is at least`, text's `is any of`, a time's
 *  `is between`; a nested column's `contains` (Nested 10), since its text
 *  holds the commas a typed list is split at. */
const FIRST_OP: Record<ColumnFacts['type'], string> = { number: '>=', text: 'in', time: 'between', boolean: '=', nested: 'contains' };

/** A date `days` ago (0: today), as ISO writes it, in the page's zone. */
function isoDay(days: number, from = new Date()): string {
  const day = new Date(from.getFullYear(), from.getMonth(), from.getDate() - days);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

/** The bars' color, by the column's type, as the column list's. */
const BAR: Record<ColumnType, string> = {
  number: 'bg-type-number',
  time: 'bg-type-time',
  text: 'bg-type-text',
  boolean: 'bg-type-boolean',
  nested: 'bg-foreground-muted',
};

/** Filter 1's and 3's histogram under the fields: the profile's bars, those
 *  the filter keeps in the accent as the value changes (`keeps`, the
 *  crate's `App.filter_bins`; none marked until a value is one), the range
 *  under them with the line between its ends. Until bars are read, the
 *  column list's placeholders. */
function PreviewBars({ profile, type, keeps }: { profile: PanelProfile | undefined; type: ColumnType; keeps: Uint8Array | null }) {
  const bins = profile?.bins ?? null;
  const most = bins ? Math.max(1, ...bins) : 1;
  const range = profile?.previewRange;
  return (
    <div data-preview="bars" className="flex flex-col gap-1">
      <div aria-hidden="true" data-bars={bins ? (keeps ? 'marked' : profile?.sampled ? 'sampled' : 'exact') : 'waiting'} className="flex h-10 items-end gap-[2px]">
        {(bins ?? Array.from({ length: 20 }, () => -1)).map((count, i) => {
          if (count < 0) return <span key={i} className="h-2.5 flex-1 rounded-[1px] bg-border-strong" />;
          if (count === 0) return <span key={i} className="h-px flex-1 bg-border" />;
          const kept = keeps ? keeps[i] === 1 : null;
          const height = Math.max(2, Math.round((count / most) * 40));
          return (
            <span
              key={i}
              data-kept={kept === null ? undefined : kept}
              style={{ height, opacity: kept === null ? (profile?.sampled ? 0.32 : 0.7) : kept ? 0.9 : 0.35 }}
              className={`flex-1 rounded-[1px] ${kept ? 'bg-accent' : BAR[type]}`}
            />
          );
        })}
      </div>
      <div className="flex justify-between gap-2 text-[10.5px] text-foreground-subtle tabular-nums">
        <span className="shrink-0">{range?.[0] ?? ''}</span>
        <span data-preview-line className={`min-w-0 text-center ${profile?.error ? 'text-error' : ''}`}>
          {profile?.previewLine ?? ''}
        </span>
        <span className="shrink-0">{range?.[1] ?? ''}</span>
      </div>
    </div>
  );
}

/** How many values Filter 2's checklist shows unsearched, as it draws them. */
const CHECKLIST_SHOWN = 6;

/** Filter 2's checklist: a text column's values with their bars and counts,
 *  the search in the field's place narrowing them, the values checked
 *  always among them; a value checked writes `in`'s list, or `not in`'s. */
function Checklist({ values, checked, query, onToggle, phone }: { values: NonNullable<PanelProfile['values']>; checked: string[]; query: string; onToggle: (value: string) => void; phone: boolean }) {
  const needle = query.trim().toLowerCase();
  const matching = needle ? values.filter((value) => value.value.toLowerCase().includes(needle)) : values;
  const cut = matching.slice(0, CHECKLIST_SHOWN);
  const shown = [...cut, ...values.filter((value) => checked.includes(value.value) && !cut.includes(value))];
  const most = Math.max(1, ...values.map((value) => value.count));
  const said =
    shown.length === values.length
      ? values.length === 1
        ? 'its one value'
        : `all ${values.length.toLocaleString('en-US')} values`
      : `${shown.length.toLocaleString('en-US')} of ${values.length.toLocaleString('en-US')} values shown`;
  return (
    <div data-preview="values" className="flex flex-col">
      {shown.map((value) => {
        const on = checked.includes(value.value);
        return (
          <label key={value.value} className={`flex cursor-pointer items-center gap-2 px-0.5 ${phone ? 'h-11' : 'h-7'}`}>
            <input type="checkbox" checked={on} onChange={() => onToggle(value.value)} className="m-0 size-3.5 shrink-0 cursor-pointer accent-[var(--accent-fill)]" />
            <span title={value.shown} className="w-[108px] shrink-0 overflow-hidden text-[12.5px] text-ellipsis whitespace-pre text-foreground">
              {value.shown}
            </span>
            <span aria-hidden="true" className="flex h-1.5 min-w-0 flex-1">
              <span style={{ width: `${Math.max(1, (value.count / most) * 100)}%`, opacity: on ? 0.8 : 0.35 }} className="h-1.5 rounded-[2px] bg-type-text" />
            </span>
            <span className="w-[60px] shrink-0 text-right text-[11.5px] text-foreground-subtle tabular-nums">{value.words}</span>
          </label>
        );
      })}
      {shown.length === 0 && <span className="px-0.5 py-1.5 text-[11.5px] text-foreground-subtle">No value holds &ldquo;{query.trim()}&rdquo;.</span>}
      <span data-preview-line className="px-0.5 pt-1 text-[11px] text-foreground-subtle">
        {said} · counts from the profile of the rows in view
      </span>
    </div>
  );
}

/** The filter editor, as Filter 1 to 3 draw it (`docs/DECISIONS.md`,
 *  "Scope", 2026-11-26 and 2026-11-27): "Keep rows where", a column, an
 *  operator in words, its value or values (a span's From and To, a time's
 *  shortcuts), the preview, the command at its foot, Cancel and Apply. The
 *  operators and their words are the crate's completion's after the
 *  column; the command is the crate's (`App.filter_line`), and so is what's
 *  wrong with it, read as the bar would read it (`Completion.preview`). The
 *  preview is the column's profile, asked for while the editor is on it
 *  (`askProfileFor`) and read again by nothing typed: a number's or a
 *  time's bars, those the filter keeps marked (`App.filter_bins`), and a
 *  text column's `is any of` or `is none of` a checklist of its values once every row in
 *  view is read and it has few (`PanelProfile.values`), else a typed
 *  list. */
function FilterEditor({ state, column: asked, phone }: { state: FrameState; column: number | null; phone: boolean }) {
  const done = useDone();
  const close = useContext(Close);
  const [index, setIndex] = useState(() => asked ?? startColumn(state)?.index ?? 0);
  const column = state.columns.find((column) => column.index === index);
  const [op, setOp] = useState(() => (column ? FIRST_OP[column.type] : '='));
  const [values, setValues] = useState<string[]>(['', '']);
  const [checked, setChecked] = useState<string[]>([]);
  const [query, setQuery] = useState('');
  const first = useRef<HTMLInputElement>(null);
  // The preview's profile, read while the editor is on its column; a
  // boolean has none, nor has a nested column (its lengths or keys show
  // nothing of what a filter keeps), so neither is read.
  const asker = useId();
  const asking = column && column.type !== 'boolean' && column.type !== 'nested' ? column.name : null;
  useEffect(() => {
    askProfileFor(asker, asking);
    return () => askProfileFor(asker, null);
  }, [asker, asking]);
  const profile = column && state.profiles.find((profile) => profile.column === column.name);
  const listed = column?.type === 'text' && (op === 'in' || op === 'not in') ? (profile?.values ?? null) : null;
  const typedList = values[0]!.split(',').map((value) => value.trim()).filter((value) => value !== '');
  // The checklist replaces the typed list once the values are known, if
  // what's typed is all among them (else the typed list stays as typed).
  // Decided when the values come or go, or the column or the operator
  // changes, never by a key: a value typed whole doesn't swap the field
  // being typed in. What's checked outlives an operator's change; what's
  // typed, all among the values, is checked.
  const [listing, setListing] = useState(false);
  const focusSearch = useRef(false);
  useEffect(() => {
    const fits = listed !== null && typedList.every((value) => listed.some((item) => item.value === value));
    if (fits && typedList.length) setChecked(typedList);
    // Focus in the typed field moves to the search that takes its place.
    if (fits) focusSearch.current = first.current !== null && document.activeElement === first.current;
    setListing(fits);
  }, [index, op, listed !== null]);
  const checklist = listing && listed !== null;
  useEffect(() => {
    if (checklist && focusSearch.current) first.current?.focus();
    focusSearch.current = false;
  }, [checklist]);
  if (!column) return null;
  const ops = (completion(`filter ${column.typed} `)?.items ?? []).map((item) => ({ value: item.text, label: item.detail }));
  const arity = op === 'is null' || op === 'not null' ? 0 : op === 'between' ? 2 : op === 'in' || op === 'not in' ? -1 : 1;
  // Nothing typed is no value: the foot reads `filter mass_kg >=`, and
  // the plan refuses it, where `""` would be a value.
  const given =
    arity === 0
      ? []
      : arity === 2
        ? values[0] === '' && values[1] === ''
          ? []
          : values.slice(0, 2)
        : arity === -1
          ? checklist
            ? listed.filter((item) => checked.includes(item.value)).map((item) => item.value)
            : typedList
          : values[0] === ''
            ? []
            : [values[0]!];
  const line = appNow()?.filter_line(column.index, op, given) ?? '';
  const preview = line ? completion(line)?.preview : undefined;
  const ready = preview?.kind === 'command';
  // A fault once something's typed: a value not begun waits.
  const typed = arity === 0 || given.some((value) => value !== '');
  const fault = !ready && typed && preview?.text ? preview.text : null;
  const apply = () => {
    if (!ready) return;
    act(line);
    done();
  };
  const pick = (next: number) => {
    const to = state.columns.find((column) => column.index === next);
    if (!to) return;
    setIndex(next);
    // Another type starts on its own first operator, as its board draws it.
    // and with its fields empty: a number typed isn't a value of text.
    if (to.type !== column.type) {
      setOp(FIRST_OP[to.type]);
      setValues(['', '']);
    }
    setChecked([]);
    setQuery('');
  };
  const toggle = (value: string) => setChecked((now) => (now.includes(value) ? now.filter((item) => item !== value) : [...now, value]));
  const keeps = column.type === 'number' || column.type === 'time' ? (appNow()?.filter_bins(column.index, op, given) ?? null) : null;
  const field = (at: number, label: string, placeholder: string) => (
    <label className="flex h-7 min-w-0 flex-1 items-center rounded-md border border-border-strong bg-background px-2 focus-within:border-accent">
      <input
        ref={at === 0 ? first : undefined}
        type="text"
        aria-label={label}
        placeholder={placeholder}
        value={values[at]}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => setValues((now) => now.map((value, i) => (i === at ? event.target.value : value)))}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
            event.preventDefault();
            apply();
          }
        }}
        className="w-full min-w-0 border-0 bg-transparent font-mono text-[12.5px] text-foreground outline-none placeholder:font-sans placeholder:text-foreground-subtle"
      />
    </label>
  );
  const shortcut = (label: string, from: string) => (
    <button
      type="button"
      onClick={() => setValues([from, isoDay(0)])}
      className="h-6 cursor-pointer rounded-[5px] border border-border-strong px-2 text-[11.5px] whitespace-nowrap text-foreground-muted hover:bg-surface-raised hover:text-foreground"
    >
      {label}
    </button>
  );
  return (
    <div role="group" aria-label="Filter" className={phone ? 'w-full' : 'w-[372px]'}>
      <div className="flex flex-col gap-2.5 p-3">
        <div className="flex items-center gap-2">
          <span className="text-[12.5px] font-medium whitespace-nowrap text-foreground">Keep rows where</span>
          <Choice label="Column" value={column.index} items={columnItems(state.columns)} onChange={pick} />
        </div>
        <div className="flex gap-1.5">
          <Choice label="Operator" value={op} items={ops} onChange={setOp} width={150} />
          {arity === 1 && field(0, 'The value', '')}
          {arity === -1 && !checklist && field(0, 'The values', 'Values, between commas')}
          {arity === -1 && checklist && (
            <label className="flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-md border border-border-strong bg-background px-2 focus-within:border-accent">
              <Icon name="search" size={12} className="shrink-0 text-foreground-subtle" />
              <input
                ref={first}
                type="text"
                aria-label="Search the values"
                value={query}
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => setQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                    event.preventDefault();
                    apply();
                  }
                }}
                className="w-full min-w-0 border-0 bg-transparent text-[12.5px] text-foreground outline-none"
              />
            </label>
          )}
        </div>
        {arity === 2 && (
          <div className="flex items-center gap-1.5">
            {field(0, 'From', column.type === 'time' ? 'YYYY-MM-DD' : '')}
            <span className="text-xs text-foreground-subtle">and</span>
            {field(1, 'To', column.type === 'time' ? 'YYYY-MM-DD' : '')}
          </div>
        )}
        {arity === 2 && column.type === 'time' && (
          <div className="flex gap-1.5">
            {shortcut('Last 7 days', isoDay(7))}
            {shortcut('Last 30 days', isoDay(30))}
            {shortcut('This year', `${new Date().getFullYear()}-01-01`)}
          </div>
        )}
        {checklist && <Checklist values={listed} checked={checked} query={query} onToggle={toggle} phone={phone} />}
        {arity === -1 && !checklist && column.type === 'text' && profile?.reading && (
          <span data-preview-line className="-mt-1 text-[11px] text-foreground-subtle">
            {profile.previewLine}
          </span>
        )}
        {(column.type === 'number' || column.type === 'time') && <PreviewBars profile={profile} type={column.type} keeps={keeps} />}
        {column.type === 'nested' && arity !== 0 && (
          // What it's matched against, as the file's kind writes it.
          <span data-matched-as className="text-[11.5px] leading-4 text-pretty text-foreground-subtle">
            Matched as the text its cells show, like <span className="font-mono text-foreground-muted">{column.dataType === 'JSON' ? '{"role":"user"}' : "{'role': user}"}</span>.
          </span>
        )}
        {fault && (
          <span role="status" className="text-[11.5px] leading-4 text-error">
            {fault}
          </span>
        )}
      </div>
      <Foot line={line}>
        <button type="button" onClick={() => close(false)} className={QUIET}>
          Cancel
        </button>
        <button
          type="button"
          aria-disabled={!ready}
          onClick={apply}
          className="h-[26px] cursor-pointer rounded-md bg-accent-fill px-2.5 text-[12.5px] font-semibold text-accent-on aria-disabled:cursor-default aria-disabled:opacity-50"
        >
          Apply
        </button>
      </Foot>
    </div>
  );
}

/** The sort editor, as Columns 3 draws it: "Sort by", a column, its two
 *  directions in its type's words, the line under them, the command at
 *  its foot, and Remove the sort. A direction pressed sorts at once; a
 *  column picked with a sort in effect sorts by it, its type's first
 *  direction (the header's cycle), and without one waits for a direction.
 *  A file that can't be sorted says why. A column with no sort of its own
 *  (a nested one) isn't listed; where every column is one, it says why. */
function SortEditor({ state, phone }: { state: FrameState; phone: boolean }) {
  const done = useDone();
  const sort = state.tools.sort;
  const sortable = state.columns.filter((column) => column.unsortable === null);
  const [picked, setPicked] = useState(() => sort?.column ?? (startColumn({ ...state, columns: sortable }) ?? sortable[0] ?? startColumn(state))?.index ?? 0);
  // The sort moved under it (a header's arrow, the bar): the editor follows.
  useEffect(() => {
    if (sort) setPicked(sort.column);
  }, [sort?.column]);
  const column = state.columns.find((column) => column.index === picked);
  if (!column) return null;
  // Its directions alone: a column named `tags count` completes after `tags`.
  const directions = (completion(`sort ${column.typed} `)?.items ?? [])
    .filter((item) => item.text === 'asc' || item.text === 'desc')
    .map((item) => ({ value: item.text as 'asc' | 'desc', words: item.detail }))
    .sort((a, b) => (a.value === 'asc' ? -1 : b.value === 'asc' ? 1 : 0));
  const current = sort?.column === column.index ? sort.direction : null;
  const line = current ? `sort ${column.typed} ${current}` : `sort ${column.typed}`;
  const unsortable = state.tools.unsortable ?? column.unsortable;
  return (
    <div role="group" aria-label="Sort" className={phone ? 'w-full' : 'w-[300px]'}>
      <div className="flex flex-col gap-2.5 p-3">
        <div className="flex items-center gap-2">
          <span className="text-[12.5px] font-medium whitespace-nowrap text-foreground">Sort by</span>
          <Choice
            label="Column"
            value={column.index}
            items={columnItems(sortable.length > 0 ? sortable : state.columns)}
            disabled={!!unsortable}
            onChange={(next) => {
              setPicked(next);
              const to = state.columns.find((column) => column.index === next);
              if (sort && to && next !== sort.column) act(`sort ${to.typed}`);
            }}
          />
        </div>
        {unsortable ? (
          <span className="text-[11.5px] leading-4 text-foreground-muted">{unsortable}</span>
        ) : (
          <>
            <div role="radiogroup" aria-label="Direction" className="flex gap-0.5 rounded-[7px] border border-border bg-background p-0.5">
              {directions.map((direction) => (
                <button
                  key={direction.value}
                  type="button"
                  role="radio"
                  aria-checked={current === direction.value}
                  onClick={() => current !== direction.value && act(`sort ${column.typed} ${direction.value}`)}
                  className={`h-[26px] flex-1 cursor-pointer rounded-[5px] text-[12.5px] ${current === direction.value ? 'bg-surface-active font-medium text-foreground' : 'text-foreground-muted hover:text-foreground'}`}
                >
                  {direction.words.charAt(0).toUpperCase() + direction.words.slice(1)}
                </button>
              ))}
            </div>
            <span className="text-[11.5px] leading-4 text-foreground-subtle">One column at a time. A header&rsquo;s arrow does the same.</span>
          </>
        )}
      </div>
      <Foot line={line}>
        <button
          type="button"
          aria-disabled={!sort}
          onClick={() => {
            if (!sort) return;
            act('clear sort');
            done();
          }}
          className={`${QUIET} aria-disabled:cursor-default aria-disabled:opacity-50`}
        >
          Remove the sort
        </button>
      </Foot>
    </div>
  );
}

/** At a phone: the open control's sheet from the bottom, over a scrim. */
function Sheet({ current, state }: { current: Open & { seq: number }; state: FrameState }) {
  const [shown, setShown] = useState(true);
  const acted = useRef(false);
  const label = { filters: 'Filters', filter: 'Filter', sort: 'Sort', columns: 'Columns', values: 'The pivot' }[current.kind];
  return (
    <Drawer.Root open={shown} onOpenChange={setShown} onOpenChangeComplete={(now) => now || (getOpen()?.seq === current.seq && setOpen(null))}>
      <Drawer.Portal>
        <Drawer.Backdrop className="fixed inset-0 z-[25] bg-[var(--scrim)] transition-opacity duration-200 data-[ending-style]:opacity-0 data-[starting-style]:opacity-0" />
        <Drawer.Viewport className="fixed inset-0 z-[26] flex items-end">
          <Drawer.Popup
            data-menu
            aria-label={label}
            finalFocus={() => (closedByFind ? false : acted.current ? canvasKeys() : true)}
            className="w-full overflow-hidden rounded-t-[14px] border-t border-border-strong bg-surface pb-[env(safe-area-inset-bottom)] shadow-[0_-12px_32px_var(--shadow)] outline-none select-none [transform:translateY(var(--drawer-swipe-movement-y))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] motion-reduce:transition-none"
          >
            <div aria-hidden="true" className="flex h-3.5 items-center justify-center">
              <span className="h-1 w-9 rounded-sm bg-border-strong" />
            </div>
            <Drawer.Content>
              <Close.Provider
                value={(byAction) => {
                  acted.current = byAction;
                  setShown(false);
                }}
              >
                <Inside current={current} state={state} phone />
              </Close.Provider>
            </Drawer.Content>
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}

/** At a phone, a control's icon and its count (Option 3 at a phone),
 *  outlined with nothing applied (Toolbar 0 at a phone). */
function IconControl({ control }: { control: Control }) {
  return (
    <button
      type="button"
      data-tool={control.kind}
      aria-label={control.aria}
      onClick={() => {
        if (control.kind === 'columns') {
          // The panels' sheet's Columns tab is the phone's list.
          setSheetTab('columns');
          setLogOpen(true);
        } else setOpen(opens(control));
      }}
      className={`${CHIP} h-[26px] px-2 tabular-nums ${control.on ? ON : OFF}`}
    >
      <ControlIcon control={control} />
      {control.short && <span>{control.short}</span>}
    </button>
  );
}

/**
 * How far the toolbar has given way to keep its count whole (the chips'
 * wait, b: `docs/DECISIONS.md`, "Scope", 2026-12-01), each step only when
 * the one before still doesn't fit:
 *
 * 1. the sort's note after the count ("shown as they were…") goes;
 * 2. the Filter and Sort controls take their icon form (find's);
 * 3. the values' chip is cut with an ellipsis, down to its least;
 * 4. "from All rows, 1 filter" goes.
 *
 * The count and Find never clip: they sit outside the box that does.
 */
const FIT_STEPS = 4;

/** The fit's step for what the toolbar holds now (`key`, its words),
 *  measured before it paints: the clipping box (`clip`) overflows, so
 *  the next step is taken, and the row's width that step needed is kept
 *  (`needs`), so the row widening past it steps back. Another `key`
 *  starts again from the first. */
function useFit(row: RefObject<HTMLElement | null>, clip: RefObject<HTMLElement | null>, key: string, on: boolean): number {
  const [fit, setFit] = useState<{ key: string; step: number; needs: number[] }>({ key, step: 0, needs: [] });
  const now = fit.key === key ? fit : { key, step: 0, needs: [] };
  if (now !== fit) setFit(now);
  useLayoutEffect(() => {
    const box = clip.current;
    const whole = row.current;
    if (!on || !box || !whole || now.step >= FIT_STEPS) return;
    const over = box.scrollWidth - box.clientWidth;
    if (over > 1) setFit({ key, step: now.step + 1, needs: [...now.needs.slice(0, now.step), whole.clientWidth + over] });
  });
  useEffect(() => {
    const whole = row.current;
    if (!on || !whole) return;
    // Narrower: the next step, if it overflows now; wider: the step
    // before, once the row holds what that one needed.
    const watch = new ResizeObserver(() =>
      setFit((last) => {
        const box = clip.current;
        const over = box ? box.scrollWidth - box.clientWidth : 0;
        if (over > 1 && last.step < FIT_STEPS) return { ...last, step: last.step + 1, needs: [...last.needs.slice(0, last.step), whole.clientWidth + over] };
        let step = last.step;
        for (let need = last.needs[step - 1]; step > 0 && need !== undefined && whole.clientWidth >= need; need = last.needs[step - 1]) step--;
        return step === last.step ? last : { ...last, step };
      }),
    );
    watch.observe(whole);
    return () => watch.disconnect();
  }, [on]);
  return on ? now.step : 0;
}

/** The toolbar, while a file is open. */
export function Toolbar({ state }: { state: FrameState }) {
  const phone = usePhone();
  const current = useOpen();
  const finding = useFind() !== null;
  // A file closed or replaced: what was open goes with it, find too.
  const opening = state.log.entries[0]?.id ?? null;
  useEffect(() => {
    setOpen(null);
    closeFind('none');
  }, [opening]);
  // Cmd/Ctrl+F with a popover or a sheet open: it closes, and find takes
  // focus.
  useEffect(() => subscribeFind(closeForFind), []);
  // Each chip's wait, drawn as a task is: past 0.4 s (Task 2).
  const rings = {
    // None while the view waits for DuckDB: nothing builds for it yet.
    filter: useShownAfter('filter', shownView(state), !state.tools.waiting && (state.tools.rebuilding || state.tools.filters.some((filter) => filter.waiting))),
    sort: useShownAfter('sort', shownView(state), !state.tools.waiting && !!state.tools.sort?.waiting),
  };
  const row = useRef<HTMLDivElement>(null);
  const clip = useRef<HTMLFieldSetElement>(null);
  // A chip that held the focus when the `fieldset` is disabled loses it to
  // the body (or keeps it disabled, as Firefox may), where no key reaches
  // the table: the table takes it. Whether one held it is read as the
  // render that disables them starts, before the commit moves the focus.
  const held = useRef(false);
  const waiting = state.tools.waiting;
  const was = useRef(waiting);
  if (was.current !== waiting) {
    was.current = waiting;
    held.current = waiting && typeof document !== 'undefined' && !!clip.current?.contains(document.activeElement);
  }
  useEffect(() => {
    if (!waiting || !held.current) return;
    held.current = false;
    const at = document.activeElement;
    if (!at || at === document.body || clip.current?.contains(at)) canvasKeys()?.focus({ preventScroll: true });
  }, [waiting]);
  const grouped = state.tools.grouped;
  // A grouped view's columns are its own few: no Columns control.
  const all = controls(state, rings).filter((control) => !grouped || control.kind !== 'columns' || control.on);
  const fitKey = JSON.stringify([all.map((control) => control.label), grouped?.keys, grouped?.across, grouped?.values, grouped?.from, state.tools.shown, state.tools.counting, grouped?.reading, state.tools.failed, rings.sort, finding]);
  const step = useFit(row, clip, fitKey, !phone && !!state.file);
  // Its row kept while another file opens in the last one's place.
  if (state.coming !== null) return <div data-coming-tools aria-hidden="true" className="h-[41px] border-b border-border bg-background [grid-area:tools]" />;
  if (!state.file) return null;
  // The sort's note, while its copy builds (Task 2), at a wide page.
  const note = rings.sort && !phone && step < 1;
  const compact = finding || step >= 2;
  return (
    <div className="flex flex-col border-b border-border bg-background [grid-area:tools]">
      <div ref={row} id="toolbar" role="toolbar" aria-label="The view" className="flex h-10 items-center justify-between gap-2 pr-2 pl-2.5">
        <div className="flex min-w-0 items-center gap-1.5">
          {/* What gives way (`useFit`); the count after it never clips.
              Disabled while DuckDB is down and the view's rows aren't back:
              it takes no step ("When DuckDB runs out" 4). */}
          <fieldset ref={clip} data-clip disabled={state.tools.waiting} aria-label={state.tools.waiting ? "The view's controls, until its rows are back" : undefined} className={`m-0 flex min-w-0 items-center gap-1.5 overflow-hidden border-0 p-0 ${state.tools.waiting ? 'opacity-50 [&_*]:cursor-default' : ''}`}>
            {grouped && !finding && <GroupChips grouped={grouped} phone={phone} cut={step >= 3} />}
            {phone
              ? all.map((control) => <IconControl key={control.kind} control={control} />)
              : all.map((control) => <Chip key={control.kind} control={control} state={state} compact={compact} />)}
            {grouped && !phone && !finding && step < 4 && <GroupFrom grouped={grouped} />}
          </fieldset>
          {grouped ? <GroupCount state={state} grouped={grouped} note={note} /> : <RowCount state={state} phone={phone} note={note} />}
        </div>
        <div className="flex shrink-0 items-center">
          {grouped?.showAll && !(finding && !phone) && <ShowAll grouped={grouped} phone={phone} />}
          {finding ? !phone && <FindBar state={state} grow={false} /> : <FindButton />}
        </div>
        {phone && current && current.kind !== 'columns' && <Sheet key={current.seq} current={current} state={state} />}
      </div>
      {/* At a phone, find's own row: the first is unchanged. */}
      {finding && phone && (
        <div className="flex h-9 items-center pr-1.5 pb-2 pl-2.5">
          <FindBar state={state} grow />
        </div>
      )}
    </div>
  );
}
