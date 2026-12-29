/**
 * The views list, as the design canvas's Views page draws it and the
 * owner's review left it (Review 1 to 7 and 16), drawn from the frame's
 * `views` (each view's name, its number, its kind, its line, its rows, and
 * its size, every word the app's: `crate/src/views.rs`):
 *
 * - **In the left panel,** above the column list: its head ("Views", the
 *   count, the info button's note, and the list's own menu, Close all,
 *   which asks once), then a row a view (its kind's icon, its name, a
 *   duplicate's number never cut, its size where DuckDB built something for
 *   it, and one menu: Rename, Duplicate, Move up, Move down, Close), then
 *   its foot: "New view" and DuckDB's memory, which opens the Engine tab.
 *   A row is dragged by its name (Views 10): by a pointer once it moves, by
 *   a finger once held still, a line showing where it lands, Escape putting
 *   it back; Move up and Move down stay the keyboard's way.
 *   A row's × is only ever Stop, while its view is read. All rows has no
 *   menu: it's fixed, and first. No cap is shown: memory is the limit, and
 *   the ceiling of 100 is said only when it's reached, in the notice.
 * - **In the top bar** after the file's name: the current view's name, and
 *   with the panel closed a button opening the same list as a dropdown, each
 *   row with its line, over the same foot; at a phone the button in the
 *   file's place, its dropdown headed by the file's facts.
 * - **New view's menu:** headed "From" and the view a new one reads; "Group
 *   or pivot…" opens the group editor (`group.tsx`), "Find duplicates…" its
 *   duplicates form, "Duplicate", and under a rule "New view of all rows",
 *   which reads the file (`docs/DECISIONS.md`, "Scope", 2026-11-29).
 *
 * What a view shows and every refusal (the ceiling, an empty name) are the
 * app's, said in the notice. Drawn only with a file, after React: its
 * controls run by `onClick`.
 */

import { Menu } from '@base-ui/react/menu';
import { Popover } from '@base-ui/react/popover';
import { Switch } from '@base-ui/react/switch';
import { type KeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject, useEffect, useId, useRef, useState } from 'react';
import { canvasKeys, keepViews, openEngine, stopTask, viewCalls } from './core.ts';
import { openGroupEditor } from './group.tsx';
import { Icon, kindIcon, type IconName } from './icons.tsx';
import type { FrameState, KeepView, ViewFacts } from './state.ts';
import { CLOSING_STOPS, STOP_IT, useWritingViews } from './stop-ask.ts';
import { Ring, useBuildingViews, useReadingViews } from './tasks.tsx';

/** The most characters a name has (`views::NAME_MOST`). */
const NAME_MOST = 40;

/** A name, its base cut with an ellipsis where it's narrow and its number
 *  kept whole after it. */
function ViewName({ view, className }: { view: ViewFacts; className?: string }) {
  const number = view.number === null ? '' : String(view.number);
  const base = number ? view.name.slice(0, view.name.length - number.length - 1) : view.name;
  return (
    <span className={`flex min-w-0 flex-1 gap-1 ${className ?? ''}`}>
      <span className="min-w-0 truncate">{base}</span>
      {number && <span className="shrink-0">{number}</span>}
    </span>
  );
}

/** After a Close, the row that takes focus once the close is drawn, in the
 *  list it was pressed in (both may be mounted: the panel's hidden at a
 *  phone): the current view's, which is `to` once `closing` is gone. */
let focusAsk: { to: number; closing: number; wide: boolean } | null = null;

/** Where closing `view` lands, as the app's `Views::close` goes: a shown
 *  view back to the one it came from while that's open, else the one
 *  before it; any other, the shown view stays. */
function landing(view: ViewFacts, views: ViewFacts[]): number {
  if (!view.current) return views.find((other) => other.current)?.id ?? 0;
  if (view.from !== null) return view.from;
  const at = views.findIndex((other) => other.id === view.id);
  return views[at - 1]?.id ?? 0;
}

/** The field a name is edited in, in its row (Views 4). */
function RenameField({ view, done }: { view: ViewFacts; done: (renamed: boolean) => void }) {
  const [text, setText] = useState(view.name);
  const input = useRef<HTMLInputElement>(null);
  const ended = useRef(false);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  const end = (rename: boolean) => {
    if (ended.current) return;
    ended.current = true;
    const name = text.trim();
    const renamed = rename && name !== '' && name !== view.name;
    if (renamed) viewCalls.rename(view.id, name);
    done(renamed);
  };
  return (
    <label className="flex h-6 min-w-0 flex-1 items-center gap-1.5 rounded-[5px] border border-accent bg-background px-1.5">
      <input
        ref={input}
        type="text"
        aria-label={`Rename ${view.name}`}
        value={text}
        spellCheck={false}
        autoComplete="off"
        // The app's limit counts characters, not UTF-16 units as
        // `maxLength` does: an emoji is one.
        onChange={(event) => setText([...event.target.value].slice(0, NAME_MOST).join(''))}
        onBlur={() => end(true)}
        onKeyDown={(event: KeyboardEvent<HTMLInputElement>) => {
          if (event.key !== 'Enter' && event.key !== 'Escape') return;
          // The panel's Escape (the table takes the keys) waits for the next.
          event.preventDefault();
          event.stopPropagation();
          end(event.key === 'Enter');
        }}
        className="min-w-0 flex-1 border-0 bg-transparent text-[12.5px] text-foreground outline-none"
      />
      <span className="shrink-0 text-[10.5px] text-foreground-subtle tabular-nums">
        {[...text].length}/{NAME_MOST}
      </span>
    </label>
  );
}

const ACTION = 'flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle outline-none hover:bg-surface-active hover:text-foreground focus-visible:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] data-[popup-open]:bg-surface-active data-[popup-open]:text-accent';
const MENU = 'min-w-[200px] rounded-[10px] border border-border-strong bg-surface p-[5px] shadow-[0_16px_40px_var(--shadow)] outline-none select-none transition-opacity duration-100 data-[ending-style]:opacity-0 motion-reduce:transition-none';
const MENU_ITEM = 'flex h-[30px] cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-[13px] text-foreground outline-none data-[disabled]:cursor-default data-[disabled]:text-foreground-subtle data-[highlighted]:bg-surface-active';
const MENU_RULE = 'mx-1 my-[5px] h-px bg-border';

/** A row's menu (Review 4): Rename, Duplicate, Move up and Move down, and
 *  Close. The one way to each, so a row's × only ever stops a view being
 *  read. All rows has none. `shown` while hidden-until-hover isn't wanted
 *  (the current row, the dropdown's rows). */
function RowMenu({ view, views, shown, wide, lands, rename, menuRef }: { view: ViewFacts; views: ViewFacts[]; shown: boolean; wide: boolean; lands: number; rename: () => void; menuRef: RefObject<HTMLButtonElement | null> }) {
  const at = views.findIndex((other) => other.id === view.id);
  // All rows stays first: the view under it has nowhere up to go.
  const first = at <= 1;
  const last = at === views.length - 1;
  // Rename's field takes focus itself, and a closed row has none to give
  // back: the others give it back to the row's button.
  const keeps = useRef(true);
  // Closing a view an export is being written of asks first, in the menu.
  const writing = useWritingViews().includes(view.id);
  const [asking, setAsking] = useState(false);
  // Its export ended meanwhile: nothing left to ask.
  useEffect(() => {
    if (!writing) setAsking(false);
  }, [writing]);
  const close = () => {
    keeps.current = false;
    focusAsk = { to: lands, closing: view.id, wide };
    viewCalls.close(view.id);
  };
  return (
    <Menu.Root
      onOpenChange={(open) => {
        if (!open) return;
        keeps.current = true;
        setAsking(false);
      }}
    >
      <Menu.Trigger
        ref={menuRef}
        data-view-menu
        aria-label={`Menu for ${view.name}`}
        title="Rename, duplicate, move, close"
        className={`${ACTION} ${shown ? '' : 'opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100 data-[popup-open]:opacity-100'}`}
      >
        <Icon name="more" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={4} collisionPadding={8} className="z-30 outline-none">
          <Menu.Popup data-row-menu finalFocus={() => keeps.current} className={`${MENU} w-[230px]`}>
            {asking ? (
              <>
                <p data-export-ask className="m-0 px-2.5 pt-1.5 pb-2 text-[12.5px] leading-[18px] text-foreground-muted">
                  {STOP_IT}
                </p>
                <Menu.Item className={MENU_ITEM} onClick={close}>
                  <Icon name="x" className="text-error" />
                  <span className="flex-1">Stop it and close</span>
                </Menu.Item>
                <Menu.Item className={MENU_ITEM}>
                  <span className="size-3.5" />
                  Keep writing
                </Menu.Item>
              </>
            ) : (
              <>
            <Menu.Item
              className={MENU_ITEM}
              onClick={() => {
                keeps.current = false;
                rename();
              }}
            >
              <Icon name="edit" className="text-foreground-muted" />
              Rename
            </Menu.Item>
            <Menu.Item className={MENU_ITEM} onClick={() => viewCalls.duplicate(view.id)}>
              <Icon name="copy" className="text-foreground-muted" />
              Duplicate
            </Menu.Item>
            <div role="separator" className={MENU_RULE} />
            <Menu.Item className={MENU_ITEM} disabled={first} onClick={() => viewCalls.move(view.id, true)}>
              <Icon name="up" className={first ? '' : 'text-foreground-muted'} />
              <span className="flex-1">Move up</span>
              {first && <span className="text-[11.5px]">the first view</span>}
            </Menu.Item>
            <Menu.Item className={MENU_ITEM} disabled={last} onClick={() => viewCalls.move(view.id, false)}>
              <Icon name="down" className={last ? '' : 'text-foreground-muted'} />
              <span className="flex-1">Move down</span>
              {last && <span className="text-[11.5px]">the last view</span>}
            </Menu.Item>
            <div role="separator" className={MENU_RULE} />
            <Menu.Item className={MENU_ITEM} closeOnClick={!writing} onClick={writing ? () => setAsking(true) : close}>
              <Icon name="x" className="text-foreground-muted" />
              Close
            </Menu.Item>
              </>
            )}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** A row's end: a view a task is reading has Stop alone (Task 4, "In a
 *  row": × is only ever Stop, which closes the view its task was making);
 *  any other, its menu; All rows, the menu's place kept empty, so the
 *  sizes line up down the list. */
function RowEnd({ view, views, shown, wide, lands, reading, rename, menuRef }: { view: ViewFacts; views: ViewFacts[]; shown: boolean; wide: boolean; lands: number; reading: number | null; rename: () => void; menuRef: RefObject<HTMLButtonElement | null> }) {
  if (view.fixed) return <span aria-hidden="true" className="size-[26px] shrink-0" />;
  if (reading !== null)
    return (
      <button
        type="button"
        aria-label={`Stop reading ${view.name}`}
        title="Stop"
        onClick={() => {
          focusAsk = { to: lands, closing: view.id, wide };
          stopTask(reading);
        }}
        className={ACTION}
      >
        <Icon name="x" />
      </button>
    );
  return <RowMenu view={view} views={views} shown={shown} wide={wide} lands={lands} rename={rename} menuRef={menuRef} />;
}

/** One row: in the panel a line of its own, in the dropdown with the
 *  view's line under its name. `reading` is the task making its rows, once
 *  it's drawn; `building`, a sort's copy or a filter's index drawn for it
 *  (a ring, its menu kept); `chosen` runs after a press on its name. */
function ViewRow({
  view,
  views,
  wide,
  lands,
  reading,
  building = false,
  chosen,
  drag,
}: {
  view: ViewFacts;
  views: ViewFacts[];
  wide: boolean;
  lands: number;
  reading: number | null;
  building?: boolean;
  chosen?: () => void;
  drag?: RowDrag;
}) {
  const [editing, setEditing] = useState(false);
  const nameRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  // A closed row is gone with its focus: the shown view's row in the same
  // list takes it once drawn, so the keys stay in the list. Any other
  // shown row drawn meanwhile (the app went elsewhere) drops the ask.
  useEffect(() => {
    if (!focusAsk || !view.current || focusAsk.wide !== wide || view.id === focusAsk.closing) return;
    if (view.id === focusAsk.to) nameRef.current?.focus({ preventScroll: true });
    focusAsk = null;
  });
  // A clock for a view not rebuilt since DuckDB stopped ("When DuckDB
  // runs out" 5), its size's place saying so.
  const icon = reading !== null || building ? <Ring /> : <Icon name={view.clock ? 'clock' : kindIcon(view)} className={view.current ? 'text-accent' : wide ? 'text-foreground-muted' : 'text-foreground-subtle'} />;
  const press = () => {
    viewCalls.show(view.id);
    chosen?.();
  };
  const size = view.size && !editing && (
    <span data-view-size className="shrink-0 text-[11.5px] text-foreground-subtle tabular-nums">
      {view.size}
    </span>
  );
  const end = !editing && <RowEnd view={view} views={views} shown={wide || view.current} wide={wide} lands={lands} reading={reading} menuRef={menuRef} rename={() => setEditing(true)} />;
  const field = editing && (
    <RenameField
      view={view}
      done={() => {
        setEditing(false);
        // Back on the row's menu, as Escape from any field goes back.
        requestAnimationFrame(() => menuRef.current?.focus({ preventScroll: true }));
      }}
    />
  );
  if (wide)
    return (
      <li data-view={view.id} className={`group/row flex items-start gap-2.5 rounded-md py-2 pr-1 pl-2.5 ${view.current ? 'bg-surface-active' : ''}`}>
        <span className="flex pt-0.5">{icon}</span>
        {editing ? (
          field
        ) : (
          <button ref={nameRef} type="button" aria-current={view.current || undefined} onClick={press} className="flex min-w-0 flex-1 cursor-pointer flex-col gap-0.5 rounded-sm text-left outline-none focus-visible:shadow-[0_0_0_1px_var(--accent)]">
            <span className="text-[13px] leading-[18px] font-medium [overflow-wrap:anywhere] text-foreground">{view.name}</span>
            <span data-view-line className={`text-xs leading-4 ${view.error ? 'text-error' : 'text-foreground-muted'}`}>
              {view.line}
            </span>
          </button>
        )}
        {size && <span className="flex h-[26px] items-center">{size}</span>}
        {end}
      </li>
    );
  return (
    <li
      data-view={view.id}
      data-dragged={drag?.dragged || undefined}
      onPointerDown={drag && !editing && !view.fixed ? (event) => drag.start(event, view.id) : undefined}
      className={`group/row flex h-7 items-center gap-2 pr-0.5 pl-3 [-webkit-touch-callout:none] hover:bg-surface-raised ${view.current ? 'bg-surface-raised' : ''} ${drag?.dragged ? 'opacity-35' : ''} ${drag?.line === 'before' ? 'shadow-[inset_0_2px_0_var(--accent)]' : drag?.line === 'after' ? 'shadow-[inset_0_-2px_0_var(--accent)]' : ''}`}
    >
      {icon}
      {editing ? (
        field
      ) : (
        <button
          ref={nameRef}
          type="button"
          aria-current={view.current || undefined}
          title={view.error ?? undefined}
          data-view-name=""
          onClick={press}
          className={`flex h-7 min-w-0 flex-1 cursor-pointer items-center text-left text-[12.5px] outline-none focus-visible:underline ${view.current ? 'font-medium text-foreground' : 'text-foreground-muted'} ${view.error ? 'text-error' : ''}`}
        >
          <ViewName view={view} />
        </button>
      )}
      {size}
      {end}
    </li>
  );
}

/** The task making each view's rows, once it's drawn: its row's ring and
 *  its Stop. */
function useReadingTasks(state: FrameState): Map<number, number> {
  const reading = useReadingViews(state);
  const tasks = new Map<number, number>();
  for (const task of state.tasks) if (task.making && reading.has(task.view) && !tasks.has(task.view)) tasks.set(task.view, task.id);
  return tasks;
}

/** New view's menu (Views 5, Review 5): headed by the view a new one
 *  reads, then every way to make a view of it, and under a rule the one
 *  that reads the file instead. Under its trigger (`children`,
 *  `className`). `acted` runs after an item, with where focus goes, so a
 *  dropdown it's in closes leaving focus there. */
export function PlusMenu({ state, label, className, children, acted }: { state: FrameState; label?: string; className: string; children: ReactNode; acted?: (focus: 'bar' | 'table') => void }) {
  const current = state.views.find((view) => view.current);
  // The bar or the group editor takes focus after the items that open
  // them (`bar`: the item places focus itself); the table after the
  // others; Escape gives it back to the trigger.
  const focus = useRef<'bar' | 'table' | null>(null);
  // Where the group editor's Escape gives focus: this trigger while it's
  // drawn (a dropdown's closes with it: then the table).
  const trigger = useRef<HTMLButtonElement | null>(null);
  type Item = { icon: IconName; head: string; sub: string; focus: 'bar' | 'table'; run: () => void };
  const ofView: Item[] = [
    { icon: 'group', head: 'Group or pivot…', sub: 'A new table: one row for each value of a column', focus: 'bar', run: () => openGroupEditor(null, trigger.current) },
    { icon: 'search', head: 'Find duplicates…', sub: 'The values of a column that appear more than once', focus: 'bar', run: () => openGroupEditor(null, trigger.current, 'duplicates') },
    { icon: 'copy', head: 'Duplicate', sub: 'The same rows, to filter or sort another way', focus: 'table', run: () => current && viewCalls.duplicate(current.id) },
  ];
  const ofFile: Item = { icon: 'rows', head: 'New view of all rows', sub: 'The whole file: no filters, its own order', focus: 'table', run: () => viewCalls.fresh() };
  const item = (item: Item) => (
    <Menu.Item
      key={item.head}
      onClick={() => {
        focus.current = item.focus;
        item.run();
        acted?.(item.focus);
      }}
      className="group flex cursor-pointer items-center gap-2.5 rounded-md px-2.5 py-2 text-left outline-none data-[highlighted]:bg-surface-active"
    >
      <Icon name={item.icon} className="text-foreground-muted group-data-[highlighted]:text-accent" />
      <span className="flex min-w-0 flex-1 flex-col gap-px">
        <span className="text-[13px] font-medium text-foreground">{item.head}</span>
        <span className="text-xs text-foreground-muted">{item.sub}</span>
      </span>
    </Menu.Item>
  );
  return (
    <Menu.Root onOpenChange={(open) => open && (focus.current = null)}>
      <Menu.Trigger ref={trigger} data-new-view aria-label={label} title={label} className={className}>
        {children}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-30 outline-none">
          <Menu.Popup
            data-plus-menu
            finalFocus={() => (focus.current === 'bar' ? false : focus.current === 'table' ? canvasKeys() : true)}
            className="w-[334px] max-w-[calc(100vw-16px)] rounded-[10px] border border-border-strong bg-surface p-1.5 shadow-[0_16px_40px_var(--shadow)] outline-none select-none transition-opacity duration-100 data-[ending-style]:opacity-0 motion-reduce:transition-none"
          >
            {current && (
              <div data-plus-from className="flex items-center gap-1.5 px-2.5 pt-1.5 pb-2 text-xs text-foreground-muted">
                <span>From</span>
                <Icon name={kindIcon(current)} size={13} className="text-foreground-muted" />
                <ViewName view={current} className="!flex-initial font-medium text-foreground" />
                {current.rows && <span className="shrink-0 whitespace-nowrap">· {current.rows}</span>}
              </div>
            )}
            {ofView.map(item)}
            <div role="separator" className="mx-1 my-1.5 h-px bg-border" />
            {item(ofFile)}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

const HEAD_BUTTON = 'flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md hover:bg-surface-raised data-[popup-open]:text-accent';

/** The info button's note (Views 7): what a view is. */
function Info() {
  return (
    <Popover.Root>
      <Popover.Trigger aria-label="What a view is" title="What a view is" className={`${HEAD_BUTTON} text-foreground-subtle hover:text-foreground`}>
        <Icon name="info" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-20">
          <Popover.Popup className="flex w-[300px] max-w-[calc(100vw-16px)] flex-col gap-2 rounded-[10px] border border-border-strong bg-surface p-3.5 shadow-[0_16px_40px_var(--shadow)] outline-none">
            <Popover.Title className="m-0 text-[13px] font-medium text-foreground">A view is one way of looking at this file</Popover.Title>
            <Popover.Description className="m-0 text-[12.5px] leading-[18px] text-pretty text-foreground-muted">
              Each has its own filters, sort, and hidden columns, or groups the rows into a table of its own. A view never changes the file and never copies its rows.
            </Popover.Description>
            <p className="m-0 text-[12.5px] leading-[18px] text-foreground-muted">All rows is always here. New view makes another.</p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** The list's own menu, in its head (Review 16): Close all, which asks
 *  once where it was pressed, since a closed view has no undo. There while
 *  a view can be closed. */
function ListMenu({ views }: { views: ViewFacts[] }) {
  const [asking, setAsking] = useState(false);
  // Close all leaves All rows: an export of any other view is asked about
  // within its own question.
  const writing = useWritingViews();
  const others = views.length - 1;
  if (others < 1) return null;
  const words = others === 1 ? 'Close the 1 other view' : `Close all ${others} views`;
  const stops = views.some((view) => !view.fixed && writing.includes(view.id));
  return (
    <Menu.Root onOpenChange={(open) => open && setAsking(false)}>
      <Menu.Trigger data-views-menu aria-label="Views menu" title="Close all" className={`${HEAD_BUTTON} text-foreground-muted hover:text-foreground`}>
        <Icon name="more" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={4} collisionPadding={8} className="z-30 outline-none">
          <Menu.Popup data-views-list-menu finalFocus={() => canvasKeys()} className={`${MENU} w-[250px]`}>
            {asking ? (
              <>
                <p data-close-all-ask className="m-0 px-2.5 pt-1.5 pb-2 text-[12.5px] leading-[18px] text-foreground-muted">
                  {words}? A closed view has no undo.
                  {stops && ` ${CLOSING_STOPS}`}
                </p>
                <Menu.Item className={MENU_ITEM} onClick={() => viewCalls.closeAll()}>
                  <Icon name="x" className="text-error" />
                  <span className="flex-1">Close {others === 1 ? 'it' : 'them'}</span>
                </Menu.Item>
                <Menu.Item className={MENU_ITEM}>
                  <span className="size-3.5" />
                  Keep {others === 1 ? 'it' : 'them'}
                </Menu.Item>
              </>
            ) : (
              <Menu.Item className={MENU_ITEM} closeOnClick={false} onClick={() => setAsking(true)}>
                <Icon name="x" className="text-foreground-muted" />
                <span className="flex-1">{words}</span>
                <span className="text-[11.5px] text-foreground-subtle">All rows stays</span>
              </Menu.Item>
            )}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** DuckDB's memory at the foot's right end (Review 1): a thin bar and the
 *  total against the peak's line, opening the Engine tab, where the rest is. */
function MemoryTotal({ state, pressed }: { state: FrameState; pressed?: () => void }) {
  const { memory } = state.holds;
  if (!memory) return null;
  return (
    <button
      type="button"
      data-memory
      aria-label={`DuckDB's memory: ${memory.text}. What it holds`}
      title="What DuckDB holds"
      onClick={() => {
        openEngine();
        pressed?.();
      }}
      className="ml-auto flex h-7 min-w-0 cursor-pointer items-center gap-2 rounded-md px-2 text-[11.5px] text-foreground-subtle tabular-nums outline-none hover:bg-surface-raised hover:text-foreground-muted focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]"
    >
      <span aria-hidden="true" className="h-[3px] w-7 shrink-0 overflow-hidden rounded-full bg-border-strong">
        <span className={`block h-full rounded-full ${memory.full ? 'bg-error' : 'bg-accent'}`} style={{ width: `${Math.max(memory.share * 100, 4)}%` }} />
      </span>
      <span className={`truncate ${memory.full ? 'text-error' : ''}`}>{memory.text}</span>
    </button>
  );
}

/** The list's foot (Review 1 to 3), in the panel and under the top bar's
 *  list: New view, so a list with All rows alone ends in a row to press,
 *  and DuckDB's memory. */
function ListFoot({ state, acted }: { state: FrameState; acted?: (focus: 'bar' | 'table') => void }) {
  return (
    <div data-views-foot className="flex h-9 shrink-0 items-center gap-1 border-t border-border px-1.5">
      <PlusMenu state={state} acted={acted} className="flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-md px-1.5 text-[12.5px] text-foreground-muted outline-none hover:bg-surface-raised hover:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] data-[popup-open]:text-foreground">
        <Icon name="plus" size={13} />
        <span>New view</span>
      </PlusMenu>
      <MemoryTotal state={state} pressed={acted && (() => acted('bar'))} />
    </div>
  );
}

/** The note's words: on, its first sentence the title (Views 6); a write
 *  that couldn't land, the row's head and the whole line, then the note
 *  where the views are still kept (Views 9). */
function KeepNote({ keep, titleId }: { keep: KeepView; titleId: string }) {
  const BODY = 'm-0 text-[12.5px] leading-[18px] text-pretty text-foreground-muted';
  const cut = keep.note ? keep.note.indexOf('. ') : -1;
  const title = keep.head ?? (cut > 0 ? keep.note!.slice(0, cut) : keep.note);
  return (
    <>
      <p id={titleId} className={`m-0 text-[13px] font-medium ${keep.error ? 'text-error' : 'text-foreground'}`}>
        {title}
      </p>
      {keep.line && <p className={BODY}>{keep.line}</p>}
      {keep.note && <p className={BODY}>{keep.head || cut < 0 ? keep.note : keep.note.slice(cut + 2)}</p>}
      {keep.room && <p className={BODY}>{keep.room}</p>}
      {keep.on && <p className="m-0 text-xs leading-[17px] text-pretty text-foreground-subtle">{keep.limit}</p>}
      {keep.on && <p className="m-0 border-t border-border pt-2 text-[11.5px] text-foreground-subtle tabular-nums">{keep.size}</p>}
    </>
  );
}

/** The keep row (Views 6, 8, 9, 13; `docs/DECISIONS.md`, "Scope",
 *  2026-12-19, "The switch is one file's…"): above the list's foot, one
 *  line whatever its words, so nothing in the list moves as they change.
 *  Its words, then the size (the estimate while off, what's stored while
 *  on), then the switch. A write that couldn't land says its short head
 *  in the words' place, with the whole line in the note. The words open
 *  the note where there is one (on, or a refusal): beside the panel, or
 *  under the row in the top bar's list and at a phone (`inline`). */
function KeepRow({ keep, inline }: { keep: KeepView; inline: boolean }) {
  const [open, setOpen] = useState(false);
  const titleId = useId();
  const noteId = useId();
  const words = keep.head ?? keep.label;
  const tone = keep.head ? (keep.error ? 'text-error' : 'text-foreground-muted') : 'text-foreground-subtle';
  const hasNote = keep.note !== null || keep.line !== null;
  const text = (
    <>
      {keep.head && <Icon name="info" size={12} className={`shrink-0 ${keep.error ? 'text-error' : 'text-foreground-subtle'}`} />}
      <span className="truncate">{words}</span>
    </>
  );
  const WORDS = `flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5 text-[11.5px] ${tone}`;
  const trigger = !hasNote ? (
    <span className={WORDS}>{text}</span>
  ) : inline ? (
    <button type="button" data-keep-words aria-expanded={open} aria-controls={noteId} onClick={() => setOpen(!open)} className={`${WORDS} cursor-pointer outline-none hover:bg-surface-raised focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]`}>
      {text}
    </button>
  ) : (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger data-keep-words className={`${WORDS} cursor-pointer outline-none hover:bg-surface-raised focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] data-[popup-open]:bg-surface-raised`}>{text}</Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="right" align="start" sideOffset={8} collisionPadding={8} className="z-20">
          <Popover.Popup data-keep-note aria-labelledby={titleId} className="flex w-[330px] max-w-[calc(100vw-16px)] flex-col gap-2 rounded-[10px] border border-border-strong bg-surface p-3.5 shadow-[0_16px_40px_var(--shadow)] outline-none">
            <KeepNote keep={keep} titleId={titleId} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
  return (
    <div data-keep className="shrink-0 border-t border-border">
      <div className="flex h-9 items-center gap-2 pr-3 pl-1.5">
        {trigger}
        <span data-keep-size className="ml-auto shrink-0 text-[11.5px] text-foreground-subtle tabular-nums">
          {keep.size}
        </span>
        <Switch.Root
          data-keep-switch
          checked={keep.on}
          disabled={keep.held}
          aria-label={keep.label}
          onCheckedChange={(on) => keepViews(on)}
          className="relative h-4 w-7 shrink-0 cursor-pointer rounded-full bg-border-strong outline-none focus-visible:ring-2 focus-visible:ring-accent data-[checked]:bg-accent-fill data-[disabled]:cursor-default data-[disabled]:opacity-50"
        >
          <Switch.Thumb className="absolute top-0.5 left-0.5 size-3 rounded-full bg-foreground-muted transition-[left] duration-100 data-[checked]:left-3.5 data-[checked]:bg-accent-on motion-reduce:transition-none" />
        </Switch.Root>
      </div>
      {inline && open && hasNote && (
        <div id={noteId} data-keep-note role="group" aria-labelledby={titleId} className="flex flex-col gap-2 px-3.5 pb-3">
          <KeepNote keep={keep} titleId={titleId} />
        </div>
      )}
    </div>
  );
}

/** A row's part in a drag: whether it's the one dragged, the line where
 *  the drop lands, and the press that starts one. */
interface RowDrag {
  dragged: boolean;
  line: 'before' | 'after' | null;
  start: (event: ReactPointerEvent<HTMLLIElement>, id: number) => void;
}

/** A drag under way: the view, the pointer, where it was pressed, where it
 *  is, whether it's begun (`live`), and the place it would land, a row's
 *  index to go before (the list's length: after the last). */
interface Drag {
  id: number;
  pointer: number;
  touch: boolean;
  x0: number;
  y0: number;
  x: number;
  y: number;
  live: boolean;
  to: number;
}

/** A pointer's drag begins once it moves this far (px). */
const DRAG_MOVE = 4;
/** A finger's begins once held this long (ms) within `DRAG_STILL` px;
 *  moved sooner, it scrolls the list. */
const DRAG_HOLD = 350;
const DRAG_STILL = 8;
/** Near the list's top or bottom (px), a drag scrolls it. */
const DRAG_EDGE = 20;

/** The left panel's rows dragged (Views 10; `docs/DECISIONS.md`, "Scope",
 *  2026-12-19, "Views brought back, a row dragged…"): All rows fixed and
 *  first, a line where the row lands, Escape putting it back, a drop a move
 *  to a place (`App.view_move_to`), focus on the moved row's name after,
 *  the move said by the kept views' live region (the app's). The press
 *  that ends a drag is no click on the row. */
function useRowDrag(views: ViewFacts[], list: RefObject<HTMLUListElement | null>) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const now = useRef<Drag | null>(null);
  const hold = useRef<number | null>(null);
  const swallow = useRef(false);
  // The moved row whose name takes focus once the list is drawn in its new
  // order: React moves a row's node to reorder it, which blurs it.
  const focusAt = useRef<{ id: number; to: number } | null>(null);
  const ids = useRef(views.map((view) => view.id));
  ids.current = views.map((view) => view.id);
  useEffect(() => {
    const want = focusAt.current;
    if (!want || ids.current.indexOf(want.id) !== want.to) return;
    focusAt.current = null;
    list.current?.querySelector<HTMLElement>(`[data-view="${want.id}"] [data-view-name]`)?.focus({ preventScroll: true });
  }, [views, list]);
  /** The click a drop or an Escape ends with is taken; one that never
   *  comes (a drop outside the list, a finger's) leaves nothing armed. */
  const swallowNext = () => {
    swallow.current = true;
    window.setTimeout(() => {
      swallow.current = false;
    }, 0);
  };
  const put = (next: Drag | null) => {
    now.current = next;
    setDrag(next);
  };
  const end = () => {
    if (hold.current !== null) clearTimeout(hold.current);
    hold.current = null;
    put(null);
  };
  /** Where a pointer at `y` lands: before the first row whose middle is
   *  under it, never above All rows. */
  const placeAt = (y: number): number => {
    const rows = [...(list.current?.querySelectorAll<HTMLElement>(':scope > li[data-view]') ?? [])];
    const at = rows.findIndex((row, i) => i > 0 && y < row.getBoundingClientRect().top + row.offsetHeight / 2);
    return at < 0 ? rows.length : at;
  };
  useEffect(() => {
    if (!drag) return;
    const move = (event: PointerEvent) => {
      const was = now.current;
      if (!was || event.pointerId !== was.pointer) return;
      // A mouse whose button is no longer down (its release taken by a
      // menu): no drag.
      if (event.pointerType === 'mouse' && (event.buttons & 1) === 0) {
        end();
        return;
      }
      const far = Math.hypot(event.clientX - was.x0, event.clientY - was.y0);
      if (!was.live) {
        if (was.touch) {
          if (far > DRAG_STILL) end();
          return;
        }
        if (far < DRAG_MOVE) return;
      }
      event.preventDefault();
      const box = list.current?.getBoundingClientRect();
      if (box && event.clientY < box.top + DRAG_EDGE) list.current?.scrollBy(0, -8);
      else if (box && event.clientY > box.bottom - DRAG_EDGE) list.current?.scrollBy(0, 8);
      put({ ...was, live: true, x: event.clientX, y: event.clientY, to: placeAt(event.clientY) });
    };
    const up = (event: PointerEvent) => {
      const was = now.current;
      if (!was || event.pointerId !== was.pointer) return;
      end();
      if (!was.live) return;
      swallowNext();
      const at = ids.current.indexOf(was.id);
      const to = was.to > at ? was.to - 1 : was.to;
      list.current?.querySelector<HTMLElement>(`[data-view="${was.id}"] [data-view-name]`)?.focus({ preventScroll: true });
      if (at > 0 && to !== at) {
        focusAt.current = { id: was.id, to };
        viewCalls.moveTo(was.id, to);
      }
    };
    const cancel = (event: PointerEvent) => {
      if (event.pointerId === now.current?.pointer) end();
    };
    // Escape puts it back, before anything else hears it.
    const key = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape' || !now.current) return;
      event.preventDefault();
      event.stopPropagation();
      // The button still down: the click its release makes is taken.
      if (now.current.live) window.addEventListener('pointerup', swallowNext, { once: true, capture: true });
      end();
    };
    // A finger held still: no scroll and no long press's menu while it drags.
    const touchmove = (event: TouchEvent) => {
      if (now.current?.live) event.preventDefault();
    };
    const menu = (event: Event) => {
      if (now.current?.touch) event.preventDefault();
    };
    window.addEventListener('pointermove', move, { passive: false });
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
    window.addEventListener('keydown', key, true);
    window.addEventListener('touchmove', touchmove, { passive: false });
    window.addEventListener('contextmenu', menu, true);
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('touchmove', touchmove);
      window.removeEventListener('contextmenu', menu, true);
    };
    // The listeners read `now`: set while a press may become a drag.
  }, [drag !== null]);
  useEffect(() => () => end(), []);
  const start = (event: ReactPointerEvent<HTMLLIElement>, id: number) => {
    swallow.current = false;
    focusAt.current = null;
    // A Mac's Ctrl+press is the context menu's, never a drag.
    if (event.button !== 0 || event.ctrlKey || !(event.target as Element).closest('[data-view-name]')) return;
    const touch = event.pointerType !== 'mouse';
    const next: Drag = { id, pointer: event.pointerId, touch, x0: event.clientX, y0: event.clientY, x: event.clientX, y: event.clientY, live: false, to: ids.current.indexOf(id) };
    put(next);
    if (touch)
      hold.current = window.setTimeout(() => {
        hold.current = null;
        if (now.current === next) put({ ...next, live: true });
      }, DRAG_HOLD);
  };
  const live = drag?.live ? drag : null;
  const at = live ? ids.current.indexOf(live.id) : -1;
  // No line where the drop wouldn't move it.
  const lands = live && live.to !== at && live.to !== at + 1 ? live.to : null;
  const row = (id: number, index: number): RowDrag => ({
    dragged: live?.id === id,
    line: lands === index ? 'before' : lands === views.length && index === views.length - 1 ? 'after' : null,
    start,
  });
  /** The click a drop ends with, taken before the row's name hears it. */
  const onClickCapture = (event: { preventDefault: () => void; stopPropagation: () => void }) => {
    if (!swallow.current) return;
    swallow.current = false;
    event.preventDefault();
    event.stopPropagation();
  };
  return { live, row, onClickCapture };
}

/** The row under the pointer while it's dragged (Views 10). */
function DragGhost({ view, x, y }: { view: ViewFacts; x: number; y: number }) {
  return (
    <div
      aria-hidden="true"
      style={{ left: x - 24, top: y - 14 }}
      className="pointer-events-none fixed z-30 flex h-7 w-[200px] items-center gap-2 rounded-md border border-accent bg-surface-active px-2.5 text-[12.5px] font-medium text-foreground shadow-[0_8px_24px_var(--shadow)]"
    >
      <Icon name={kindIcon(view)} className="text-accent" />
      <ViewName view={view} />
    </div>
  );
}

/** The left panel's views, above its column list (Views 1, Review 1). */
export function ViewsSection({ state }: { state: FrameState }) {
  const { views } = state;
  const reading = useReadingTasks(state);
  const building = useBuildingViews(state);
  const list = useRef<HTMLUListElement>(null);
  const drag = useRowDrag(views, list);
  const ghost = drag.live && views.find((view) => view.id === drag.live!.id);
  return (
    <section aria-label="Views" className="flex max-h-[45%] shrink-0 flex-col border-b border-border">
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-border pr-1.5 pl-3">
        <div className="flex items-center gap-1.5">
          <span className="text-[12.5px] font-medium text-foreground">Views</span>
          <span data-views-count className="text-[11.5px] text-foreground-subtle tabular-nums">
            {views.length}
          </span>
          <Info />
        </div>
        <ListMenu views={views} />
      </div>
      <ul ref={list} id="views" aria-label="Views" onClickCapture={drag.onClickCapture} className={`m-0 min-h-0 list-none overflow-y-auto overscroll-contain p-0 py-1 ${drag.live ? 'cursor-grabbing select-none' : ''}`}>
        {views.map((view, index) => (
          <ViewRow key={view.id} view={view} views={views} wide={false} lands={landing(view, views)} reading={reading.get(view.id) ?? null} building={building.has(view.id)} drag={drag.row(view.id, index)} />
        ))}
      </ul>
      {ghost && <DragGhost view={ghost} x={drag.live!.x} y={drag.live!.y} />}
      {state.keep && <KeepRow keep={state.keep} inline={false} />}
      <ListFoot state={state} />
    </section>
  );
}

/** The current view's name in the top bar, and with `menu` the button that
 *  opens the list under it (Views 2, and at a phone in the file's place,
 *  `head` the file's facts at the list's head: `data-phone-views` in place
 *  of `data-current-view`, so each place has its own marker). `head` is
 *  given the list's close, for a control there that opens what takes
 *  focus itself (the CSV's "Read it differently…"). */
export function TopBarViews({ state, menu, head, className }: { state: FrameState; menu: boolean; head?: (close: () => void) => ReactNode; className?: string }) {
  const [open, setOpen] = useState(false);
  // Where focus goes as it closes after a choice: the bar it opened (which
  // closes when focus leaves it), the table, nowhere (`away`: what the
  // head opened takes it), or with none back to the button (Escape, a
  // press outside).
  const after = useRef<'bar' | 'table' | 'away' | null>(null);
  const chose = (focus: 'bar' | 'table' | 'away') => {
    after.current = focus;
    setOpen(false);
  };
  const reading = useReadingTasks(state);
  const building = useBuildingViews(state);
  const marker = head ? { 'data-phone-views': '' } : { 'data-current-view': '' };
  const current = state.views.find((view) => view.current);
  if (!current) return null;
  const label = (
    <>
      {reading.has(current.id) || building.has(current.id) ? <Ring /> : <Icon name={current.clock ? 'clock' : kindIcon(current)} className="text-accent" />}
      <ViewName view={current} className="font-medium text-foreground" />
    </>
  );
  if (!menu)
    return (
      <span {...marker} className={`flex max-w-[220px] min-w-0 items-center gap-[7px] text-[13px] ${className ?? ''}`}>
        {label}
      </span>
    );
  return (
    <Popover.Root
      open={open}
      onOpenChange={(now) => {
        if (now) after.current = null;
        setOpen(now);
      }}
    >
      <Popover.Trigger
        {...marker}
        aria-label={`Views: ${current.name}`}
        className={`flex h-7 min-w-0 cursor-pointer items-center gap-[7px] rounded-md border border-border-strong bg-surface-raised px-2 text-[13px] data-[popup-open]:border-accent ${className ?? ''}`}
      >
        {label}
        <Icon name="chevd" size={12} className="text-foreground-muted" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-20">
          <Popover.Popup
            id="views-dropdown"
            finalFocus={() => (after.current === 'bar' || after.current === 'away' ? false : after.current === 'table' ? canvasKeys() : true)}
            aria-label="Views"
            className="flex max-h-[min(640px,calc(100dvh-60px))] w-[400px] max-w-[calc(100vw-16px)] flex-col overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none"
          >
            {head?.(() => chose('away'))}
            <ul aria-label="Views" className="m-0 flex min-h-0 list-none flex-col gap-0.5 overflow-y-auto overscroll-contain p-1.5">
              {state.views.map((view) => (
                <ViewRow key={view.id} view={view} views={state.views} wide lands={landing(view, state.views)} reading={reading.get(view.id) ?? null} building={building.has(view.id)} chosen={() => chose('table')} />
              ))}
            </ul>
            {state.keep && <KeepRow keep={state.keep} inline />}
            <ListFoot state={state} acted={chose} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
