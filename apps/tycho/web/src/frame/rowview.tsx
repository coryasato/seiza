/**
 * The row detail view, the right panel's Row tab, as the design canvas's
 * Row 1 to 4 and Frame C draw it (`docs/DECISIONS.md`, "Scope",
 * 2026-11-20, "The row detail view always shows the active cell's row"):
 * its head "Row 7 of 38,112" with Previous row and Next row (they move the
 * table's selection, `App.select`) and Copy the row; then every column a
 * field in the view's order, hidden ones included and marked, the active
 * cell's field in the accent. A field under the pointer or in focus shows
 * Copy this value and its menu (Copy alone until the filters, Row 2); long
 * text is cut at eight lines with "Show all N characters" (Row 3), and one
 * shown whole has "Show less" in its place, in view as it scrolls by; with
 * nothing selected the tab says so (Row 4).
 *
 * A nested value is read whole beside the row and drawn as a tree
 * (`nested.tsx`; Nested 1 to 8). The row before stays drawn, faded, until the
 * new row's values are in and either its trees are too or `WAIT` has passed
 * since the ask; past it each nested field says "Reading…" in one line, and
 * its tree lands closed in that line. A value with no tree keeps its text,
 * the crate's lines and the row's one press under it.
 *
 * One state: the tab follows the table's active cell (`FrameState.active`),
 * its values read from the app (`App.row`: the page the table holds, or
 * that one row read alone). The values and the field names are the text;
 * the head and the buttons are chrome, never selected, so select-all in the
 * tab (`log.tsx`'s `panelKeys`) takes the fields alone.
 *
 * Focus: opened by Enter, the popover's "Focus row in panel", or the cell
 * menu's, the active cell's field takes it once drawn (`core.ts`,
 * `openRow`, `takeRowFocus`); opened by a double press it stays on the
 * table (`docs/DECISIONS.md`, "Scope", 2026-11-25). Tab moves between the
 * fields and their buttons.
 */

import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { flushSync } from 'react-dom';
import { copyRowText, dropRowFocus, getFieldCopy, getRowFocusAsks, letGoRow, nestedLevel, nestedText, readNested, rowNested, rowValues, selectCell, subscribeFieldCopy, subscribeRowFocus, takeRowFocus } from './core.ts';
import { Badge, Icon, type IconName } from './icons.tsx';
import { closeFieldMenuOff, openFieldMenu, useFieldMenu } from './menus.tsx';
import { type DrawnLevel, type DrawnRow, levelKey, openInside, OwnCount, Reading, ShowLess, Tree, type TreePresses, twistsOf } from './nested.tsx';
import type { FrameState, NestedLevel, NestedValue, NestedValues, RowValues } from './state.ts';

type Field = RowValues['fields'][number];

/** The one wait of a row's trees, from its ask, in milliseconds. */
const WAIT = 100;

const count = (n: number): string => n.toLocaleString('en-US');

/** Eight lines of the value's 18 px. */
const LONG_HEIGHT = 8 * 18;

const iconButton = 'flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-muted select-none hover:bg-surface-raised hover:text-foreground aria-disabled:cursor-default aria-disabled:opacity-40 aria-disabled:hover:bg-transparent';
const smallButton = 'flex size-5 shrink-0 cursor-pointer items-center justify-center rounded text-foreground-muted select-none hover:bg-surface-active hover:text-foreground aria-expanded:bg-surface-active aria-expanded:text-foreground';

/** A copy button: its icon a check for a moment once the browser wrote
 *  it, or an x where it couldn't. A field's says its menu's copies too
 *  (`field`: `core.ts`'s `copyField`). */
function CopyButton({ label, run, className, size = 14, field }: { label: string; run: () => Promise<boolean>; className: string; size?: number; field?: { row: number; column: number } }) {
  const [done, setDone] = useState<'copied' | 'failed' | null>(null);
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(null), 1200);
    return () => clearTimeout(timer);
  }, [done]);
  const menuCopy = useSyncExternalStore(subscribeFieldCopy, getFieldCopy, () => null);
  const heard = useRef(menuCopy?.seq ?? 0);
  useEffect(() => {
    if (!menuCopy || menuCopy.seq === heard.current) return;
    heard.current = menuCopy.seq;
    if (field && menuCopy.row === field.row && menuCopy.column === field.column) setDone(menuCopy.ok ? 'copied' : 'failed');
  }, [menuCopy, field?.row, field?.column]);
  const icon: IconName = done === 'copied' ? 'check' : done === 'failed' ? 'x' : 'copy';
  const title = done === 'copied' ? 'Copied' : done === 'failed' ? "Couldn't copy" : label;
  return (
    <button type="button" aria-label={label} title={title} data-done={done ?? undefined} onClick={() => void run().then((ok) => setDone(ok ? 'copied' : 'failed'))} className={className}>
      <Icon name={icon} size={size} />
    </button>
  );
}

/** Scrolls `list` the least distance that shows `field`, its top first
 *  when it's taller than the list; never the page or a sheet around it, as
 *  `scrollIntoView` may. */
function keepInSight(list: HTMLElement, field: HTMLElement): void {
  const outer = list.getBoundingClientRect();
  const inner = field.getBoundingClientRect();
  if (inner.top < outer.top) list.scrollTop -= outer.top - inner.top;
  else if (inner.bottom > outer.bottom) list.scrollTop += Math.min(inner.bottom - outer.bottom, inner.top - outer.top);
}

/** `field`'s top back in sight, where what was shut above left the list
 *  scrolled past it: `list` alone moves. */
function backToTop(list: HTMLElement | null, field: HTMLElement | null): void {
  if (!list || !field) return;
  const over = list.getBoundingClientRect().top - field.getBoundingClientRect().top;
  if (over > 0) list.scrollTop -= over;
}

/** A nested value with no tree: what is said under its text, and the row's
 *  press. */
type NoTree = Extract<NestedValue, { kind: 'text' }>;

/** A value: NULL as NULL; long text cut at eight lines with Show all; a
 *  nested one with no tree, its lines and the row's press under it. */
function Value({ field, noTree, asking, onRead }: { field: Field; noTree: NoTree | null; asking: boolean; onRead: (bytes: number | undefined) => void }) {
  const text = useRef<HTMLDivElement>(null);
  const [cut, setCut] = useState(false);
  const [open, setOpen] = useState(false);
  // Measured again whenever the field's width changes (a phone turned, the
  // sheet settling, the type loading after the first frame).
  useLayoutEffect(() => {
    const node = text.current;
    if (!node) return;
    const measure = () => setCut(node.scrollHeight > LONG_HEIGHT + 1);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [field.value]);
  if (field.value === null) return <div className="text-[11px] leading-[18px] tracking-[0.04em] text-foreground-subtle">NULL</div>;
  // The app gives at most 10,000 characters of a value; Copy this value
  // copies all of it.
  const partial = field.length > [...field.value].length;
  return (
    <>
      <div
        ref={text}
        style={open ? undefined : { maxHeight: LONG_HEIGHT }}
        className="overflow-hidden text-[13px] leading-[18px] whitespace-pre-wrap text-foreground tabular-nums [overflow-wrap:anywhere]"
      >
        {field.value}
      </div>
      {cut && !open && (
        <button
          type="button"
          data-show-all
          onClick={(event) => {
            const field = event.currentTarget.closest('[data-field]');
            settle(() => setOpen(true), () => field?.querySelector<HTMLElement>('[data-show-less]'));
          }}
          className="mt-0.5 flex h-[22px] cursor-pointer items-center gap-1 self-start text-xs text-accent select-none"
        >
          <Icon name="chevd" size={11} />
          <span>{field.cut ? `Show the first ${count(field.length)} characters` : `Show all ${count(field.length)} characters`}</span>
        </button>
      )}
      {cut && open && (
        <ShowLess
          onPress={(button) => {
            const field = button.closest<HTMLElement>('[data-field]');
            settle(() => setOpen(false), () => field?.querySelector<HTMLElement>('[data-show-all]'));
            backToTop(field?.parentElement ?? null, field);
          }}
        />
      )}
      {field.cut && !noTree && (
        <div className="text-[11px] leading-4 text-foreground-subtle select-none">
          The first {count(field.length)} characters of a longer value. Copy this value copies these {count(field.length)}.
        </div>
      )}
      {noTree?.lines.map((line, i) => (
        <div key={i} data-nested-line className={`text-[11px] leading-4 text-pretty select-none ${line.error ? 'text-error' : 'text-foreground-subtle'}`}>
          {line.text}
        </div>
      ))}
      {noTree?.press && (
        <button
          type="button"
          data-nested-press
          aria-disabled={asking || undefined}
          onClick={() => !asking && onRead(noTree.press!.bytes)}
          className="mt-1 h-[26px] cursor-pointer self-start rounded-[5px] border border-border-strong px-2 text-[11.5px] text-foreground outline-none select-none hover:bg-surface-active focus-visible:shadow-[0_0_0_2px_var(--accent)] aria-disabled:cursor-default aria-disabled:opacity-50"
        >
          {noTree.press.label}
        </button>
      )}
      {open && partial && (
        <div className="text-[11px] leading-4 text-foreground-subtle select-none">
          The first {count([...field.value].length)} of {count(field.length)} characters. Copy this value copies all of them.
        </div>
      )}
    </>
  );
}

/** Commits `change` at once. A press that goes with it (its button drawn no
 *  longer) would drop its focus to the page: `to` takes it. */
function settle(change: () => void, to: () => HTMLElement | null | undefined): void {
  const had = document.activeElement;
  flushSync(change);
  if (had instanceof HTMLElement && had !== document.body && !had.isConnected) to()?.focus({ preventScroll: true });
}

/** The field a press is in, once it's gone. */
const fieldOf = (list: HTMLElement | null, column: number): HTMLElement | null => list?.querySelector<HTMLElement>(`[data-field="${column}"]`) ?? null;

function FieldRow({ field, drawn, view, presses, onRead, active, menu }: { field: Field; drawn: DrawnRow; view: string; presses: TreePresses; onRead: (bytes: number | undefined) => void; active: boolean; menu: boolean }) {
  const { rows, row } = drawn.values;
  // The value when the tab holds it whole: a copy writes it at once where
  // a browser has no ClipboardItem (`core.ts`'s `copyRowText`). One read
  // whole is copied as JSON, which only the app has.
  const known = !field.whole && field.value !== null && field.length === [...field.value].length ? field.value : null;
  const nested = field.whole ? drawn.nested?.fields.find((other) => other.index === field.index)?.value : undefined;
  return (
    <div
      data-field={field.index}
      data-active={active || undefined}
      tabIndex={0}
      role="group"
      aria-label={`${field.drawn}${field.hidden ? ', hidden in the table' : ''}`}
      className={`group flex flex-col gap-[3px] border-b border-border-subtle pt-[7px] pr-2 pb-2 pl-3 outline-none focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] ${
        active ? 'bg-accent-tint shadow-[inset_2px_0_0_var(--accent)] focus-visible:shadow-[inset_2px_0_0_var(--accent),inset_0_0_0_1px_var(--accent)]' : menu ? 'bg-surface-raised' : 'hover:bg-surface-raised focus-within:bg-surface-raised'
      }`}
    >
      <div className="flex h-5 items-center gap-1.5">
        <Badge kind={field.type} />
        <span className="min-w-0 truncate text-[11.5px] text-foreground-muted">{field.drawn}</span>
        {field.hidden && <span className="shrink-0 text-[10.5px] whitespace-nowrap text-foreground-subtle select-none">hidden in the table</span>}
        {field.shown && <span data-drawn-as className="min-w-0 shrink-[100] overflow-hidden text-[10.5px] text-ellipsis whitespace-pre text-foreground-subtle select-none">drawn as {field.shown}</span>}
        <span className="flex-1" />
        {nested?.kind === 'tree' && <OwnCount drawn={drawn} view={view} column={field.index} name={field.drawn} presses={presses} />}
        <div className={`flex shrink-0 items-center gap-0.5 ${menu ? '' : 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 has-[[data-done]]:opacity-100 [@media(hover:none)]:opacity-100'}`}>
          <CopyButton label="Copy this value" run={() => copyRowText(rows, row, field.index, known)} field={{ row, column: field.index }} className={smallButton} size={12} />
          <button
            type="button"
            aria-label={`${field.drawn}'s menu`}
            aria-haspopup="menu"
            aria-expanded={menu}
            onClick={(event) => openFieldMenu({ index: field.index, rows, row, value: field.value, known, cut: field.cut, anchor: event.currentTarget })}
            className={smallButton}
          >
            <Icon name="more" size={12} />
          </button>
        </div>
      </div>
      {isReading(field, drawn.nested) ? (
        <Reading />
      ) : nested?.kind === 'tree' ? (
        <Tree drawn={drawn} view={view} column={field.index} name={field.drawn} presses={presses} />
      ) : (
        // Keyed by its row: an opened value closes on another row.
        <Value key={row} field={field} noTree={nested?.kind === 'text' ? nested : null} asking={drawn.asking} onRead={onRead} />
      )}
    </div>
  );
}

const sameRow = (a: RowValues, b: RowValues): boolean => a.rows === b.rows && a.row === b.row;

/** A row's nested values, with each level drawn with them: a value's own,
 *  and those the visitor left open inside it. */
async function readTrees(read: Promise<NestedValues | null>, open: Map<string, boolean>): Promise<{ nested: NestedValues; levels: Map<string, NestedLevel> } | null> {
  const nested = await read;
  if (!nested) return null;
  const levels = new Map<string, NestedLevel>();
  await Promise.all(
    nested.fields.map(async ({ index, value }) => {
      if (value.kind !== 'tree') return;
      levels.set(levelKey(index, []), value.level);
      await openInside(nested, index, [], value.level, open, levels);
    }),
  );
  return { nested, levels };
}
type Trees = NonNullable<Awaited<ReturnType<typeof readTrees>>>;

const NO_TREES = { nested: null, levels: new Map<string, NestedLevel>(), texts: new Map(), shut: new Set<number>(), asking: false } satisfies Omit<DrawnRow, 'values'>;

/** Whether `field` says "Reading…": its nested value isn't in yet. */
const isReading = (field: Field, nested: NestedValues | null): boolean => field.whole === true && !nested?.fields.some((other) => other.index === field.index);

/** `drawn`'s columns that say "Reading…" for the row `values` is. */
const readingIn = (drawn: DrawnRow | null, values: RowValues): number[] =>
  drawn && sameRow(drawn.values, values) ? drawn.values.fields.filter((field) => isReading(field, drawn.nested)).map((field) => field.index) : [];

/** `values` with `trees`, over what's drawn: the same row read again (a
 *  column hidden) keeps what was opened in it, and a tree whose field says
 *  "Reading…" lands closed in that line, whichever ask it answers. */
function landed(drawn: DrawnRow | null, values: RowValues, trees: Trees): DrawnRow {
  const same = drawn?.nested && sameRow(drawn.values, values) ? drawn : null;
  return {
    values,
    nested: trees.nested,
    levels: same ? new Map([...trees.levels, ...same.levels]) : trees.levels,
    texts: same ? same.texts : new Map(),
    shut: new Set([...(same?.shut ?? []), ...readingIn(drawn, values)]),
    asking: false,
  };
}

/** What a screen reader hears of nested values that came after their row:
 *  that they're in, and why one has no tree, by its column's name; where
 *  none has, or the row waits for its press, the reason alone. */
function lateWords(values: RowValues, nested: NestedValues): string {
  const row = `Row ${count(nested.row + 1)}`;
  const said = (value: NestedValue): string => (value.kind === 'text' ? value.lines.map((line) => line.text).join(' ') : '');
  const press = nested.fields.find(({ value }) => value.kind === 'text' && value.press);
  if (press) return `${row}: ${said(press.value)}`;
  const why = nested.fields.filter(({ value }) => said(value)).map(({ index, value }) => `${values.fields.find((field) => field.index === index)?.drawn ?? ''}: ${said(value)}`);
  if (why.length === nested.fields.length && why.length > 0) return `${row}, ${why.join(' ')}`;
  return [`${row}’s nested values are read.`, ...why].join(' ');
}

/** The tab's body, while a file is open. */
export function RowView({ state }: { state: FrameState }) {
  const active = state.active;
  const rows = state.rowCount;
  const [drawn, setDrawn] = useState<DrawnRow | null>(null);
  const values = drawn?.values ?? null;
  /** Said once by the live region: nested values that came late. */
  const [said, setSaid] = useState('');
  /** The row last asked for, and whether its read failed. */
  const [read, setRead] = useState<{ row: number; failed: boolean } | null>(null);
  const fields = useRef<HTMLDivElement>(null);
  const menu = useFieldMenu();
  const focusAsks = useSyncExternalStore(subscribeRowFocus, getRowFocusAsks, () => 0);
  // A file's opening is its log's first entry (`menus.tsx`'s rule).
  const opening = state.log.entries[0]?.id ?? null;
  // What the view is, for the fields: their order, types, and hidden
  // flags (a CSV's column widened to text reads its row again). The
  // frame's `columns` is a new array at every publish, so it's compared by
  // this, not by itself.
  const viewKey = state.columns.map((column) => `${column.index}:${column.dataType}${column.hidden ? ':h' : ''}`).join(',');
  // What the visitor opened in a tree is kept while this is the same.
  const treesOf = `${opening}:${state.views.find((view) => view.current)?.id ?? ''}`;
  // Read again when the row, the view, the rows shown (another view's
  // table, or its rows replaced: `state.rows`), or the file changes; an
  // answer that comes after the next ask is dropped. A read failed is said.
  useEffect(() => {
    // A field's menu on another row closes: its Copy would copy that row.
    closeFieldMenuOff(active?.row ?? null);
    setSaid('');
    if (!active) {
      setDrawn(null);
      return;
    }
    // An ask for focus at another row is stale now (Enter, then an arrow
    // before its row came).
    dropRowFocus(active.row);
    setRead({ row: active.row, failed: false });
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const asked = performance.now();
    void (async () => {
      const next = await rowValues(active.row);
      if (!live) return;
      setRead({ row: active.row, failed: next === null });
      if (!next) return;
      if (!next.fields.some((field) => field.whole)) {
        setDrawn({ values: next, ...NO_TREES });
        return;
      }
      const reading = readTrees(rowNested(next.rows, next.row), twistsOf(treesOf));
      const waited = new Promise<'late'>((resolve) => {
        timer = setTimeout(() => resolve('late'), Math.max(0, asked + WAIT - performance.now()));
      });
      const first = await Promise.race([reading, waited]);
      if (!live) return;
      if (first && first !== 'late') {
        // The same row asked again while it still said "Reading…".
        const late = readingIn(now.current.drawn, next).length > 0;
        setDrawn((drawn) => landed(drawn, next, first));
        if (late) setSaid(lateWords(next, first.nested));
        return;
      }
      setDrawn((drawn) => (drawn && sameRow(drawn.values, next) ? { ...drawn, values: next } : { values: next, ...NO_TREES }));
      const trees = await reading;
      if (!live || !trees) return;
      const late = readingIn(now.current.drawn, next).length > 0;
      setDrawn((drawn) => landed(drawn, next, trees));
      if (late) setSaid(lateWords(next, trees.nested));
    })();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [active?.row, viewKey, state.rows, opening]);
  // Its reads aren't wanted once the row is left or the tab closed: what
  // was read of it goes, and one a remote file's row holds for the press
  // leaves the ask in the table's place. Not where the same row is read
  // again (a column hidden), which keeps its nested values. (React runs
  // this before the next row's ask above.)
  useEffect(() => letGoRow, [active?.row, state.rows, opening]);
  // The tab opened on a row says which, once its values are in: moving on
  // from there, the readout says each cell and its row (`summary.tsx`).
  const told = useRef(false);
  useEffect(() => {
    if (!values || told.current) return;
    told.current = true;
    setSaid((said) => said || `Row ${count(values.row + 1)} of ${count(rows)}`);
  }, [values]);
  // The row drawn, for a press's answer: one to a row left since changes
  // nothing.
  const now = useRef<{ drawn: DrawnRow | null; treesOf: string }>({ drawn, treesOf });
  now.current = { drawn, treesOf };
  const presses = useMemo<TreePresses>(() => {
    /** Presses out, by their level's or text's key: one answers once, and a
     *  twist pressed again takes its press back. */
    const out = new Set<string>();
    const change = (values: RowValues, to: (drawn: DrawnRow) => DrawnRow) => setDrawn((drawn) => (drawn && sameRow(drawn.values, values) ? to(drawn) : drawn));
    /** The line, the numbers, or the text a press added to takes the focus
     *  its button had, so Tab and a screen reader go on from there. */
    const goOn = (had: boolean, to: Element | null | undefined) => {
      if (!had || !(to instanceof HTMLElement)) return;
      to.tabIndex = -1;
      to.focus({ preventScroll: true });
    };
    const pressed = () => document.activeElement?.hasAttribute('data-nested-more') ?? false;
    return {
      twist(column, path, open) {
        const { drawn, treesOf } = now.current;
        if (!drawn) return;
        const { values } = drawn;
        const kept = twistsOf(treesOf);
        const key = levelKey(column, path);
        const own = path.length === 0;
        const show = (levels: Map<string, NestedLevel> | null) => {
          kept.set(key, open);
          const to = () => fieldOf(fields.current, column)?.querySelector<HTMLElement>('[data-twist=own]');
          settle(
            () =>
              change(values, (drawn) => {
                const shut = new Set(drawn.shut);
                if (own) shut.delete(column);
                return { ...drawn, shut, levels: levels ? new Map([...levels, ...drawn.levels]) : drawn.levels };
              }),
            own ? to : () => null,
          );
        };
        if (out.delete(key)) return;
        const held = drawn.levels.get(key);
        if (!open) {
          show(null);
          return;
        }
        out.add(key);
        void (async () => {
          const level = held ?? (await nestedLevel(values.rows, values.row, column, path, 0));
          const levels = new Map<string, NestedLevel>();
          if (level) {
            levels.set(key, level);
            await openInside(values, column, path, level, kept, levels, drawn.levels);
          }
          if (!out.delete(key) || !level) return;
          show(levels);
        })();
      },
      more(column, path, from) {
        const { drawn, treesOf } = now.current;
        const key = levelKey(column, path);
        const level = drawn?.levels.get(key);
        const press = `${key}+`;
        if (!drawn || !level || out.has(press)) return;
        const { values } = drawn;
        out.add(press);
        void (async () => {
          const next = await nestedLevel(values.rows, values.row, column, path, level.lines.length);
          const levels = new Map<string, DrawnLevel>();
          if (next) await openInside(values, column, path, next, twistsOf(treesOf), levels, drawn.levels);
          out.delete(press);
          if (!next) return;
          const had = pressed();
          flushSync(() =>
            change(values, (drawn) => {
              levels.set(key, { ...level, lines: [...level.lines, ...next.lines], more: next.more, first: level.first ?? level });
              return { ...drawn, levels: new Map([...drawn.levels, ...levels]) };
            }),
          );
          goOn(had, level.what === 'numbers' ? from : from?.children[level.lines.length]);
        })();
      },
      text(column, path, from) {
        const { drawn } = now.current;
        const key = levelKey(column, path);
        if (!drawn || out.has(key)) return;
        const { values } = drawn;
        out.add(key);
        void nestedText(values.rows, values.row, column, path).then((text) => {
          out.delete(key);
          if (!text) return;
          const had = pressed();
          flushSync(() => change(values, (drawn) => ({ ...drawn, texts: new Map(drawn.texts).set(key, text) })));
          goOn(had, from);
        });
      },
      less(column, path) {
        const { drawn } = now.current;
        if (!drawn) return;
        const key = levelKey(column, path);
        const field = fieldOf(fields.current, column);
        settle(
          () =>
            change(drawn.values, (drawn) => {
              const texts = new Map(drawn.texts);
              texts.delete(key);
              const first = drawn.levels.get(key)?.first;
              return { ...drawn, texts, levels: first ? new Map(drawn.levels).set(key, first) : drawn.levels };
            }),
          () => field,
        );
        backToTop(fields.current, field);
      },
      collapse(column) {
        const { drawn, treesOf } = now.current;
        if (!drawn) return;
        const kept = twistsOf(treesOf);
        const own = levelKey(column, []);
        for (const [key, open] of kept) if (open && key !== own && key.startsWith(`${column}:`)) kept.set(key, false);
        const field = fieldOf(fields.current, column);
        settle(
          () => change(drawn.values, (drawn) => ({ ...drawn })),
          () => field?.querySelector<HTMLElement>('[data-twist=own]'),
        );
        backToTop(fields.current, field);
      },
    };
  }, []);
  // The row's press under a nested value with no tree: "Read about 22 MB",
  // which allows the bytes it names, or "Try again".
  const readWhole = useMemo(
    () => (bytes: number | undefined) => {
      const { drawn, treesOf } = now.current;
      if (!drawn || drawn.asking) return;
      const { values } = drawn;
      const still = () => now.current.drawn !== null && sameRow(now.current.drawn.values, values);
      setDrawn({ ...drawn, asking: true });
      setSaid('');
      void readTrees(readNested(values.rows, values.row, bytes), twistsOf(treesOf)).then((trees) => {
        if (!still()) return;
        const field = document.activeElement?.closest<HTMLElement>('[data-field]');
        settle(
          () => setDrawn((drawn) => (!drawn || !sameRow(drawn.values, values) ? drawn : trees ? landed({ ...drawn, levels: new Map(), shut: new Set() }, drawn.values, trees) : { ...drawn, asking: false })),
          () => field,
        );
        if (trees) setSaid(lateWords(values, trees.nested));
      });
    },
    [],
  );
  // The field Enter asked for, once its row is drawn: now if it is, or
  // when its values come.
  useLayoutEffect(() => {
    if (!values) return;
    const column = takeRowFocus(values.row);
    if (column === null) return;
    const field = fields.current?.querySelector<HTMLElement>(`[data-field="${column}"]`);
    field?.focus({ preventScroll: true });
    if (fields.current && field) keepInSight(fields.current, field);
  }, [values, focusAsks]);
  // The active field kept in sight as the selection moves to another row
  // or along it; not when the same row is read again (a hide, a type
  // widened), which would undo the visitor's own scroll in the tab.
  const kept = useRef<string | null>(null);
  // The fields' list is drawn anew (scrolled to its top) after "No row
  // selected", and another file's is another list: the field is brought
  // into sight again then, even for the same row and column.
  useLayoutEffect(() => {
    kept.current = null;
  }, [opening, active === null]);
  // A field's menu opened on the last row's fields, shown faded while the
  // next row's read, closes once they're drawn.
  useEffect(() => {
    if (values) closeFieldMenuOff(values.row);
  }, [values]);
  useLayoutEffect(() => {
    if (!values || !active) return;
    const key = `${values.row}:${active.column}`;
    if (kept.current === key) return;
    kept.current = key;
    const field = fields.current?.querySelector<HTMLElement>(`[data-field="${active.column}"]`);
    if (fields.current && field) keepInSight(fields.current, field);
  }, [values, active?.column]);

  if (!active) {
    return (
      <div data-row-empty className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-9 pb-20 text-center select-none">
        <Icon name="rows" size={20} className="text-foreground-subtle" />
        <span className="text-[13px] font-medium text-foreground">No row selected</span>
        <span className="text-xs leading-[17px] text-foreground-subtle">Select a cell and its whole row is here: every column, hidden ones too, and long text in full.</span>
      </div>
    );
  }
  // The last row's fields stay, faded, until the next row's come; with
  // none to show, a line says the row is reading, or that it failed. Rows
  // replaced, or another view's, under the same number are another row.
  const shown = values;
  const stale = !!shown && (shown.row !== active.row || shown.rows !== state.rows);
  const failed = read?.row === active.row && read.failed;
  return (
    <>
      <div className="flex h-[38px] shrink-0 items-center justify-between border-b border-border pr-1.5 pl-3 select-none">
        <div className="flex items-baseline gap-1.5 tabular-nums">
          <span data-row-head className="text-[12.5px] font-medium text-foreground">Row {count(active.row + 1)}</span>
          <span className="text-[11.5px] text-foreground-subtle">of {count(rows)}</span>
        </div>
        <div className="flex items-center gap-0.5">
          {/* aria-disabled, not disabled: a disabled button drops its
              focus to the page, so a keyboard stepping to the first or
              last row would leave the panel. */}
          <button type="button" data-row-step="previous" aria-label="Previous row" title="Previous row" aria-disabled={active.row === 0} onClick={() => active.row > 0 && selectCell(active.row - 1, active.column)} className={iconButton}>
            <Icon name="up" />
          </button>
          <button type="button" data-row-step="next" aria-label="Next row" title="Next row" aria-disabled={active.row + 1 >= rows} onClick={() => active.row + 1 < rows && selectCell(active.row + 1, active.column)} className={iconButton}>
            <Icon name="down" />
          </button>
          {/* The row as the tab reads it: refused once its rows changed. */}
          <CopyButton label="Copy the row" run={() => copyRowText(shown?.rows ?? '', active.row, null)} className={iconButton} />
        </div>
      </div>
      <div ref={fields} data-select-all id="row-view" aria-label={`Row ${count(active.row + 1)}`} className={`min-h-0 flex-1 overflow-y-auto overscroll-contain select-text ${stale ? 'opacity-60' : ''}`}>
        {failed ? (
          <div data-row-status role="status" className="px-3 py-3 text-xs text-error select-none">
            Couldn&rsquo;t read row {count(active.row + 1)}.
          </div>
        ) : (
          !shown && (
            <div data-row-status role="status" className="px-3 py-3 text-xs text-foreground-subtle select-none">
              Reading row {count(active.row + 1)}&hellip;
            </div>
          )
        )}
        {!failed && shown?.fields.map((field) => (
          <FieldRow key={field.index} field={field} drawn={drawn!} view={treesOf} presses={presses} onRead={readWhole} active={field.index === active.column} menu={menu?.index === field.index && menu.row === shown.row} />
        ))}
      </div>
      <span role="status" data-nested-said className="sr-only">
        {said}
      </span>
    </>
  );
}
