/**
 * The group editor, as Grouping 4 draws it (`docs/DECISIONS.md`, "Scope",
 * 2026-11-27 and 2026-11-29): "One row for each", its keys, a date's or a
 * time's with its period (its list, the one its range suggests first and
 * said, the cycles after a line); "Showing", the count of rows always
 * first and fixed, then the values beside it, each a function and a column
 * it takes; Pivot's part (Pivot 2 and 3): "a column for each value of" a
 * column, a date's or a time's with its period, the line under it saying
 * the columns it will make, and the switch for the cells' shade; what it
 * reads; and its foot, the command it makes, Cancel, and Group, or Pivot
 * with a Pivot column set.
 *
 * Every word and the command are the app's: the periods `App.group_periods`
 * (asked again as the profile reads the key's range: `askProfileFor`), the
 * values' functions and the reads line `App.group_words`, the command
 * `App.group_line`, and whether Group runs the plan's verdict on it read
 * whole (`App.line_preview`), its refusal said under the fields. The Pivot
 * field's line is `App.spread_words` while its values are read ("Reading
 * orbit's values…", or what the profile already counts) and
 * `App.spread_values`' answer after, asked when the column or its period
 * is set and the line would run; the press never waits for it
 * (`docs/DECISIONS.md`, "Scope", 2026-12-06). Pivot runs `App.pivot`, which
 * opens the view unshaded where the switch is off.
 *
 * Opened by "+"'s "Group or pivot this view…" (on the table's active
 * column, else the first shown) and a column's "Group by this column…" (on
 * it): `openGroupEditor`. "+"'s "Find duplicates…" opens its duplicates
 * form (`docs/DECISIONS.md`, "Scope", 2026-11-28 and 2026-11-29): the keys alone,
 * every column a choice and none with a period, headed "Rows that repeat
 * in", `duplicates <columns>` in its foot (`App.duplicates_line`), its
 * button Find duplicates. At a wide page a popover under the toolbar's
 * start, where the board draws it, whatever opened it; at a phone a sheet
 * from the bottom, headed "Group or pivot" (Pivot at a phone, Pivot 2).
 * Group gives the table focus; Escape, Cancel, or a press outside gives it
 * back where the editor was opened from.
 */

import { Drawer } from '@base-ui/react/drawer';
import { Popover } from '@base-ui/react/popover';
import { Switch } from '@base-ui/react/switch';
import { type ReactNode, useEffect, useId, useRef, useState, useSyncExternalStore } from 'react';
import { act, appNow, askProfileFor, canvasKeys, getFind, sendCommand, subscribeFind } from './core.ts';
import { Icon } from './icons.tsx';
import { usePhone } from './log.tsx';
import type { ColumnFacts, FrameState, GroupWords, PeriodWords, SpreadLine } from './state.ts';
import { Choice, type ChoiceItem, QUIET, startColumn } from './toolbar.tsx';

/** The editor's form: a grouping, or `duplicates`' columns. */
export type EditorForm = 'group' | 'duplicates';

/** What's open: the editor in `form` on `column` (its index) as its first
 *  key, or the start column; `back` where Escape gives focus. */
interface Open {
  column: number | null;
  back: HTMLElement | null;
  form: EditorForm;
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

/** "+"'s "Group or pivot this view…" (`column` null: the start column) and
 *  a column's "Group by this column…": the editor, Escape giving focus
 *  `back`; "+"'s "Find duplicates…", its duplicates form. */
export function openGroupEditor(column: number | null, back: HTMLElement | null, form: EditorForm = 'group'): void {
  setOpen({ column, back, form });
}

/** A key as the editor holds it: its column, and its period as chosen,
 *  null following the one the column's range suggests. */
interface KeyField {
  id: number;
  column: number;
  period: string | null;
}

/** A value beside the count: a function and its column. */
interface ValueField {
  id: number;
  function: string;
  column: number;
}

let fields = 0;

/** A key's periods, as the app lists them (none for a column that isn't a
 *  date or a time). */
const periodsOf = (column: number): PeriodWords[] => appNow()?.group_periods(column) ?? [];

/** The period a key reads, `periods` its column's: its own, else the
 *  suggested (first) one. */
const periodOf = (key: KeyField, periods: PeriodWords[]): string | null => key.period ?? periods[0]?.period ?? null;

/** The period a key on `column` starts on: null (the suggested one) unless
 *  another key reads that, then the first that none does. */
function freePeriod(column: number, others: { column: number; period: string | null }[]): string | null {
  const used = others.filter((key) => key.column === column).map((key) => key.period);
  if (used.length === 0) return null;
  return periodsOf(column).find((each) => !used.includes(each.period))?.period ?? null;
}

const columnItem = (column: ColumnFacts): ChoiceItem<number> => ({ value: column.index, label: column.name, badge: column.type });

/** The remove of a key or a value. */
function Remove({ label, big, onClick }: { label: string; big: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={`flex shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle hover:bg-surface-raised hover:text-foreground ${big ? 'size-10' : 'size-7'}`}
    >
      <Icon name="x" size={big ? 14 : 12} />
    </button>
  );
}

/** Where a row's remove would be, on a row that has none. */
const RemoveSpace = ({ big }: { big: boolean }) => <span aria-hidden="true" className={`shrink-0 ${big ? 'w-10' : 'w-7'}`} />;

function Add({ label, big, onClick }: { label: string; big: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex cursor-pointer items-center gap-1.5 self-start rounded-[5px] pr-2 pl-1 text-foreground-muted hover:bg-surface-raised hover:text-foreground ${big ? 'h-9 text-[13px]' : 'h-6 text-[11.5px]'}`}
    >
      <Icon name="plus" size={12} />
      <span>{label}</span>
    </button>
  );
}

function Section({ label, sub, children }: { label: string; sub?: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={label} className="flex flex-col gap-1.5">
      <div className="flex items-baseline gap-2">
        <span className="text-[12.5px] font-medium whitespace-nowrap text-foreground">{label}</span>
        {sub && <span className="text-[11.5px] text-foreground-subtle">{sub}</span>}
      </div>
      {children}
    </div>
  );
}

/** A key's row: its column, a date's or a time's period, its remove. Asks
 *  for its column's profile while it's a time, so its periods' range is
 *  known. `periods` are its column's, read once a render by the editor;
 *  `others` the other keys, each its column and the period it reads. A
 *  `plain` key (the duplicates form's) has no period: it asks for no
 *  profile, and each column is offered to one key alone. */
function KeyRow({ field, periods, columns, others, plain, big, focus, onChange, onRemove }: {
  field: KeyField;
  periods: PeriodWords[];
  columns: ColumnFacts[];
  others: { column: number; period: string | null }[];
  plain: boolean;
  big: boolean;
  focus: boolean;
  onChange: (field: KeyField) => void;
  onRemove: () => void;
}) {
  const column = columns.find((column) => column.index === field.column);
  const asker = useId();
  const timed = column?.type === 'time' && !plain ? column.name : null;
  useEffect(() => {
    askProfileFor(asker, timed);
    return () => askProfileFor(asker, null);
  }, [asker, timed]);
  const trigger = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    if (focus) trigger.current?.focus({ preventScroll: true });
  }, []);
  const period = periodOf(field, periods);
  // Another key's column is offered again only where it has periods (by
  // year, by weekday), each key on a period the others don't read; the
  // plan refuses the same column by the same period.
  const offered = columns.filter((other) => other.index === field.column || (other.type === 'time' && !plain) || !others.some((key) => key.column === other.index));
  return (
    <div className="flex items-center gap-1.5">
      <Choice
        label="Key"
        big={big}
        value={field.column}
        items={offered.map(columnItem)}
        onChange={(next) => onChange({ ...field, column: next, period: plain ? null : freePeriod(next, others) })}
        triggerRef={(element) => {
          trigger.current = element;
        }}
      />
      {periods.length > 0 && (
        <Choice
          label={`${column?.name ?? ''}'s period`}
          big={big}
          width={big ? 124 : 116}
          value={period}
          items={periods.map((each, at) => ({ value: each.period, label: each.label, detail: each.detail || undefined, separate: each.cyclic && at > 0 && !periods[at - 1]!.cyclic }))}
          onChange={(next) => onChange({ ...field, period: next })}
        />
      )}
      <Remove label={`Remove ${column?.name ?? 'the key'}`} big={big} onClick={onRemove} />
    </div>
  );
}

/** A value's row: its function, a column it takes, its remove. */
function ValueRow({ field, columns, words, big, focus, onChange, onRemove }: {
  field: ValueField;
  columns: ColumnFacts[];
  words: GroupWords;
  big: boolean;
  focus: boolean;
  onChange: (field: ValueField) => void;
  onRemove: () => void;
}) {
  const trigger = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    if (focus) trigger.current?.focus({ preventScroll: true });
  }, []);
  const takes = (fn: string) => words.functions.find((each) => each.function === fn)?.takes ?? [];
  const functions = words.functions.filter((each) => columns.some((column) => each.takes.includes(column.type)));
  const fits = columns.filter((column) => takes(field.function).includes(column.type));
  const label = words.functions.find((each) => each.function === field.function)?.label ?? field.function;
  return (
    <div className="flex items-center gap-1.5">
      <Choice
        label="Function"
        big={big}
        width={big ? 124 : 116}
        value={field.function}
        items={functions.map((each) => ({ value: each.function, label: each.label }))}
        onChange={(next) => {
          // A column the function doesn't take moves to the first it does.
          const kinds = takes(next);
          const kept = columns.find((column) => column.index === field.column && kinds.includes(column.type));
          const to = kept ?? columns.find((column) => kinds.includes(column.type));
          onChange({ ...field, function: next, column: to?.index ?? field.column });
        }}
        triggerRef={(element) => {
          trigger.current = element;
        }}
      />
      <Choice label={`The column, ${label}`} big={big} value={field.column} items={fits.map(columnItem)} onChange={(next) => onChange({ ...field, column: next })} />
      <Remove label={`Remove ${label} ${columns.find((column) => column.index === field.column)?.name ?? ''}`.trim()} big={big} onClick={onRemove} />
    </div>
  );
}

/** The Pivot field as the editor holds it: its column, and its period as
 *  chosen, null following the one the column's range suggests. */
interface AcrossField {
  column: number;
  period: string | null;
}

/** The Pivot field's row: its column ("No column" until one is chosen), a
 *  date's or a time's period, and its remove once set. Asks for its
 *  column's profile while it's a time, as a key does. */
function PivotRow({ field, periods, columns, taken, big, onChange }: {
  field: AcrossField | null;
  periods: PeriodWords[];
  columns: ColumnFacts[];
  taken: number[];
  big: boolean;
  onChange: (field: AcrossField | null) => void;
}) {
  const column = columns.find((column) => column.index === field?.column);
  const asker = useId();
  const timed = column?.type === 'time' ? column.name : null;
  useEffect(() => {
    askProfileFor(asker, timed);
    return () => askProfileFor(asker, null);
  }, [asker, timed]);
  const trigger = useRef<HTMLButtonElement | null>(null);
  // A key's column groups the rows already: a pivot spreads another.
  const offered = columns.filter((other) => other.index === field?.column || !taken.includes(other.index));
  return (
    <div className="flex items-center gap-1.5">
      <Choice
        label="Pivot column"
        big={big}
        value={field?.column ?? null}
        items={offered.map(columnItem)}
        empty="No column"
        onChange={(next) => onChange({ column: next, period: null })}
        triggerRef={(element) => {
          trigger.current = element;
        }}
      />
      {field && periods.length > 0 && (
        <Choice
          label={`${column?.name ?? ''}'s period`}
          big={big}
          width={big ? 124 : 116}
          value={field.period ?? periods[0]?.period ?? null}
          items={periods.map((each, at) => ({ value: each.period, label: each.label, detail: each.detail || undefined, separate: each.cyclic && at > 0 && !periods[at - 1]!.cyclic }))}
          onChange={(next) => onChange({ ...field, period: next })}
        />
      )}
      {field ? (
        <Remove
          label="Remove the pivot column"
          big={big}
          onClick={() => {
            onChange(null);
            trigger.current?.focus({ preventScroll: true });
          }}
        />
      ) : (
        <RemoveSpace big={big} />
      )}
    </div>
  );
}

/** The editor's name, and a phone's sheet's head. */
const editorTitle = (form: EditorForm): string => (form === 'duplicates' ? 'Find duplicates' : 'Group or pivot');

/** The editor's inside, at either size, in `form`; `close(byAction)` ends
 *  it. */
function Editor({ state, asked, form, phone, close }: { state: FrameState; asked: number | null; form: EditorForm; phone: boolean; close: (byAction: boolean) => void }) {
  const plain = form === 'duplicates';
  const columns = state.columns;
  const [keys, setKeys] = useState<KeyField[]>(() => {
    const first = columns.find((column) => column.index === asked) ?? startColumn(state);
    return first ? [{ id: ++fields, column: first.index, period: null }] : [];
  });
  const [values, setValues] = useState<ValueField[]>([]);
  // The row just added takes focus, its first select.
  const [added, setAdded] = useState<number | null>(null);
  const [across, setAcross] = useState<AcrossField | null>(null);
  const [shade, setShade] = useState(true);
  // The fields as they were when "Add a value" was refused.
  const [refused, setRefused] = useState<string | null>(null);
  // The values' read's answer, for the spread it was asked of.
  const [read, setRead] = useState<{ spread: string; line: SpreadLine | null } | null>(null);
  const words = appNow()?.group_words(state.tools.counting ? null : (state.tools.shown ?? state.file?.rows), state.views.find((view) => view.current)?.name ?? '') ?? null;
  // Each key's periods, read once a render, and the period each reads.
  const periodLists = keys.map((key) => (plain ? [] : periodsOf(key.column)));
  const resolved = keys.map((key, at) => ({ column: key.column, period: periodOf(key, periodLists[at]!) }));
  const acrossPeriods = across && !plain ? periodsOf(across.column) : [];
  const acrossPeriod = across ? (across.period ?? acrossPeriods[0]?.period ?? null) : null;
  const line =
    (plain
      ? appNow()?.duplicates_line(Uint32Array.from(keys.map((key) => key.column)))
      : appNow()?.group_line(
          Uint32Array.from(keys.map((key) => key.column)),
          resolved.map((key) => key.period ?? ''),
          values.map((value) => value.function),
          Uint32Array.from(values.map((value) => value.column)),
          across?.column,
          acrossPeriod ?? undefined,
        )) ?? '';
  const preview = line ? appNow()?.line_preview(line) : undefined;
  const ready = preview?.kind === 'command';
  // The spread's values are read when its column or its period is set,
  // once the line would run (the read is the one its press would send),
  // and not again while the keys or the values change: they're the
  // spread's alone. Another spread, or the editor's end, cancels it.
  const spread = across ? `${across.column}:${acrossPeriod ?? ''}` : null;
  const lineNow = useRef(line);
  lineNow.current = line;
  const answered = useRef<string | null>(null);
  // Asked again as DuckDB comes back and as the builds end: an answer
  // held beside a build, or lost to a stop, isn't the read's.
  const down = state.recovery !== null;
  const building = state.tasks.length > 0;
  const buildingNow = useRef(building);
  buildingNow.current = building;
  // A held answer while the page draws no build (one started and ended
  // between two of the app's frames): asked again after a pause.
  const [again, setAgain] = useState(0);
  useEffect(() => {
    const app = appNow();
    if (spread === null || !ready || down || !app || answered.current === spread) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    void app.spread_values(lineNow.current).then((answer) => {
      if (!live) return;
      // Only the read's own answer ends the asking: one held beside a
      // build, failed, or canceled under it (DuckDB stopped) is asked
      // again the next time the line would run.
      if (answer?.read) answered.current = spread;
      if (answer?.held && !buildingNow.current) timer = setTimeout(() => setAgain((n) => n + 1), 500);
      setRead({ spread, line: answer });
    });
    return () => {
      live = false;
      clearTimeout(timer);
      app.spread_cancel();
    };
  }, [spread, ready, down, building, again]);
  // The field's line: the read's answer for this spread, else what's
  // known while it's out; none while the line wouldn't run (nothing is
  // being read, and the fault says why).
  const spreadLine: SpreadLine | null = !across ? null : read?.spread === spread ? read.line : ready ? (appNow()?.spread_words(across.column, acrossPeriod ?? undefined) ?? null) : null;
  // "Add a value" pressed past a pivot's one value: said while the fields
  // are as they were at the press.
  const fieldsNow = JSON.stringify([keys, values, across]);
  if (!words) return null;
  const reads = plain ? words.repeats : words.reads;
  // Why Group won't run: a fault in the error's color, a wait (a CSV still
  // loading) muted, as the bar draws them.
  const fault = !ready && preview?.text ? { text: preview.text, error: preview.error } : null;
  const run = () => {
    if (!ready) return;
    const app = appNow();
    if (across && app) sendCommand(app, line, 'click', shade);
    else act(line);
    close(true);
  };
  const addKey = () => {
    const taken = keys.map((key) => key.column);
    const shown = columns.filter((column) => !column.hidden);
    const next = shown.find((column) => !taken.includes(column.index)) ?? columns.find((column) => !taken.includes(column.index));
    if (!next) return;
    const id = ++fields;
    setKeys((now) => [...now, { id, column: next.index, period: null }]);
    setAdded(id);
  };
  const addValue = () => {
    // A pivot takes one value: a second is refused here in the plan's
    // words, before the line would be.
    if (across && values.length >= 1) return setRefused(fieldsNow);
    // The first function a column takes, on the first such column the
    // values don't already show it of.
    for (const each of words.functions) {
      const fits = columns.filter((column) => !column.hidden && each.takes.includes(column.type));
      // A pair already shown is one column the plan keeps once: never
      // added twice; past every pair, nothing is added.
      const column = fits.find((column) => !values.some((value) => value.function === each.function && value.column === column.index));
      if (!column) continue;
      const id = ++fields;
      setValues((now) => [...now, { id, function: each.function, column: column.index }]);
      setAdded(id);
      return;
    }
  };
  const big = phone;
  return (
    <div role="group" aria-label={editorTitle(form)} className={phone ? 'w-full' : 'w-[420px] max-w-[calc(100vw-16px)]'}>
      <div className="flex max-h-[min(560px,calc(100dvh-160px))] flex-col gap-3.5 overflow-y-auto p-3">
        <Section label={plain ? 'Rows that repeat in' : 'One row for each'}>
          {keys.map((key, at) => (
            <KeyRow
              key={key.id}
              field={key}
              periods={periodLists[at]!}
              columns={columns}
              others={resolved.filter((_, other) => other !== at)}
              plain={plain}
              big={big}
              focus={key.id === added}
              onChange={(next) => setKeys((now) => now.map((each) => (each.id === key.id ? next : each)))}
              onRemove={() => setKeys((now) => now.filter((each) => each.id !== key.id))}
            />
          ))}
          <Add label={plain ? 'Add a column' : 'Add a key'} big={big} onClick={addKey} />
        </Section>
        {!plain && (
          <>
            <Section label="Showing">
              {/* Always a grouping's first value, its own column: fixed, no
                  select and no remove (its space kept, so the rows line up). */}
              <div className="flex items-center gap-1.5">
                <div data-count-row className={`flex min-w-0 flex-1 items-center rounded-md border border-border bg-surface-raised px-2 text-foreground ${big ? 'h-10 text-sm' : 'h-7 text-[12.5px]'}`}>
                  {words.count}
                </div>
                <RemoveSpace big={big} />
              </div>
              {values.map((value) => (
                <ValueRow
                  key={value.id}
                  field={value}
                  columns={columns}
                  words={words}
                  big={big}
                  focus={value.id === added}
                  onChange={(next) => setValues((now) => now.map((each) => (each.id === value.id ? next : each)))}
                  onRemove={() => setValues((now) => now.filter((each) => each.id !== value.id))}
                />
              ))}
              <Add label="Add a value" big={big} onClick={addValue} />
              {refused === fieldsNow && across && (
                <span role="status" data-one-value className="text-[11.5px] leading-4 text-foreground-muted">
                  {words.oneValue}
                </span>
              )}
            </Section>
            <Section label="Pivot" sub="a column for each value of">
              <PivotRow
                field={across}
                periods={acrossPeriods}
                columns={columns}
                taken={keys.map((key) => key.column)}
                big={big}
                onChange={setAcross}
              />
              {/* Said as it changes: while the values are read, then the
                  columns they make. */}
              <div role="status" className="contents">
                {spreadLine && (
                  <div data-spread data-reading={spreadLine.reading || undefined} className="flex gap-2 rounded-md bg-surface-raised px-2.5 py-2 text-xs leading-[17px] text-foreground-muted">
                    <span className="flex shrink-0 pt-0.5">
                      <Icon name="info" size={13} className={spreadLine.over ? 'text-accent' : 'text-foreground-subtle'} />
                    </span>
                    <span className="text-pretty">{spreadLine.text}</span>
                  </div>
                )}
              </div>
              {across && (
                <label className={`flex cursor-pointer items-center justify-between gap-2 text-foreground ${big ? 'min-h-9 text-[13.5px]' : 'min-h-6 text-[12.5px]'}`}>
                  <span>Shade the cells by value</span>
                  <Switch.Root
                    checked={shade}
                    onCheckedChange={setShade}
                    className="relative h-4 w-7 shrink-0 cursor-pointer rounded-full bg-border-strong outline-none focus-visible:ring-2 focus-visible:ring-accent data-[checked]:bg-accent-fill"
                  >
                    <Switch.Thumb className="absolute top-0.5 left-0.5 size-3 rounded-full bg-foreground-muted transition-[left] duration-100 data-[checked]:left-3.5 data-[checked]:bg-accent-on motion-reduce:transition-none" />
                  </Switch.Root>
                </label>
              )}
            </Section>
          </>
        )}
        {fault && (
          <span role="status" className={`text-[11.5px] leading-4 ${fault.error ? 'text-error' : 'text-foreground-muted'}`}>
            {fault.text}
          </span>
        )}
        <span data-reads className="text-[11.5px] leading-4 text-pretty text-foreground-subtle">
          {reads.before}
          <span className="font-medium text-foreground">{reads.view}</span>
          {reads.after}
        </span>
      </div>
      <div className="flex flex-col gap-2 border-t border-border bg-background py-2 pr-2 pl-3">
        <span data-line className="font-mono text-[11.5px] leading-4 [overflow-wrap:anywhere] text-foreground-muted">
          {line}
        </span>
        <div className="flex items-center justify-end gap-1.5">
          <button type="button" onClick={() => close(false)} className={`${QUIET} ${big ? 'h-9' : ''}`}>
            Cancel
          </button>
          <button
            type="button"
            aria-disabled={!ready}
            onClick={run}
            className={`cursor-pointer rounded-md bg-accent-fill px-3 text-[12.5px] font-semibold text-accent-on aria-disabled:cursor-default aria-disabled:opacity-50 ${big ? 'h-9' : 'h-[26px]'}`}
          >
            {plain ? 'Find duplicates' : across ? 'Pivot' : 'Group'}
          </button>
        </div>
      </div>
    </div>
  );
}

/** At a wide page: a popover under the toolbar's start. Keeps drawing as
 *  its closing plays, then clears the store. */
function Wide({ current, state }: { current: Open; state: FrameState }) {
  const [shown, setShown] = useState(true);
  const acted = useRef(false);
  const close = (byAction: boolean) => {
    acted.current = byAction;
    setShown(false);
  };
  const anchor = typeof document === 'undefined' ? null : document.getElementById('toolbar');
  return (
    <Popover.Root open={shown} onOpenChange={setShown} onOpenChangeComplete={(now) => now || (getOpen()?.seq === current.seq && setOpen(null))}>
      <Popover.Portal>
        <Popover.Positioner anchor={anchor} side="bottom" align="start" sideOffset={-2} alignOffset={8} collisionPadding={8} className="z-20 outline-none">
          <Popover.Popup
            data-group-editor
            initialFocus={true}
            finalFocus={() => (getFind() ? false : acted.current ? canvasKeys() : current.back?.isConnected ? current.back : canvasKeys())}
            className="overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none select-none"
          >
            <Editor state={state} asked={current.column} form={current.form} phone={false} close={close} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** At a phone: a sheet from the bottom over a scrim, headed "Group or
 *  pivot" with its Close. */
function Sheet({ current, state }: { current: Open; state: FrameState }) {
  const [shown, setShown] = useState(true);
  const acted = useRef(false);
  const close = (byAction: boolean) => {
    acted.current = byAction;
    setShown(false);
  };
  return (
    <Drawer.Root open={shown} onOpenChange={setShown} onOpenChangeComplete={(now) => now || (getOpen()?.seq === current.seq && setOpen(null))}>
      <Drawer.Portal>
        <Drawer.Backdrop className="fixed inset-0 z-[25] bg-[var(--scrim)] transition-opacity duration-200 data-[ending-style]:opacity-0 data-[starting-style]:opacity-0" />
        <Drawer.Viewport className="fixed inset-0 z-[26] flex items-end">
          <Drawer.Popup
            data-group-editor
            aria-label={editorTitle(current.form)}
            finalFocus={() => (getFind() ? false : acted.current ? canvasKeys() : true)}
            className="max-h-[calc(100dvh-24px)] w-full overflow-hidden rounded-t-[14px] border-t border-border-strong bg-surface pb-[env(safe-area-inset-bottom)] shadow-[0_-12px_32px_var(--shadow)] outline-none select-none [transform:translateY(var(--drawer-swipe-movement-y))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] motion-reduce:transition-none"
          >
            <div aria-hidden="true" className="flex h-3.5 items-center justify-center">
              <span className="h-1 w-9 rounded-sm bg-border-strong" />
            </div>
            <Drawer.Content>
              <div className="flex h-10 items-center justify-between border-b border-border pr-1.5 pl-4">
                <Drawer.Title className="m-0 text-[13.5px] font-medium text-foreground">{editorTitle(current.form)}</Drawer.Title>
                <button type="button" aria-label="Close" onClick={() => close(false)} className="flex size-9 cursor-pointer items-center justify-center rounded-md text-foreground-subtle hover:bg-surface-raised hover:text-foreground">
                  <Icon name="x" size={14} />
                </button>
              </div>
              <Editor state={state} asked={current.column} form={current.form} phone close={close} />
            </Drawer.Content>
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}

/** The editor while it's open, at either size. Another file closes it,
 *  and so does find opening over it. */
export function GroupEditor({ state }: { state: FrameState }) {
  const phone = usePhone();
  const current = useSyncExternalStore(subscribe, getOpen, () => null);
  const opening = state.log.entries[0]?.id ?? null;
  useEffect(() => setOpen(null), [opening]);
  useEffect(() => subscribeFind(() => getFind() && getOpen() && setOpen(null)), []);
  if (!current || !state.file) return null;
  return phone ? <Sheet key={current.seq} current={current} state={state} /> : <Wide key={current.seq} current={current} state={state} />;
}
