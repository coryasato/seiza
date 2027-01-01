/**
 * The right panel and its Log and Row tabs, as the design canvas's Frame C
 * draws it (`docs/DECISIONS.md`, "Scope", 2026-11-20, the log; the Row
 * tab is `rowview.tsx`'s): collapsed until the top bar's button opens it
 * (`core.ts`'s `setLogOpen`), each entry's command in Plex Mono (a drag's
 * words in its place), the reply, where it came from and when, and the way
 * back or "current" with its Undo, which runs the bar's `undo` and has no
 * key. The entries are the app's (`state.ts`, `LogEntry`):
 * this draws them and calls `back_to`. At a phone the panel is a sheet
 * over the lower part of the table (Phone 3), Base UI's Drawer, not modal,
 * so the table above stays in reach.
 *
 * Keys: Escape puts focus on the table and leaves the panel open; the
 * chrome isn't selectable, so select-all in a tab takes its entries or its
 * fields (`data-select-all`).
 */

import { Drawer } from '@base-ui/react/drawer';
import { Tabs } from '@base-ui/react/tabs';
import { type KeyboardEvent, type ReactNode, useLayoutEffect, useRef, useSyncExternalStore } from 'react';
import { ColumnList, menuTakes } from './columns.tsx';
import { EngineTab } from './engine.tsx';
import { act, backTo, canvasKeys, exportCalls, getPanelTab, getSheetTab, isLogOpen, type PanelTab, setLogOpen, setPanelTab, setSheetTab, type SheetTab, subscribeLog, subscribePanelTab, subscribeSheetTab } from './core.ts';
import { Icon, type IconName } from './icons.tsx';
import { openReadEditor } from './read.tsx';
import { RowView } from './rowview.tsx';
import type { FrameState, LogEntry, Origin, TopValue } from './state.ts';

export const useLogOpen = (): boolean => useSyncExternalStore(subscribeLog, isLogOpen, () => false);

/** Below Tailwind's `sm`, where the frame draws the phone's. */
const PHONE = '(width < 40rem)';
const subscribeMedia = (listener: () => void) => {
  const query = matchMedia(PHONE);
  query.addEventListener('change', listener);
  addEventListener('resize', listener);
  return () => {
    query.removeEventListener('change', listener);
    removeEventListener('resize', listener);
  };
};
export const usePhone = (): boolean => useSyncExternalStore(subscribeMedia, () => matchMedia(PHONE).matches, () => false);
const useViewportHeight = (): number => useSyncExternalStore(subscribeMedia, () => innerHeight, () => 0);

const ORIGIN_ICONS: Record<Origin, IconName> = {
  drop: 'pointer',
  pick: 'pointer',
  sample: 'pointer',
  click: 'pointer',
  typed: 'keyboard',
  pasted: 'clipboard',
  // Tycho's own entry: DuckDB stopped and was started again.
  tycho: 'database',
  link: 'pointer',
  // Views kept on this device, brought back as their file opened.
  device: 'database',
  // Another tab of the file's kept views: a change made there.
  tab: 'database',
};

const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });

/** `top`'s values as a short table: each value, its rows, and its share of
 *  the rows in view, most first (the log's entry and the bar's answer). */
export function TopValues({ values }: { values: TopValue[] }) {
  return (
    <table data-values className="w-full border-collapse text-xs leading-[17px] tabular-nums">
      <tbody>
        {values.map((value, index) => (
          <tr key={index} className="border-t border-border-subtle first:border-t-0">
            <td className="max-w-0 overflow-hidden py-0.5 pr-3 text-ellipsis whitespace-pre text-foreground" title={value.value}>
              {value.value}
            </td>
            <td className="w-px py-0.5 pr-2 text-right whitespace-nowrap text-foreground-muted">{value.count}</td>
            <td className="w-px py-0.5 text-right whitespace-nowrap text-foreground-subtle">{value.share}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** `undo`: what the current entry's Undo takes back, in the app's words. */
function Entry({ entry, current, undo }: { entry: LogEntry; current: boolean; undo: string | null }) {
  const back = entry.rereads ? 'Return to this view: the file is read again' : 'Return to this view';
  return (
    <li
      data-entry={entry.id}
      data-origin={entry.origin}
      data-reply={entry.replyKind}
      data-current={current || undefined}
      className="flex flex-col gap-1 border-b border-border-subtle py-[9px] pr-2 pl-3"
    >
      <div className="flex min-h-[26px] items-center gap-2">
        {entry.command !== null ? (
          <span data-command className="min-w-0 flex-1 font-mono text-xs leading-[17px] [overflow-wrap:anywhere] whitespace-pre-wrap text-foreground">{entry.command}</span>
        ) : (
          <span data-words className="min-w-0 flex-1 text-[12.5px] leading-[17px] whitespace-pre-wrap text-foreground">{entry.words}</span>
        )}
        {current ? (
          <>
            <span className="shrink-0 rounded px-1.5 py-px text-[10.5px] whitespace-nowrap text-accent select-none bg-accent-tint">current</span>
            {undo !== null && (
              <button
                type="button"
                data-undo
                onClick={() => act('undo')}
                aria-label={undo}
                title={undo}
                className="h-[26px] shrink-0 cursor-pointer rounded-md px-1.5 text-[11.5px] whitespace-nowrap text-foreground-muted select-none hover:bg-surface-raised hover:text-foreground"
              >
                Undo
              </button>
            )}
          </>
        ) : (
          entry.back && (
            <button
              type="button"
              data-back
              onClick={() => backTo(entry.id)}
              aria-label={back}
              title={back}
              className="flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle select-none hover:bg-surface-raised hover:text-foreground"
            >
              <Icon name="restore" />
            </button>
          )
        )}
      </div>
      <div className={`text-xs leading-[17px] [overflow-wrap:anywhere] tabular-nums ${entry.replyKind === 'error' ? 'text-error' : 'text-foreground-muted'}`}>{entry.reply}</div>
      {entry.values.length > 0 && <TopValues values={entry.values} />}
      {/* An export's values written as text, a line a column (Export 16
          to 18). */}
      {entry.wrote.map((line) => (
        <div key={line} data-wrote-line className="text-xs leading-[17px] text-pretty [overflow-wrap:anywhere] text-foreground-muted tabular-nums">
          {line}
        </div>
      ))}
      {/* A downloaded export's copy kept in the browser (Export 7): saved
          again from there, while it's kept. */}
      {entry.saveAgain && (
        <div data-save-again className="mt-1 flex items-start gap-2.5">
          <button
            type="button"
            onClick={() => exportCalls.saveAgain(entry.id)}
            className="h-[26px] shrink-0 cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] whitespace-nowrap text-foreground select-none hover:bg-surface-raised"
          >
            Save again
          </button>
          <span className="text-[11.5px] leading-4 text-pretty text-foreground-subtle">{entry.saveAgain}</span>
        </div>
      )}
      {entry.read.map((line) => (
        <div key={line} data-read-line className="text-xs leading-[17px] text-pretty [overflow-wrap:anywhere] text-foreground-muted">
          {line}
        </div>
      ))}
      {entry.said.map((said) => (
        <div key={`${said.action} ${said.column} ${said.text}`} data-said={said.action || 'said'} className="mt-1.5 flex flex-col items-start gap-2 rounded-md border border-border-strong bg-background px-2.5 py-2 text-xs leading-[17px] text-pretty [overflow-wrap:anywhere] text-foreground">
          {/* A sheet's line may be of no one column, or follow its column's
              name with a colon. */}
          <span>
            {said.column && <span className="font-mono">{said.column}</span>}
            {said.column && !said.text.startsWith(':') ? ' ' : ''}
            {said.text}
          </span>
          {/* The editor, the column added to "Read as numbers" or "Read as
              dates", or the dates' field or the header's row focused. */}
          {said.button && (
            <button
              type="button"
              data-read={said.action}
              onClick={(event) =>
                openReadEditor(
                  said.action === 'numbers'
                    ? { add: { column: said.column, as: 'numbers' } }
                    : said.action === 'as-dates'
                      ? { add: { column: said.column, as: 'dates' } }
                      : { focus: said.action === 'header' ? 'header' : 'dates' },
                  event.currentTarget,
                )
              }
              className="h-[26px] cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] whitespace-nowrap text-foreground select-none hover:bg-surface-raised"
            >
              {said.button}
            </button>
          )}
        </div>
      ))}
      <div className="flex items-center gap-[5px] text-[10.5px] text-foreground-subtle">
        <Icon name={ORIGIN_ICONS[entry.origin]} size={11} />
        <span>
          {/* Tycho's own entry is named as the app is. */}
          {entry.origin === 'tycho' ? 'Tycho' : entry.origin === 'tab' ? 'another tab' : entry.origin} · <time dateTime={new Date(entry.at).toISOString()}>{clock.format(entry.at)}</time>
        </span>
      </div>
    </li>
  );
}

/** The entries, oldest first, kept scrolled to the newest as one is added,
 *  and the foot. */
function LogBody({ log }: { log: FrameState['log'] }) {
  const list = useRef<HTMLOListElement>(null);
  const last = log.entries.at(-1)?.id;
  useLayoutEffect(() => {
    const node = list.current?.parentElement;
    if (node) node.scrollTop = node.scrollHeight;
  }, [last]);
  return (
    <>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <ol ref={list} data-select-all aria-label="Steps" className="m-0 list-none p-0 select-text">
          {log.entries.map((entry) => (
            <Entry key={entry.id} entry={entry} current={entry.id === log.current} undo={entry.id === log.current ? log.undo : null} />
          ))}
        </ol>
      </div>
      <div className="flex shrink-0 items-center gap-1.5 border-t border-border px-3 py-2 text-[11px] text-foreground-subtle">
        <Icon name="lock" size={12} />
        <span>Replies are Tycho&rsquo;s own. Nothing is sent to a model.</span>
      </div>
    </>
  );
}

/** Escape gives the table the keys, the panel left open; select-all takes
 *  the tab's entries or fields alone. */
function panelKeys(event: KeyboardEvent<HTMLElement>): void {
  // A key from a popup the panel opened (a column's menu, the
  // show-and-hide list) is that popup's: React passes a portal's events up.
  if (!event.currentTarget.contains(event.target as Node)) return;
  if (event.key === 'Escape') {
    if (menuTakes(event)) return;
    event.preventDefault();
    canvasKeys()?.focus({ preventScroll: true });
  } else if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'a') {
    // A field's own text box isn't the tab's (none yet; the filters'
    // editors will be).
    const target = event.target as HTMLElement;
    if (target.closest('input, textarea, [contenteditable]')) return;
    const body = event.currentTarget.querySelector('[data-select-all]');
    if (!body) return;
    event.preventDefault();
    getSelection()?.selectAllChildren(body);
  }
}

/** The tabs' row: the panel's tabs (Log, Row, and Engine; at a phone,
 *  Columns, Row, Log, and Engine, as Phone 2 draws the first three), and at
 *  a phone the sheet's Close at its end. A wide page's panel has no button
 *  of its own: the top bar's collapses it. */
function TabRow({ phone, end }: { phone: boolean; end?: ReactNode }) {
  const tabs: [SheetTab, string][] = phone
    ? [
        ['columns', 'Columns'],
        ['row', 'Row'],
        ['log', 'Log'],
        ['engine', 'Engine'],
      ]
    : [
        ['log', 'Log'],
        ['row', 'Row'],
        ['engine', 'Engine'],
      ];
  return (
    <div className={`flex shrink-0 items-center justify-between border-b border-border pr-1.5 pl-0.5 select-none ${phone ? 'h-10' : 'h-9'}`}>
      <Tabs.List className="flex">
        {tabs.map(([value, label]) => (
          <Tabs.Tab
            key={value}
            value={value}
            className={`cursor-pointer px-2.5 text-foreground-muted data-[active]:font-medium data-[active]:text-foreground data-[active]:shadow-[inset_0_-2px_0_var(--accent)] ${phone ? 'h-10 px-3 text-[13px]' : 'h-9 text-[12.5px]'}`}
          >
            {label}
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {end}
    </div>
  );
}

const iconButton = 'flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle hover:bg-surface-raised hover:text-foreground';

const usePanelTab = (): PanelTab => useSyncExternalStore(subscribePanelTab, getPanelTab, () => 'log');

/** At a wide page: a column at the right, beside the table, on the tab it
 *  was left at (Row once a cell's row is opened). */
function SidePanel({ state }: { state: FrameState }) {
  const tab = usePanelTab();
  return (
    <Tabs.Root
      value={tab}
      onValueChange={(value: PanelTab) => setPanelTab(value)}
      render={<aside id="log" aria-label="Panel" />}
      onKeyDown={panelKeys}
      className="flex min-h-0 w-[344px] flex-col overflow-hidden border-l border-border bg-surface [grid-area:side]"
    >
      {/* No collapse button of its own: the top bar has it. */}
      <TabRow phone={false} />
      <Tabs.Panel value="log" className="flex min-h-0 flex-1 flex-col outline-none">
        <LogBody log={state.log} />
      </Tabs.Panel>
      <Tabs.Panel value="row" className="flex min-h-0 flex-1 flex-col outline-none">
        <RowView state={state} />
      </Tabs.Panel>
      <Tabs.Panel value="engine" className="flex min-h-0 flex-1 flex-col outline-none">
        <EngineTab state={state} shown={tab === 'engine'} />
      </Tabs.Panel>
    </Tabs.Root>
  );
}

/** How tall the phone's sheet opens: the design's (470 px of a 760 px
 *  page), with the table and its selected row in sight above; it drags to
 *  the page's height under the top bar, and down to close. */
const SHEET_OPENS = 0.62;
const TOP_BAR = 44;

const useSheetTab = (): SheetTab => useSyncExternalStore(subscribeSheetTab, getSheetTab, () => 'columns');

/** At a phone: the panels' sheet over the lower part of the table, its
 *  tabs Columns, Row, and Log (Phone 1, 2, and 3), on the tab it was left
 *  at. */
function Sheet({ state, open }: { state: FrameState; open: boolean }) {
  const height = useViewportHeight();
  const tab = useSheetTab();
  const full = Math.max(height - TOP_BAR, 1);
  return (
    <Drawer.Root
      open={open}
      // Pressing the table, or focus going to it, leaves the sheet open:
      // the table above it is what its steps act on.
      modal={false}
      disablePointerDismissal
      snapPoints={[SHEET_OPENS, full]}
      onOpenChange={(next, details) => {
        // Escape is the panel's own (`panelKeys`): the table takes the keys
        // and the sheet stays.
        if (!next && details.reason === 'escape-key') return;
        setLogOpen(next);
      }}
    >
      <Drawer.Portal>
        <Drawer.Viewport className="pointer-events-none fixed inset-0 z-[15] flex items-end">
          <Drawer.Popup
            id="log-sheet"
            aria-label="Panels"
            onKeyDown={panelKeys}
            style={{ height: full }}
            className="pointer-events-auto flex w-full flex-col overflow-hidden rounded-t-[14px] border-t border-border-strong bg-surface shadow-[0_-12px_32px_var(--shadow)] outline-none touch-none [padding-bottom:max(0px,calc(var(--drawer-snap-point-offset)+var(--drawer-swipe-movement-y)))] [transform:translateY(calc(var(--drawer-snap-point-offset)+var(--drawer-swipe-movement-y)))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] data-[ending-style]:[padding-bottom:0] data-[starting-style]:[padding-bottom:0] data-[swiping]:select-none motion-reduce:transition-none"
          >
            <div aria-hidden="true" className="flex h-3.5 shrink-0 items-center justify-center">
              <span className="h-1 w-9 rounded-sm bg-border-strong" />
            </div>
            <Tabs.Root value={tab} onValueChange={(value: SheetTab) => setSheetTab(value)} className="flex min-h-0 flex-1 flex-col">
              <TabRow
                phone
                end={
                  <Drawer.Close aria-label="Close" className={iconButton}>
                    <Icon name="x" />
                  </Drawer.Close>
                }
              />
              <Tabs.Panel value="columns" render={<Drawer.Content />} className="flex min-h-0 flex-1 flex-col outline-none touch-auto">
                <ColumnList state={state} />
              </Tabs.Panel>
              <Tabs.Panel value="row" render={<Drawer.Content />} className="flex min-h-0 flex-1 flex-col outline-none touch-auto">
                <RowView state={state} />
              </Tabs.Panel>
              <Tabs.Panel value="log" render={<Drawer.Content />} className="flex min-h-0 flex-1 flex-col outline-none touch-auto">
                <LogBody log={state.log} />
              </Tabs.Panel>
              <Tabs.Panel value="engine" render={<Drawer.Content />} className="flex min-h-0 flex-1 flex-col outline-none touch-auto">
                <EngineTab state={state} shown={open && tab === 'engine'} />
              </Tabs.Panel>
            </Tabs.Root>
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}

/** The panel, while a file is open: a column, or at a phone the sheet. */
export function LogPanel({ state }: { state: FrameState }) {
  const open = useLogOpen();
  const phone = usePhone();
  // Its column kept while another file opens in the last one's place.
  if (open && !phone && state.coming !== null) return <aside data-coming-panel="log" aria-hidden="true" className="min-h-0 w-[344px] border-l border-border bg-surface [grid-area:side]" />;
  if (!state.file) return null;
  if (phone) return <Sheet state={state} open={open} />;
  return open ? <SidePanel state={state} /> : null;
}

/** The top bar's button: the panel, opened and collapsed. Pressed through
 *  `data-action`, as every control the page may show before React is. */
export function LogButton() {
  const open = useLogOpen();
  const phone = usePhone();
  const label = phone ? 'Open the panels' : 'The panel';
  return (
    <button type="button" data-action="log" aria-label={label} aria-pressed={open} title={phone ? label : 'Show or hide the panel'} className={`${iconButton} aria-pressed:text-foreground`}>
      <Icon name="panelr" />
    </button>
  );
}
