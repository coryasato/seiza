/**
 * "Read it differently…", how a CSV is read corrected, as Read 2, 3, and 8
 * and "Every column, decided" draw it (`docs/DECISIONS.md`, "Scope",
 * 2026-11-27 and 2026-12-08): the delimiter, the first row, the dates'
 * order, the numbers' marks (As found, 1,234.56, 1.234,56), each a row of
 * choices with the one in effect pressed; the columns read as text and
 * those read as numbers, each a chip with its remove and "Add a column";
 * the hint under each; at its foot what reading again costs, the command
 * it makes, Cancel, and Read again.
 *
 * Every word is the app's (the frame's `file.editor`, `crate/src/read.rs`,
 * `Editor`), and so is the command: `App.read_line` writes what changed
 * from the reading the frame holds now to the editor's fields, a column
 * taken off either list written `as found`. Read again runs only on the
 * plan's verdict on that line read whole (`App.line_preview`), its refusal
 * said above the foot. **A new delimiter or first row opens the file anew**
 * (its foot says how many views close), so while either is chosen the
 * columns' fields are set back to the reading's and kept still: the line
 * names no column beside it.
 *
 * Opened by the file's menu, a CSV column's menu ("Read as text…", or
 * "Read as numbers…" on a column the sniffer kept as text) with the column
 * added, and the opening's lines in the log: "Read it as numbers…" with
 * the column added, "Read it differently…" with the dates' field focused
 * (`openReadEditor`). At a wide page a popover under the file's name,
 * where the board draws it; at a phone a sheet, as the group editor's
 * (Read 8). Read again gives the table focus; Escape, Cancel, or a press
 * outside gives it back where the editor was opened from. Another file
 * closes it, and so does find opening over it.
 */

import { Drawer } from '@base-ui/react/drawer';
import { Menu } from '@base-ui/react/menu';
import { Popover } from '@base-ui/react/popover';
import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { act, appNow, canvasKeys, getFind, subscribeFind } from './core.ts';
import { Badge, Icon } from './icons.tsx';
import { usePhone } from './log.tsx';
import type { FrameState, ReadEditor, ReadSettings } from './state.ts';
import { QUIET } from './toolbar.tsx';

/** What opens it: a column added to a list, or the dates' field to focus;
 *  `back` where Escape gives focus. */
export interface ReadAsk {
  add?: { column: string; as: 'text' | 'numbers' };
  focus?: 'dates';
}

interface Open extends ReadAsk {
  back: HTMLElement | null;
  seq: number;
}

let open: Open | null = null;
let opened = 0;
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const getOpen = () => open;
function setOpen(next: Omit<Open, 'seq'> | null): void {
  open = next && { ...next, seq: ++opened };
  for (const listener of listeners) listener();
}

/** Opens the editor, `ask` saying with what; Escape gives focus `back`
 *  (the element focused now where none is given). */
export function openReadEditor(ask: ReadAsk = {}, back?: HTMLElement | null): void {
  const focused = typeof document === 'undefined' ? null : document.activeElement;
  setOpen({ ...ask, back: back !== undefined ? back : focused instanceof HTMLElement ? focused : null });
}

/** The id of the file's name in the top bar, which the wide editor hangs
 *  from. */
export const FILE_MENU = 'file-menu';

/** A row of choices, one pressed (`null`: none, a delimiter the editor
 *  can't name, a file with no date column). A radio group as a keyboard
 *  meets one: one stop for Tab (the choice in effect, else the first), the
 *  arrows choosing the next or the one before, round the ends. */
function Choices<T extends string>({ label, value, items, big, onChange }: { label: string; value: T | null; items: { value: T; label: string }[]; big: boolean; onChange: (value: T) => void }) {
  const at = Math.max(0, items.findIndex((item) => item.value === value));
  const step = (event: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!by) return;
    event.preventDefault();
    const next = (at + by + items.length) % items.length;
    const to = items[next];
    if (to) onChange(to.value);
    (event.currentTarget.children[next] as HTMLElement | undefined)?.focus();
  };
  return (
    <div role="radiogroup" aria-label={label} onKeyDown={step} className="flex gap-0.5 rounded-[7px] border border-border bg-background p-0.5">
      {items.map((item, i) => {
        const on = item.value === value;
        return (
          <button
            key={item.value}
            type="button"
            role="radio"
            aria-checked={on}
            tabIndex={i === at ? 0 : -1}
            data-choice={item.value}
            onClick={() => onChange(item.value)}
            className={`flex-1 cursor-pointer rounded-[5px] whitespace-nowrap outline-none focus-visible:shadow-[0_0_0_1px_var(--accent)] ${big ? 'h-9 text-[13px]' : 'h-[26px] text-[12.5px]'} ${on ? 'bg-surface-active font-medium text-foreground' : 'text-foreground-muted hover:text-foreground'}`}
          >
            {item.label}
          </button>
        );
      })}
    </div>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={label} className="flex flex-col gap-1.5">
      <span className="text-[12.5px] font-medium text-foreground">{label}</span>
      {children}
      {hint && <span className="text-[11.5px] leading-4 text-pretty text-foreground-subtle">{hint}</span>}
    </div>
  );
}

/** A list of columns: each a chip with its type and its remove, then "Add
 *  a column", its menu the columns `offered`. Still (`frozen`) while a new
 *  delimiter or first row is chosen. */
function ColumnList({ label, names, offered, typeOf, frozen, big, onAdd, onRemove }: {
  label: string;
  names: string[];
  offered: string[];
  typeOf: (name: string) => 'text' | 'number' | 'time' | 'boolean';
  frozen: boolean;
  big: boolean;
  onAdd: (name: string) => void;
  onRemove: (name: string) => void;
}) {
  return (
    <div data-read-list={label} aria-disabled={frozen || undefined} className={`flex flex-wrap items-center gap-1.5 ${frozen ? 'opacity-50' : ''}`}>
      {names.map((name) => (
        <span key={name} data-read-column={name} className={`flex items-center gap-1.5 rounded-md border border-accent/40 bg-accent-tint pr-0.5 pl-1.5 text-accent ${big ? 'h-9 text-[13px]' : 'h-[26px] text-[12.5px]'}`}>
          <Badge kind={typeOf(name)} />
          <span className="max-w-[180px] truncate">{name}</span>
          <button
            type="button"
            aria-label={`Take ${name} off ${label}`}
            disabled={frozen}
            onClick={() => onRemove(name)}
            className={`flex cursor-pointer items-center justify-center rounded text-accent hover:bg-surface-raised disabled:cursor-default ${big ? 'size-8' : 'size-5'}`}
          >
            <Icon name="x" size={11} />
          </button>
        </span>
      ))}
      <Menu.Root>
        <Menu.Trigger
          disabled={frozen || offered.length === 0}
          className={`flex cursor-pointer items-center gap-1.5 rounded-md border border-dashed border-border-strong px-2 text-foreground-muted outline-none hover:text-foreground focus-visible:border-accent data-[disabled]:cursor-default data-[disabled]:opacity-60 ${big ? 'h-9 text-[13px]' : 'h-[26px] text-[12.5px]'}`}
        >
          <Icon name="plus" size={12} />
          Add a column
        </Menu.Trigger>
        <Menu.Portal>
          <Menu.Positioner side="bottom" align="start" sideOffset={4} collisionPadding={8} className="z-40 outline-none">
            <Menu.Popup className="max-h-[min(320px,var(--available-height))] min-w-[180px] overflow-y-auto rounded-[10px] border border-border-strong bg-surface p-1 shadow-[0_16px_40px_var(--shadow)] outline-none select-none">
              {offered.map((name) => (
                <Menu.Item
                  key={name}
                  onClick={() => onAdd(name)}
                  className="flex h-[30px] cursor-pointer items-center gap-2 rounded-md px-2 text-[13px] text-foreground outline-none data-[highlighted]:bg-surface-active"
                >
                  <Badge kind={typeOf(name)} />
                  <span className="min-w-0 truncate">{name}</span>
                </Menu.Item>
              ))}
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </div>
  );
}

const DELIMITERS = [
  { value: 'comma', label: 'Comma' },
  { value: 'semicolon', label: 'Semicolon' },
  { value: 'tab', label: 'Tab' },
  { value: 'pipe', label: 'Pipe' },
] as const;
const FIRST_ROWS = [
  { value: 'names', label: 'Column names' },
  { value: 'data', label: 'Data' },
] as const;
const DATES = [
  { value: 'year first', label: 'Year first' },
  { value: 'day first', label: 'Day first' },
  { value: 'month first', label: 'Month first' },
] as const;
/** "As found" is no correction, `null` in the settings. */
const NUMBERS = [
  { value: 'found', label: 'As found' },
  { value: 'decimal point', label: '1,234.56' },
  { value: 'decimal comma', label: '1.234,56' },
] as const;

/** The fields the editor starts on: the reading now, with `ask`'s column
 *  added. */
function startFrom(from: ReadSettings, ask: ReadAsk): ReadSettings {
  const fields = { ...from, as_text: [...from.as_text], as_numbers: [...from.as_numbers] };
  const add = ask.add;
  if (add) {
    // One list a column, as the corrections keep it (`Corrections::found`).
    const [list, other] = add.as === 'text' ? [fields.as_text, fields.as_numbers] : [fields.as_numbers, fields.as_text];
    other.splice(0, other.length, ...other.filter((name) => name !== add.column));
    if (!list.includes(add.column)) list.push(add.column);
  }
  return fields;
}

function Editor({ editor, state, ask, big, title, close }: { editor: ReadEditor; state: FrameState; ask: ReadAsk; big: boolean; title: boolean; close: (byAction: boolean) => void }) {
  // The reading it opened on: the line is what the fields change from it,
  // so a read that ends meanwhile (asked from the bar) is never written
  // back by Read again; the plan applies the line to the reading then.
  const [from] = useState(() => editor.settings);
  const [fields, setFields] = useState<ReadSettings>(() => startFrom(from, ask));
  const anew = fields.delimiter !== from.delimiter || fields.first_row !== from.first_row;
  // While the file would open anew, the columns are the reading's.
  const shown = anew ? { ...fields, as_text: from.as_text, as_numbers: from.as_numbers } : fields;
  const line = appNow()?.read_line(JSON.stringify(from), JSON.stringify(shown)) ?? null;
  const preview = line ? appNow()?.line_preview(line) : undefined;
  const ready = preview?.kind === 'command';
  const fault = line && !ready && preview?.text ? { text: preview.text, error: preview.error } : null;
  const foot = fields.delimiter !== from.delimiter ? editor.anew_delimiter : fields.first_row !== from.first_row ? editor.anew_first_row : editor.cost;
  const typeOf = (name: string) => state.columns.find((column) => column.name === name)?.type ?? 'text';
  const set = (change: Partial<ReadSettings>) => setFields((was) => ({ ...was, ...change }));
  const on = (name: string) => shown.as_text.includes(name) || shown.as_numbers.includes(name);
  const run = () => {
    if (!ready || !line) return;
    act(line);
    close(true);
  };
  return (
    <div data-read-editor className={`flex flex-col ${big ? 'max-h-[calc(100dvh-80px)]' : 'max-h-[calc(100dvh-64px)]'}`}>
      <div className={`flex min-h-0 flex-col gap-3.5 overflow-y-auto ${big ? 'px-4 py-3' : 'px-3 pt-3 pb-3'}`}>
        {title && <Popover.Title className="m-0 text-[13px] font-medium text-foreground">{editor.title}</Popover.Title>}
        <Field label="Delimiter">
          <Choices label="Delimiter" big={big} value={fields.delimiter} items={[...DELIMITERS]} onChange={(delimiter) => set({ delimiter })} />
        </Field>
        <Field label="First row">
          <Choices label="First row" big={big} value={fields.first_row} items={[...FIRST_ROWS]} onChange={(first_row) => set({ first_row })} />
        </Field>
        <Field label="Dates" hint={editor.dates_hint}>
          <Choices label="Dates" big={big} value={fields.dates} items={[...DATES]} onChange={(dates) => set({ dates })} />
        </Field>
        <Field label="Numbers" hint={editor.numbers_hint}>
          <Choices label="Numbers" big={big} value={fields.numbers ?? 'found'} items={[...NUMBERS]} onChange={(numbers) => set({ numbers: numbers === 'found' ? null : numbers })} />
        </Field>
        <Field label="Read as text" hint={anew ? editor.anew_columns : editor.text_hint}>
          <ColumnList
            label="Read as text"
            big={big}
            frozen={anew}
            names={shown.as_text}
            offered={editor.columns.filter((column) => !column.text && !on(column.name)).map((column) => column.name)}
            typeOf={typeOf}
            onAdd={(name) => set({ as_text: [...fields.as_text, name] })}
            onRemove={(name) => set({ as_text: fields.as_text.filter((each) => each !== name) })}
          />
        </Field>
        <Field label="Read as numbers" hint={anew ? editor.anew_columns : editor.as_numbers_hint}>
          <ColumnList
            label="Read as numbers"
            big={big}
            frozen={anew}
            names={shown.as_numbers}
            offered={editor.columns.filter((column) => column.text && !on(column.name)).map((column) => column.name)}
            typeOf={typeOf}
            onAdd={(name) => set({ as_numbers: [...fields.as_numbers, name] })}
            onRemove={(name) => set({ as_numbers: fields.as_numbers.filter((each) => each !== name) })}
          />
        </Field>
      </div>
      {fault && (
        <span role="status" data-read-fault className={`border-t border-border px-3 py-2 text-[11.5px] leading-4 text-pretty ${fault.error ? 'text-error' : 'text-foreground-muted'}`}>
          {fault.text}
        </span>
      )}
      <span data-read-cost className="border-t border-border px-3 py-2.5 text-[11.5px] leading-4 text-pretty text-foreground-muted">
        {foot}
      </span>
      <div className="flex flex-col gap-2 border-t border-border bg-background py-2 pr-2 pl-3">
        <div className="flex items-center justify-between gap-2">
          <span data-line className="min-w-0 font-mono text-[11.5px] leading-4 [overflow-wrap:anywhere] text-foreground-muted">
            {line ?? ''}
          </span>
          <div className="flex shrink-0 items-center gap-1.5">
            <button type="button" onClick={() => close(false)} className={`${QUIET} ${big ? 'h-9' : ''}`}>
              Cancel
            </button>
            <button
              type="button"
              data-read-run
              aria-disabled={!ready}
              onClick={run}
              className={`cursor-pointer rounded-md bg-accent-fill px-3 text-[12.5px] font-semibold text-accent-on aria-disabled:cursor-default aria-disabled:opacity-50 ${big ? 'h-9' : 'h-[26px]'}`}
            >
              Read again
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

/** Where focus goes as it opens: the dates' choice in effect (or their
 *  first) where the dates' field was asked for, else the first control. */
function firstFocus(current: Open): HTMLElement | boolean {
  if (current.focus !== 'dates') return true;
  const dates = document.querySelector<HTMLElement>('[data-read-popup] [role="radiogroup"][aria-label="Dates"]');
  return dates?.querySelector<HTMLElement>('[aria-checked="true"]') ?? dates?.querySelector<HTMLElement>('[role="radio"]') ?? true;
}

/** At a wide page: a popover under the file's name (Read 2). Keeps
 *  drawing as its closing plays, then clears the store. */
function Wide({ current, editor, state }: { current: Open; editor: ReadEditor; state: FrameState }) {
  const [shownNow, setShown] = useState(true);
  const acted = useRef(false);
  const close = (byAction: boolean) => {
    acted.current = byAction;
    setShown(false);
  };
  const anchor = typeof document === 'undefined' ? null : document.getElementById(FILE_MENU);
  return (
    <Popover.Root open={shownNow} onOpenChange={setShown} onOpenChangeComplete={(now) => now || (getOpen()?.seq === current.seq && setOpen(null))}>
      <Popover.Portal>
        <Popover.Positioner anchor={anchor} side="bottom" align="start" sideOffset={6} collisionPadding={8} className="z-20 outline-none">
          <Popover.Popup
            data-read-popup
            initialFocus={() => firstFocus(current)}
            finalFocus={() => (getFind() ? false : acted.current ? canvasKeys() : current.back?.isConnected ? current.back : canvasKeys())}
            className="w-[420px] max-w-[calc(100vw-16px)] overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none select-none"
          >
            <Editor editor={editor} state={state} ask={current} big={false} title close={close} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** At a phone: a sheet from the bottom over a scrim, headed "Read it
 *  differently" with its Close (Read 8). */
function Sheet({ current, editor, state }: { current: Open; editor: ReadEditor; state: FrameState }) {
  const [shownNow, setShown] = useState(true);
  const acted = useRef(false);
  const close = (byAction: boolean) => {
    acted.current = byAction;
    setShown(false);
  };
  return (
    <Drawer.Root open={shownNow} onOpenChange={setShown} onOpenChangeComplete={(now) => now || (getOpen()?.seq === current.seq && setOpen(null))}>
      <Drawer.Portal>
        <Drawer.Backdrop className="fixed inset-0 z-[25] bg-[var(--scrim)] transition-opacity duration-200 data-[ending-style]:opacity-0 data-[starting-style]:opacity-0" />
        <Drawer.Viewport className="fixed inset-0 z-[26] flex items-end">
          <Drawer.Popup
            data-read-popup
            aria-label="Read it differently"
            initialFocus={() => firstFocus(current)}
            finalFocus={() => (getFind() ? false : acted.current ? canvasKeys() : true)}
            className="max-h-[calc(100dvh-24px)] w-full overflow-hidden rounded-t-[14px] border-t border-border-strong bg-surface pb-[env(safe-area-inset-bottom)] shadow-[0_-12px_32px_var(--shadow)] outline-none select-none [transform:translateY(var(--drawer-swipe-movement-y))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] motion-reduce:transition-none"
          >
            <div aria-hidden="true" className="flex h-3.5 items-center justify-center">
              <span className="h-1 w-9 rounded-sm bg-border-strong" />
            </div>
            <Drawer.Content>
              <div className="flex h-10 items-center justify-between border-b border-border pr-1.5 pl-4">
                <Drawer.Title className="m-0 text-[13.5px] font-medium text-foreground">Read it differently</Drawer.Title>
                <button type="button" aria-label="Close" onClick={() => close(false)} className="flex size-9 cursor-pointer items-center justify-center rounded-md text-foreground-subtle hover:bg-surface-raised hover:text-foreground">
                  <Icon name="x" size={14} />
                </button>
              </div>
              <Editor editor={editor} state={state} ask={current} big title={false} close={close} />
            </Drawer.Content>
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}

/** The editor while it's open, at either size, over a CSV alone. Another
 *  file closes it, and so does find opening over it. */
export function ReadEditorView({ state }: { state: FrameState }) {
  const phone = usePhone();
  const current = useSyncExternalStore(subscribe, getOpen, () => null);
  const opening = state.log.entries[0]?.id ?? null;
  useEffect(() => setOpen(null), [opening]);
  useEffect(() => subscribeFind(() => getFind() && getOpen() && setOpen(null)), []);
  const editor = state.file?.editor;
  if (!current || !editor) return null;
  return phone ? <Sheet key={current.seq} current={current} editor={editor} state={state} /> : <Wide key={current.seq} current={current} editor={editor} state={state} />;
}

/** What a screen reader hears of a read again (`docs/DECISIONS.md`,
 *  "Scope", 2026-12-08, "A read again's edges"): its start, the haze's
 *  line; its end, the read's lines in its log entry; a stop or a failure,
 *  the notice said as it ended. Every word the app's. One polite region,
 *  each news a new node, so the same words twice are heard twice. */
export function ReadNews({ state }: { state: FrameState }) {
  const reading = state.recovery?.state === 'correcting';
  // As the read began: whether one was under way, the notice then, and the
  // newest entry (the read's own step is written just before it begins).
  const was = useRef<{ reading: boolean; notice: number | null; entry: number }>({ reading: false, notice: null, entry: Infinity });
  const [news, setNews] = useState({ text: '', seq: 0 });
  const notice = state.notice?.id ?? null;
  useEffect(() => {
    const before = was.current;
    const newest = state.log.entries.reduce((most, each) => Math.max(most, each.id), -1);
    was.current = reading && before.reading ? before : { reading, notice, entry: newest };
    if (reading === before.reading) return;
    let text = '';
    if (reading && state.recovery) text = `${state.recovery.label} ${state.recovery.note}`;
    else if (!reading && state.notice && notice !== before.notice) text = state.notice.text;
    else if (!reading) {
      // This read's lines alone: an earlier read's entry is never said
      // again (a stop of DuckDB mid-read, a read with no lines of its own).
      const entry = [...state.log.entries].reverse().find((each) => each.id >= before.entry && each.read.length > 0);
      text = entry ? entry.read.join(' ') : '';
    }
    if (text) setNews((last) => ({ text, seq: last.seq + 1 }));
  });
  return (
    <div role="status" data-read-news className="sr-only">
      <span key={news.seq}>{news.text}</span>
    </div>
  );
}
