/**
 * Share, in the top bar at the right (Export 1 to 3, 5, 8, 9, and 13 to 15; "Share ·
 * in the top bar" on the Views page; Context 3; Share 2 and 3): its items
 * act on the view in front, each with a line saying what it does. "Copy
 * link" is first, then "Copy as SQL" and the two "Copy context" items: each
 * writes the clipboard in the press's own task (`App.copy_link`,
 * `App.view_sql`, `App.context`) and says what became of it in its own
 * line; a refused context is kept nowhere. A view too large for a link
 * says so in Copy link's line before the press, and the item takes none.
 * "Export as CSV", "Export as XLSX", "Export as Parquet", and "Export as JSONL" run the
 * command a click runs (`export csv`), the one path the bar's command
 * takes. An item refused for its size (no room in the
 * browser's storage, over a private window's 100 MB, or more than an XLSX
 * file's sheet holds) says so in its
 * line and opens the panel: the file's facts, why, and the ways around it
 * as presses (another format, "Copy as SQL"). At a phone, Share is the
 * top bar's icon and its menu a sheet. Every word of an item is the app's
 * (`crate/src/export.rs`, `Item`); what the export does then is the task's
 * (`tasks.tsx`) and the log's (`log.tsx`).
 */

import { Drawer } from '@base-ui/react/drawer';
import { Popover } from '@base-ui/react/popover';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { act, appNow, canvasKeys, exportCalls } from './core.ts';
import { EXPORT_FORMATS, type ExportFormat } from './export.ts';
import { Icon, type IconName } from './icons.tsx';
import { usePhone } from './log.tsx';
import type { ExportItem, FrameState } from './state.ts';

const LABEL: Record<ExportFormat, string> = { csv: 'CSV', xlsx: 'XLSX', parquet: 'Parquet', jsonl: 'JSONL' };

/** What "Copy as SQL" said last, for its item and the live region. */
interface Copied {
  seq: number;
  text: string;
  error: boolean;
}
let copied: Copied | null = null;
const copiedListeners = new Set<() => void>();
const useCopied = (): Copied | null =>
  useSyncExternalStore(
    (listener) => {
      copiedListeners.add(listener);
      return () => copiedListeners.delete(listener);
    },
    () => copied,
    () => null,
  );
function sayCopied(text: string, error: boolean): void {
  copied = { seq: (copied?.seq ?? 0) + 1, text, error };
  for (const listener of copiedListeners) listener();
}

/** "Copy as SQL": the view's SQL to the clipboard, at once, in the press's
 *  task (a write a browser counts as its gesture). Where the browser
 *  refuses it, or the view can't be written as SQL, `sql` runs as a
 *  click's, which puts the SQL, or the reason, in the log. */
export function copySql(): void {
  const answer = appNow()?.view_sql();
  if (!answer) return;
  if ('refused' in answer) {
    act('sql');
    sayCopied(`Couldn't write the view as SQL. ${answer.refused}`, true);
    return;
  }
  // No async clipboard (an insecure origin, an embed): the log has it.
  if (!navigator.clipboard?.writeText) {
    act('sql');
    sayCopied('The browser refused the clipboard. The SQL is in the log.', true);
    return;
  }
  navigator.clipboard.writeText(answer.sql).then(
    () => sayCopied('Copied the view as SQL', false),
    () => {
      act('sql');
      sayCopied('The browser refused the clipboard. The SQL is in the log.', true);
    },
  );
}

/** Where a "Copy context" was pressed: the sentence's answer in the bar,
 *  or one of Share's two items. Its outcome is said there alone. */
export type ContextFrom = 'bar' | 'plain' | 'rows';

/** What a "Copy context" press said last, and where it was pressed. */
export interface ContextSaid {
  seq: number;
  from: ContextFrom;
  text: string;
  error: boolean;
}
let contextSaid: ContextSaid | null = null;
const contextListeners = new Set<() => void>();
export const useContextSaid = (): ContextSaid | null =>
  useSyncExternalStore(
    (listener) => {
      contextListeners.add(listener);
      return () => contextListeners.delete(listener);
    },
    () => contextSaid,
    () => null,
  );
function sayContext(from: ContextFrom, text: string, error: boolean): void {
  contextSaid = { seq: (contextSaid?.seq ?? 0) + 1, from, text, error };
  for (const listener of contextListeners) listener();
}

/** What a place shows of "Copy context": its last press's outcome, if it
 *  was pressed there since the place was drawn. */
export function useContextSaidHere(from: ContextFrom | ContextFrom[]): ContextSaid | null {
  const said = useContextSaid();
  const [since] = useState(() => said?.seq ?? 0);
  const here = Array.isArray(from) ? from : [from];
  return said && said.seq > since && here.includes(said.from) ? said : null;
}

/** "Copy context": the view in front's context for an assistant, with
 *  sample rows where `cells`, to the clipboard at once, in the press's
 *  task (a write a browser counts as its gesture). The app writes it from
 *  what it holds and sends no query (`App.context`); every word said is
 *  its: the confirmation, or the clipboard's refusal, and nothing kept. */
export function copyContext(cells: boolean, from: ContextFrom): void {
  const answer = appNow()?.context(cells);
  if (!answer) return;
  if ('refused' in answer) {
    sayContext(from, answer.refused, true);
    return;
  }
  const { text, confirmation, unwritten } = answer.context;
  // No async clipboard (an insecure origin, an embed).
  if (!navigator.clipboard?.writeText) {
    sayContext(from, unwritten, true);
    return;
  }
  navigator.clipboard.writeText(text).then(
    () => {
      // Only a context the assistant can hold numbers columns.
      appNow()?.context_copied();
      sayContext(from, confirmation, false);
    },
    () => sayContext(from, unwritten, true),
  );
}

/** What "Copy link" said last, for its item's line and the live region. */
let linkSaid: Copied | null = null;
const linkListeners = new Set<() => void>();
export const useLinkSaid = (): Copied | null =>
  useSyncExternalStore(
    (listener) => {
      linkListeners.add(listener);
      return () => linkListeners.delete(listener);
    },
    () => linkSaid,
    () => null,
  );
function sayLink(text: string, error: boolean): void {
  linkSaid = { seq: (linkSaid?.seq ?? 0) + 1, text, error };
  for (const listener of linkListeners) listener();
}

/** "Copy link": the view in front's link to the clipboard, at once, in
 *  the press's task (a write a browser counts as its gesture). The app
 *  writes it and every word said (`App.copy_link`): the confirmation, the
 *  clipboard's refusal, or why the view has none (past the link's limit,
 *  which the item's line says before the press). */
export function copyLink(): void {
  const answer = appNow()?.copy_link();
  if (!answer) return;
  if ('refused' in answer) {
    sayLink(answer.refused, true);
    return;
  }
  const { text, confirmation, unwritten } = answer.link;
  // No async clipboard (an insecure origin, an embed).
  if (!navigator.clipboard?.writeText) {
    sayLink(unwritten, true);
    return;
  }
  navigator.clipboard.writeText(text).then(
    () => sayLink(confirmation, false),
    () => sayLink(unwritten, true),
  );
}

/** An export's press: the command a click runs, the table given the keys. */
function exportAs(format: ExportFormat): void {
  act(`export ${format}`);
  canvasKeys()?.focus({ preventScroll: true });
}

const ITEM = 'flex w-full cursor-pointer items-start gap-2.5 rounded-md px-2.5 py-2 text-left outline-none hover:bg-surface-active focus-visible:bg-surface-active aria-disabled:cursor-default aria-disabled:hover:bg-transparent max-sm:px-3 max-sm:py-2.5';

function Item({ icon, label, line, error, said, disabled, onPress, data }: { icon: IconName; label: string; line: string; error?: boolean; said?: boolean; disabled?: boolean; onPress: () => void; data: string }) {
  return (
    <button type="button" data-share={data} aria-disabled={disabled || undefined} onClick={disabled ? undefined : onPress} className={`group ${ITEM}`}>
      <Icon name={icon} className={`mt-0.5 ${disabled ? 'text-foreground-subtle' : 'text-foreground-muted group-hover:text-accent group-focus-visible:text-accent'}`} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className={`text-[13px] font-medium ${disabled ? 'text-foreground-subtle' : 'text-foreground'}`}>{label}</span>
        <span data-share-line className={`text-xs leading-4 text-pretty tabular-nums ${error ? 'text-error' : said ? 'text-accent' : 'text-foreground-muted'}`}>
          {line}
        </span>
      </span>
    </button>
  );
}

/** "Copy as SQL"'s line over a workbook's sheet (Excel 13): the step its
 *  SQL needs first. */
const SQL_OF_A_SHEET = 'One SELECT over a Parquet file of this sheet, which you export first.';

/** The menu's items: "Copy link", "Copy as SQL", the two "Copy context"
 *  items, then the formats. */
function Items({ state, panel, done }: { state: FrameState; panel: (format: ExportFormat) => void; done: () => void }) {
  const said = useCopied();
  // What "Copy as SQL" said since the menu opened, in its line.
  const [since] = useState(() => said?.seq ?? 0);
  const copiedNow = said && said.seq > since ? said : null;
  // And each "Copy context", in its own item's line.
  const context = useContextSaidHere(['plain', 'rows']);
  const contextItem = (from: 'plain' | 'rows', label: string, line: string) => {
    const now = context?.from === from ? context : null;
    return (
      <Item
        data={from === 'plain' ? 'context' : 'context-rows'}
        icon={from === 'plain' ? 'copy' : 'rows'}
        label={label}
        line={now ? now.text : line}
        error={now?.error}
        said={!!now && !now.error}
        onPress={() => copyContext(from === 'rows', from)}
      />
    );
  };
  // And "Copy link"'s, in its own.
  const link = useLinkSaid();
  const [linkSince] = useState(() => link?.seq ?? 0);
  const linkNow = link && link.seq > linkSince ? link : null;
  const { export: ex } = state;
  const exportItem = (format: ExportFormat, item: ExportItem | null) => {
    if (!item) return null;
    const refused = ex.refused;
    const refusal = item.refusal;
    return (
      <Item
        key={format}
        data={format}
        icon="download"
        label={`Export as ${LABEL[format]}${refusal && !refused ? '…' : ''}`}
        line={refused ?? refusal?.line ?? item.line}
        error={!!refused || !!refusal}
        disabled={!!refused}
        onPress={() => {
          if (refusal) return panel(format);
          done();
          exportAs(format);
        }}
      />
    );
  };
  return (
    <div className="flex flex-col p-1.5 max-sm:p-0 max-sm:pb-2">
      {state.copyLink && (
        <Item
          data="link"
          icon="link"
          label="Copy link"
          line={linkNow ? linkNow.text : state.copyLink.line}
          error={linkNow ? linkNow.error : state.copyLink.refused}
          said={!!linkNow && !linkNow.error}
          disabled={state.copyLink.refused}
          onPress={copyLink}
        />
      )}
      <Item
        data="sql"
        icon="code"
        label="Copy as SQL"
        line={copiedNow ? copiedNow.text : state.file?.sheetEditor ? SQL_OF_A_SHEET : 'One SELECT that gives this view in your own tool.'}
        error={copiedNow?.error}
        onPress={copySql}
      />
      {contextItem('plain', 'Copy context', 'Column names, types, and number and date ranges for your assistant. No cell text.')}
      {contextItem('rows', 'Copy context with sample rows', "Adds the first 5 rows in view and the common values of text columns you've profiled. Cell text leaves with it.")}
      {EXPORT_FORMATS.map((format) => exportItem(format, ex[format]))}
    </div>
  );
}

const FACT_ICONS: IconName[] = ['rows', 'columns', 'hash', 'download'];
const BUTTON = 'h-7 shrink-0 cursor-pointer rounded-md border border-border-strong px-3 text-[12.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent aria-disabled:cursor-default aria-disabled:opacity-50 aria-disabled:hover:bg-transparent';

/** The panel a refused item opens (Export 3 and 8): the format, the
 *  file's facts, why it's refused, and the ways around it. Another
 *  format, where one fits, is a press of the switch, and Save then saves
 *  it; "Copy as SQL" is the foot's. It never holds a name: it saves
 *  nothing while refused. */
function Panel({ state, format, choose, done }: { state: FrameState; format: ExportFormat; choose: (format: ExportFormat) => void; done: () => void }) {
  const item = state.export[format];
  const said = useCopied();
  const [since] = useState(() => said?.seq ?? 0);
  const copiedNow = said && said.seq > since ? said : null;
  if (!item) return null;
  const refusal = item.refusal;
  const blocked = !!refusal || !!state.export.refused;
  return (
    <div data-export-panel={format} className="flex flex-col">
      <div className="flex flex-col gap-2.5 p-3">
        <div className="flex items-center gap-2">
          <span id="export-as" className="text-[12.5px] font-medium whitespace-nowrap text-foreground">
            Export this view as
          </span>
          <div role="radiogroup" aria-labelledby="export-as" className="flex flex-1 rounded-lg border border-border p-0.5">
            {EXPORT_FORMATS.map((each) => (
              <button
                key={each}
                type="button"
                role="radio"
                aria-checked={each === format}
                data-format={each}
                onClick={() => choose(each)}
                className="h-7 flex-1 cursor-pointer rounded-md text-[12.5px] text-foreground-muted outline-none focus-visible:shadow-[inset_0_0_0_1px_var(--accent)] aria-checked:bg-surface-active aria-checked:font-medium aria-checked:text-foreground"
              >
                {LABEL[each]}
              </button>
            ))}
          </div>
        </div>
        <ul data-export-facts className="m-0 flex list-none flex-col gap-1.5 p-0 text-xs leading-4 text-foreground-muted">
          {item.facts.map((fact, i) => (
            <li key={fact} className="flex items-start gap-2 tabular-nums">
              <Icon name={FACT_ICONS[i] ?? 'info'} size={14} className="mt-px text-foreground-subtle" />
              <span className={`min-w-0 text-pretty ${i === 0 ? 'text-foreground' : ''}`}>{fact}</span>
            </li>
          ))}
        </ul>
        {(refusal || state.export.refused) && (
          <div data-export-refusal role="alert" className="flex flex-col gap-1 rounded-lg border border-error/70 bg-background px-3 py-2.5">
            <span className="text-[12.5px] font-medium text-error">{refusal?.title ?? "Can't export now"}</span>
            <span className="text-xs leading-[17px] text-pretty text-foreground-muted">{refusal?.body ?? state.export.refused}</span>
          </div>
        )}
        {copiedNow && (
          <span data-export-copied className={`text-xs leading-4 ${copiedNow.error ? 'text-error' : 'text-foreground-muted'}`}>
            {copiedNow.text}
          </span>
        )}
      </div>
      <div className="flex items-center gap-1.5 border-t border-border bg-background p-2">
        {refusal && (
          <button type="button" data-export-sql className={BUTTON} onClick={copySql}>
            Copy as SQL
          </button>
        )}
        <span className="flex-1" />
        <button type="button" className={`${BUTTON} border-transparent text-foreground-muted`} onClick={done}>
          Cancel
        </button>
        <button
          type="button"
          data-export-save
          aria-disabled={blocked || undefined}
          className={`${BUTTON} ${blocked ? 'bg-surface-raised text-foreground-subtle' : 'border-transparent bg-accent-fill font-semibold text-accent-on hover:bg-accent-fill'}`}
          onClick={() => {
            if (blocked) return;
            done();
            exportAs(format);
          }}
        >
          Save
        </button>
      </div>
    </div>
  );
}

/** What the menu shows: its items, or the panel of a refused item. */
type Shown = { panel: null } | { panel: ExportFormat };

function Body({ state, shown, show, done }: { state: FrameState; shown: Shown; show: (shown: Shown) => void; done: () => void }) {
  return shown.panel ? (
    <Panel state={state} format={shown.panel} choose={(format) => show({ panel: format })} done={done} />
  ) : (
    <Items state={state} panel={(format) => show({ panel: format })} done={done} />
  );
}

/** Share: a button in the top bar, with a file open. As it opens it asks
 *  for the storage's room again (`App.export_room`), which the items'
 *  refusals are judged on. */
export function ShareButton({ state }: { state: FrameState }) {
  const phone = usePhone();
  const [open, setOpen] = useState(false);
  const [shown, show] = useState<Shown>({ panel: null });
  const change = (now: boolean) => {
    if (now) {
      show({ panel: null });
      exportCalls.room();
    }
    setOpen(now);
  };
  // Nothing to share once the file closes.
  const file = !!state.file;
  useEffect(() => {
    if (!file) setOpen(false);
  }, [file]);
  const done = () => setOpen(false);
  if (phone)
    return (
      <Drawer.Root open={open} onOpenChange={change}>
        <Drawer.Trigger data-share-open aria-label="Share this view" title="Share" className="flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-muted hover:bg-surface-raised">
          <Icon name="share" />
        </Drawer.Trigger>
        <Drawer.Portal>
          <Drawer.Backdrop className="fixed inset-0 z-[19] bg-[var(--shadow)] opacity-60 transition-opacity data-[ending-style]:opacity-0 data-[starting-style]:opacity-0 motion-reduce:transition-none" />
          <Drawer.Viewport className="fixed inset-0 z-20 flex items-end">
            <Drawer.Popup
              id="share"
              className="flex max-h-[85vh] w-full flex-col overflow-y-auto rounded-t-[14px] border-t border-border-strong bg-surface shadow-[0_-12px_32px_var(--shadow)] outline-none [transform:translateY(var(--drawer-swipe-movement-y))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] motion-reduce:transition-none"
            >
              <div aria-hidden="true" className="flex h-3.5 shrink-0 items-center justify-center">
                <span className="h-1 w-9 rounded-sm bg-border-strong" />
              </div>
              <Drawer.Title className="m-0 flex h-10 items-center gap-2.5 px-3 text-sm font-medium text-foreground">
                <Icon name="share" className="text-foreground-muted" />
                Share this view
              </Drawer.Title>
              <Drawer.Content>
                <Body state={state} shown={shown} show={show} done={done} />
              </Drawer.Content>
            </Drawer.Popup>
          </Drawer.Viewport>
        </Drawer.Portal>
      </Drawer.Root>
    );
  return (
    <Popover.Root open={open} onOpenChange={change}>
      <Popover.Trigger
        data-share-open
        className="flex h-[26px] shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-border-strong px-2.5 text-[12.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent data-[popup-open]:bg-surface-raised"
      >
        <Icon name="share" className="text-foreground-muted" />
        Share
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-20">
          <Popover.Popup
            id="share"
            aria-label={shown.panel ? 'Export this view' : 'Share this view'}
            finalFocus={() => canvasKeys() ?? true}
            className={`${shown.panel ? 'w-[372px]' : 'w-[340px]'} max-w-[calc(100vw-16px)] overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none`}
          >
            <Body state={state} shown={shown} show={show} done={done} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** What a screen reader hears of an export (the app's `export.news`: its
 *  start, then its end), of "Copy link", of "Copy as SQL", and of Share's
 *  "Copy context" items (the bar's says its own), once each, each a new node so the same
 *  words twice are heard. */
export function ExportNews({ state }: { state: FrameState }) {
  const said = useCopied();
  const context = useContextSaid();
  const link = useLinkSaid();
  const news = state.export.news;
  const [last, setLast] = useState({ key: '', text: '' });

  const exportKey = news ? `e${news[0]}` : '';
  const copyKey = said ? `c${said.seq}` : '';
  // Each said once, as its number changes.
  const exportText = news?.[1] ?? '';
  useEffect(() => {
    if (exportKey) setLast({ key: exportKey, text: exportText });
  }, [exportKey, exportText]);
  const copyText = said?.text ?? '';
  useEffect(() => {
    if (copyKey) setLast({ key: copyKey, text: copyText });
  }, [copyKey, copyText]);
  const contextKey = context && context.from !== 'bar' ? `x${context.seq}` : '';
  const contextText = context?.text ?? '';
  useEffect(() => {
    if (contextKey) setLast({ key: contextKey, text: contextText });
  }, [contextKey, contextText]);
  const linkKey = link ? `l${link.seq}` : '';
  const linkText = link?.text ?? '';
  useEffect(() => {
    if (linkKey) setLast({ key: linkKey, text: linkText });
  }, [linkKey, linkText]);
  return (
    <div role="status" data-export-news className="sr-only">
      <span key={last.key}>{last.text}</span>
    </div>
  );
}
