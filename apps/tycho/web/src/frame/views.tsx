/**
 * The views list, as the design canvas's Views page draws it, drawn from
 * the frame's `views` (each view's name, its number, its kind, and its
 * line, every word the app's: `crate/src/views.rs`):
 *
 * - **In the left panel** (Views 1, 3, 4), above the column list: its head
 *   ("Views", the count, the info button's note, Views 7, and "+"), then a
 *   row a view, its kind's icon, its name (a duplicate's number never cut),
 *   and on the current and the hovered row Rename, Duplicate, and Close
 *   (All rows has none: it's fixed). Every row's buttons are in the tab
 *   order, shown as they take focus. Rename turns the name into a field in
 *   its row (40 characters, its count beside it): Enter or leaving it
 *   renames, Escape leaves the name unchanged.
 * - **In the top bar** after the file's name: the current view's name, and
 *   with the panel closed a button opening the same list as a dropdown, each
 *   row with its line (Views 2); at a phone the button in the file's place,
 *   its dropdown headed by the file's facts (Views at a phone).
 * - **"+"** (Views 5): "Group or pivot this view…" opens the group editor
 *   (`group.tsx`), "Find duplicates…" its duplicates form
 *   (`docs/DECISIONS.md`, "Scope", 2026-11-28 and 2026-11-29),
 *   "Duplicate this view", and "New view of all rows". The dropdown's "New
 *   view" opens the same menu.
 *
 * What a view shows and every refusal (the cap of 20, an empty name) are
 * the app's, said in the frame's line. Drawn only with a file, after React:
 * its controls run by `onClick`.
 */

import { Menu } from '@base-ui/react/menu';
import { Popover } from '@base-ui/react/popover';
import { type KeyboardEvent, type ReactNode, type RefObject, useEffect, useRef, useState } from 'react';
import { canvasKeys, viewCalls } from './core.ts';
import { openGroupEditor } from './group.tsx';
import { Icon, type IconName } from './icons.tsx';
import type { FrameState, ViewFacts } from './state.ts';
import { Ring, useReadingViews } from './tasks.tsx';

/** The most characters a name has (`views::NAME_MOST`). */
const NAME_MOST = 40;

const kindIcon = (view: ViewFacts): IconName => (view.kind === 'group' ? 'group' : 'rows');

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

const ACTION = 'flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle outline-none hover:bg-surface-active hover:text-foreground focus-visible:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]';

/** A view's Rename, Duplicate, and Close; `shown` while hidden-until-hover
 *  isn't wanted (the current row, the dropdown's rows). */
function RowActions({ view, shown, wide, lands, reading, rename, renameRef }: { view: ViewFacts; shown: boolean; wide: boolean; lands: number; reading: boolean; rename: () => void; renameRef: RefObject<HTMLButtonElement | null> }) {
  // A view a task is reading has its Close alone, which is its task's Stop
  // (Task 4, "In a row"): closing the view stops what makes its rows.
  const close = (
    <button
      type="button"
      aria-label={reading ? `Stop reading ${view.name}` : `Close ${view.name}`}
      title={reading ? 'Stop' : 'Close'}
      onClick={() => {
        focusAsk = { to: lands, closing: view.id, wide };
        viewCalls.close(view.id);
      }}
      className={ACTION}
    >
      <Icon name="x" />
    </button>
  );
  if (reading) return <span className="flex shrink-0">{close}</span>;
  return (
    <span className={`flex shrink-0 ${shown ? '' : 'opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100'}`}>
      <button ref={renameRef} type="button" aria-label={`Rename ${view.name}`} title="Rename" onClick={rename} className={ACTION}>
        <Icon name="edit" />
      </button>
      <button type="button" aria-label={`Duplicate ${view.name}`} title="Duplicate" onClick={() => viewCalls.duplicate(view.id)} className={ACTION}>
        <Icon name="copy" />
      </button>
      {close}
    </span>
  );
}

/** One row: in the panel a line of its own, in the dropdown with the
 *  view's line under its name. `chosen` after a press on its name. */
function ViewRow({ view, wide, lands, reading, chosen }: { view: ViewFacts; wide: boolean; lands: number; reading: boolean; chosen?: () => void }) {
  const [editing, setEditing] = useState(false);
  const nameRef = useRef<HTMLButtonElement>(null);
  const renameRef = useRef<HTMLButtonElement>(null);
  // A Close's row is gone with its focus: the shown view's row in the same
  // list takes it once drawn, so the keys stay in the list. Any other
  // shown row drawn meanwhile (the app went elsewhere) drops the ask.
  useEffect(() => {
    if (!focusAsk || !view.current || focusAsk.wide !== wide || view.id === focusAsk.closing) return;
    if (view.id === focusAsk.to) nameRef.current?.focus({ preventScroll: true });
    focusAsk = null;
  });
  const icon = reading ? <Ring /> : <Icon name={kindIcon(view)} className={view.current ? 'text-accent' : wide ? 'text-foreground-muted' : 'text-foreground-subtle'} />;
  const press = () => {
    viewCalls.show(view.id);
    chosen?.();
  };
  const actions = !view.fixed && !editing && (
    <RowActions
      view={view}
      shown={wide || view.current}
      wide={wide}
      lands={lands}
      reading={reading}
      renameRef={renameRef}
      rename={() => setEditing(true)}
    />
  );
  const field = editing && (
    <RenameField
      view={view}
      done={() => {
        setEditing(false);
        // Back on the row's Rename, as Escape from any field goes back.
        requestAnimationFrame(() => renameRef.current?.focus({ preventScroll: true }));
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
        {actions}
      </li>
    );
  return (
    <li data-view={view.id} className={`group/row flex h-7 items-center gap-2 pl-3 hover:bg-surface-raised ${view.fixed || editing ? 'pr-2.5' : 'pr-0.5'} ${view.current ? 'bg-surface-raised' : ''}`}>
      {icon}
      {editing ? (
        field
      ) : (
        <button
          ref={nameRef}
          type="button"
          aria-current={view.current || undefined}
          title={view.error ?? undefined}
          onClick={press}
          className={`flex h-7 min-w-0 flex-1 cursor-pointer items-center text-left text-[12.5px] outline-none focus-visible:underline ${view.current ? 'font-medium text-foreground' : 'text-foreground-muted'} ${view.error ? 'text-error' : ''}`}
        >
          <ViewName view={view} />
        </button>
      )}
      {actions}
    </li>
  );
}

/** "+"'s menu (Views 5): every way to make a view, under its trigger
 *  (`children`, `className`). `acted` runs after an item, with where focus
 *  goes, so a dropdown it's in closes leaving focus there. */
export function PlusMenu({ state, label, className, children, acted }: { state: FrameState; label?: string; className: string; children: ReactNode; acted?: (focus: 'bar' | 'table') => void }) {
  const current = state.views.find((view) => view.current);
  // The bar or the group editor takes focus after the items that open
  // them (`bar`: the item places focus itself); the table after the
  // others; Escape gives it back to the trigger.
  const focus = useRef<'bar' | 'table' | null>(null);
  // Where the group editor's Escape gives focus: this trigger while it's
  // drawn (a dropdown's closes with it: then the table).
  const trigger = useRef<HTMLButtonElement | null>(null);
  const items: { icon: IconName; head: string; sub: string; focus: 'bar' | 'table'; run: () => void }[] = [
    { icon: 'group', head: 'Group or pivot this view…', sub: 'A new table: one row for each value of a column', focus: 'bar', run: () => openGroupEditor(null, trigger.current) },
    { icon: 'search', head: 'Find duplicates…', sub: 'The values of a column that appear more than once', focus: 'bar', run: () => openGroupEditor(null, trigger.current, 'duplicates') },
    { icon: 'copy', head: 'Duplicate this view', sub: 'The same rows, to filter or sort another way', focus: 'table', run: () => current && viewCalls.duplicate(current.id) },
    { icon: 'rows', head: 'New view of all rows', sub: "No filters, the file's own order", focus: 'table', run: () => viewCalls.fresh() },
  ];
  return (
    <Menu.Root onOpenChange={(open) => open && (focus.current = null)}>
      <Menu.Trigger ref={trigger} aria-label={label} title={label} className={className}>
        {children}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-30 outline-none">
          <Menu.Popup
            data-plus-menu
            finalFocus={() => (focus.current === 'bar' ? false : focus.current === 'table' ? canvasKeys() : true)}
            className="w-[320px] max-w-[calc(100vw-16px)] rounded-[10px] border border-border-strong bg-surface p-1.5 shadow-[0_16px_40px_var(--shadow)] outline-none select-none transition-opacity duration-100 data-[ending-style]:opacity-0 motion-reduce:transition-none"
          >
            {items.map((item) => (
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
            ))}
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
            <p className="m-0 text-[12.5px] leading-[18px] text-foreground-muted">All rows is always here. Press + for another.</p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** The left panel's views, above its column list (Views 1). */
export function ViewsSection({ state }: { state: FrameState }) {
  const { views } = state;
  const reading = useReadingViews(state);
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
        <PlusMenu state={state} label="New view" className={`${HEAD_BUTTON} text-foreground-muted hover:text-foreground`}>
          <Icon name="plus" />
        </PlusMenu>
      </div>
      <ul id="views" aria-label="Views" className="m-0 min-h-0 list-none overflow-y-auto overscroll-contain p-0 py-1">
        {views.map((view) => (
          <ViewRow key={view.id} view={view} wide={false} lands={landing(view, views)} reading={reading.has(view.id)} />
        ))}
      </ul>
    </section>
  );
}

/** The current view's name in the top bar, and with `menu` the button that
 *  opens the list under it (Views 2, and at a phone in the file's place,
 *  `head` the file's facts at the list's head: `data-phone-views` in place
 *  of `data-current-view`, so each place has its own marker). */
export function TopBarViews({ state, menu, head, className }: { state: FrameState; menu: boolean; head?: ReactNode; className?: string }) {
  const [open, setOpen] = useState(false);
  // Where focus goes as it closes after a choice: the bar it opened (which
  // closes when focus leaves it), the table, or with none back to the
  // button (Escape, a press outside).
  const after = useRef<'bar' | 'table' | null>(null);
  const chose = (focus: 'bar' | 'table') => {
    after.current = focus;
    setOpen(false);
  };
  const reading = useReadingViews(state);
  const marker = head ? { 'data-phone-views': '' } : { 'data-current-view': '' };
  const current = state.views.find((view) => view.current);
  if (!current) return null;
  const label = (
    <>
      {reading.has(current.id) ? <Ring /> : <Icon name={kindIcon(current)} className="text-accent" />}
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
            finalFocus={() => (after.current === 'bar' ? false : after.current === 'table' ? canvasKeys() : true)}
            aria-label="Views"
            className="flex max-h-[min(640px,calc(100dvh-60px))] w-[400px] max-w-[calc(100vw-16px)] flex-col overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none"
          >
            {head}
            <ul aria-label="Views" className="m-0 flex min-h-0 list-none flex-col gap-0.5 overflow-y-auto overscroll-contain p-1.5">
              {state.views.map((view) => (
                <ViewRow key={view.id} view={view} wide lands={landing(view, state.views)} reading={reading.has(view.id)} chosen={() => chose('table')} />
              ))}
            </ul>
            <div className="flex shrink-0 items-center border-t border-border p-1.5">
              <PlusMenu state={state} acted={chose} className="flex h-7 cursor-pointer items-center gap-1.5 rounded-md px-2 text-[12.5px] text-foreground-muted outline-none hover:bg-surface-raised hover:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] data-[popup-open]:text-foreground">
                <Icon name="plus" size={13} />
                <span>New view</span>
              </PlusMenu>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
