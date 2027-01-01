/**
 * The page's frame around the table, as the design canvas draws it
 * (`docs/DECISIONS.md`, "Scope", 2026-11-20 and 2026-11-21), scaled back
 * to what Tycho has now: the top bar (the file's name and its menu of
 * facts, the current view and its list, `views.tsx`, and the command bar,
 * `bar.tsx`), the first screen (the bar, open), the right panel's log
 * (`log.tsx`), the status bar, and the drop's haze; at a phone, no status
 * bar, its facts at the head of the views list in the top bar and the
 * engine's state a line under the toolbar. React draws the state the app
 * publishes (`state.ts`), the left panel's views and column list
 * (`views.tsx`, `columns.tsx`), and the
 * table's menus (`menus.tsx`); what a control does is `core.ts`'s, by its `data-action`,
 * so the prerendered page works before React loads. Rendered to HTML at
 * build time (`prerender.tsx`) and hydrated after the first frame
 * (`hydrate.tsx`).
 */

import { CSPProvider } from '@base-ui/react/csp-provider';
import { Drawer } from '@base-ui/react/drawer';
import { Menu } from '@base-ui/react/menu';
import { Popover } from '@base-ui/react/popover';
import { useRef, useState, useSyncExternalStore } from 'react';
import { Address } from './ask.tsx';
import { act, getFirstAsk, subscribeFirstAsk, turnOff } from './core.ts';
import { CommandBox, LastAnswer, TopBarCommand } from './bar.tsx';
import { ColumnsButton, ColumnsPanel, useColumnsOpen } from './columns.tsx';
import { Icon, Logo } from './icons.tsx';
import { LogButton, LogPanel } from './log.tsx';
import { Menus } from './menus.tsx';
import { Notice } from './notice.tsx';
import { FILE_MENU, openReadEditor, ReadEditorView, ReadNews } from './read.tsx';
import { GroupEditor } from './group.tsx';
import { Toolbar } from './toolbar.tsx';
import { getState, INITIAL, subscribe, type FrameState, type Line, type ReadFacts, type SheetView } from './state.ts';
import { ComingRows, TaskHaze, TaskNews, TasksButton, useShownTasks } from './tasks.tsx';
import { DensityMenu, Readout, SpokenReadout } from './summary.tsx';
import { ExportNews, ShareButton } from './share.tsx';
import { TotalsRow } from './totals.tsx';
import { RowsAsk } from './rowsask.tsx';
import { TopBarViews } from './views.tsx';
import { TrustNews } from './connections.tsx';
import { KeptFiles, KeptNews } from './keptfiles.tsx';
import { chooseWord, LinkLine, shownBlock } from './link.tsx';

/** The app's state; the prerendered page's while hydrating. */
const useFrame = (): FrameState => useSyncExternalStore(subscribe, getState, () => INITIAL);

/** A credit's site (`planet4589.org/space/gcat`) as a link: a lowercase
 *  host with a path, so a version (`2.1`) or an initial (`J.McDowell`)
 *  isn't taken for one. */
function Credit({ text }: { text: string }) {
  const site = /\b[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,}\/[^\s),]*/.exec(text);
  if (!site) return <>{text}</>;
  const before = text.slice(0, site.index);
  const after = text.slice(site.index + site[0].length);
  return (
    <>
      {before}
      <a href={`https://${site[0]}`} target="_blank" rel="noreferrer" className="underline decoration-border-strong underline-offset-3 hover:text-foreground">
        {site[0]}
      </a>
      {after}
    </>
  );
}

function Dot({ state }: { state: FrameState['engine']['state'] }) {
  const color = state === 'ready' ? 'bg-ok' : state === 'loading' ? 'bg-accent' : 'bg-error';
  return <span aria-hidden="true" className={`size-1.5 shrink-0 rounded-full ${color}`} />;
}

const RetryButton = () => (
  <button type="button" data-action="retry" className="h-[18px] cursor-pointer rounded border border-border-strong px-1.5 text-[11px] text-foreground hover:bg-surface-raised">
    Retry
  </button>
);

const engineDown = (state: FrameState) => state.engine.state === 'failed' || state.engine.state === 'stopped';

/** The page didn't finish loading: React's chunk failed after the first
 *  frame, so nothing else here can say what the app says. Prerendered,
 *  shown by the root's `data-unloaded` (`main.ts`, `loadReact`), its
 *  Retry `core.ts`'s `retry-load`, which works before React. Its words are
 *  the page's: the app's can't be drawn without React. */
const UNLOADED = "Tycho didn't finish loading";
function Unloaded() {
  return (
    <span className="unloaded-only items-center gap-1.5">
      <span aria-hidden="true" className="size-1.5 shrink-0 rounded-full bg-error" />
      <span className="text-error">{UNLOADED}</span>
      <button type="button" data-action="retry-load" className="h-[18px] cursor-pointer rounded border border-border-strong px-1.5 text-[11px] text-foreground hover:bg-surface-raised">
        Retry
      </button>
    </span>
  );
}

/** At a phone, the views list's head (Views at a phone): the file's name
 *  and facts, the engine's state, and the sample's credit, which the
 *  file's menu holds at a wide page. */
function PhoneFileHead({ state, close }: { state: FrameState; close: () => void }) {
  const file = state.file!;
  return (
    <div data-file-head className="flex shrink-0 flex-col gap-1 border-b border-border px-3.5 py-2.5 text-xs text-foreground-muted">
      <span className="flex min-w-0 items-center gap-1.5 text-[13px] font-medium text-foreground">
        <Icon name="file" className="text-foreground-muted" />
        <bdi className="min-w-0 truncate">{file.name}</bdi>
      </span>
      <span className="tabular-nums">
        {file.facts}
        {file.sample && ' · the sample'}
      </span>
      {file.load && <span className="tabular-nums">{file.load}</span>}
      {file.notes.map((note) => (
        <span key={note.text} className={note.error ? 'text-error' : ''}>
          {note.text}
        </span>
      ))}
      <span className="flex items-center gap-1.5">
        <Dot state={state.engine.state} />
        <span>{state.engine.text}</span>
        <WhereFrom state={state} dot close={close} />
      </span>
      {file.credit && (
        <span className="leading-[18px]">
          <Credit text={file.credit} />
        </span>
      )}
      {file.sheet && <PhoneSheets sheet={file.sheet} file={file.name} done={close} />}
      {file.read && <HowRead read={file.read} editable={file.editor !== null || file.sheetEditor !== null} done={close} />}
    </div>
  );
}

/** A sheet's row in either list (Excel 7 and 18): the one open checked, a
 *  hidden one marked, a chart not pressable, each sheet's views counted.
 *  Its press is the command the app wrote (`read sheet "March"`). */
function sheetRow(item: SheetView['sheets'][number], big: boolean) {
  return (
    <>
      <span className="flex w-3.5 shrink-0">{item.open && <Icon name="check" size={14} className="text-accent" />}</span>
      <bdi className={`min-w-0 flex-1 truncate text-[13px] ${item.pressable ? 'text-foreground' : 'text-foreground-subtle'} ${item.open ? 'font-medium' : ''}`}>{item.name}</bdi>
      <span className={`shrink-0 whitespace-nowrap text-foreground-subtle ${big ? 'text-xs' : 'text-[11.5px]'}`}>{item.note}</span>
    </>
  );
}

/** Another sheet, beside the file's name in the top bar (Excel 6 and 7;
 *  `docs/DECISIONS.md`, "Scope", 2026-12-30, "Another sheet is chosen beside
 *  the file's name…"): drawn for a workbook of several sheets alone. One
 *  press opens one; Escape and focus are the menu's own. */
function SheetControl({ sheet }: { sheet: SheetView }) {
  return (
    <Menu.Root>
      <span aria-hidden="true" className="text-[13px] text-foreground-subtle">
        ·
      </span>
      <Menu.Trigger
        data-sheet-control
        aria-label={`Sheet ${sheet.name}, ${sheet.place}: choose another`}
        className="flex h-7 min-w-0 shrink cursor-pointer items-center gap-1.5 rounded-md border border-transparent px-2 text-[13px] font-medium text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent data-[popup-open]:border-accent data-[popup-open]:bg-surface-raised"
      >
        <bdi className="min-w-0 max-w-[220px] truncate">{sheet.name}</bdi>
        <Icon name="chevd" size={12} className="text-foreground-subtle" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="start" sideOffset={6} collisionPadding={8} className="z-20 outline-none">
          <Menu.Popup data-sheets className="max-h-[min(420px,var(--available-height))] w-[288px] max-w-[calc(100vw-16px)] overflow-y-auto rounded-[10px] border border-border-strong bg-surface p-1.5 shadow-[0_16px_40px_var(--shadow)] outline-none select-none">
            <Menu.RadioGroup value={sheet.name}>
              {sheet.sheets.map((item) => (
                <Menu.RadioItem
                  key={item.name}
                  value={item.name}
                  data-sheet={item.name}
                  disabled={!item.pressable}
                  onClick={() => item.open || act(item.command)}
                  className="flex min-h-[30px] cursor-pointer items-center gap-2.5 rounded-md px-2.5 outline-none data-[disabled]:cursor-default data-[highlighted]:bg-surface-active"
                >
                  {sheetRow(item, false)}
                </Menu.RadioItem>
              ))}
            </Menu.RadioGroup>
            <div className="mx-1 my-1.5 h-px bg-border" />
            <div className="px-2.5 pt-0.5 pb-1.5 text-[11.5px] leading-4 text-pretty text-foreground-subtle">{sheet.foot}</div>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

/** At a phone, the sheet at the head of the views list (Excel 17), and its
 *  list in a sheet from the foot (Excel 18). A sheet chosen closes both. */
function PhoneSheets({ sheet, file, done }: { sheet: SheetView; file: string; done: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <Drawer.Root open={open} onOpenChange={setOpen}>
      <Drawer.Trigger data-sheet-control className="mt-1.5 mb-0.5 flex h-9 w-full cursor-pointer items-center gap-2 rounded-md border border-border-strong bg-surface-raised px-2.5 text-[13px] text-foreground outline-none focus-visible:border-accent">
        <span className="text-foreground-subtle">Sheet</span>
        <bdi className="min-w-0 flex-1 truncate text-left font-medium">{sheet.name}</bdi>
        <span className="text-[11.5px] text-foreground-subtle">{sheet.place}</span>
        <Icon name="chevd" size={12} className="text-foreground-muted" />
      </Drawer.Trigger>
      <Drawer.Portal>
        <Drawer.Backdrop className="fixed inset-0 z-[27] bg-[var(--scrim)] transition-opacity duration-200 data-[ending-style]:opacity-0 data-[starting-style]:opacity-0" />
        <Drawer.Viewport className="fixed inset-0 z-[28] flex items-end">
          <Drawer.Popup
            data-sheets
            className="max-h-[calc(100dvh-24px)] w-full overflow-hidden rounded-t-[14px] border-t border-border-strong bg-surface pb-[env(safe-area-inset-bottom)] shadow-[0_-12px_32px_var(--shadow)] outline-none select-none [transform:translateY(var(--drawer-swipe-movement-y))] transition-transform duration-[300ms] ease-[cubic-bezier(0.32,0.72,0,1)] data-[ending-style]:[transform:translateY(calc(100%+2px))] data-[starting-style]:[transform:translateY(calc(100%+2px))] motion-reduce:transition-none"
          >
            <div aria-hidden="true" className="flex h-3.5 items-center justify-center">
              <span className="h-1 w-9 rounded-sm bg-border-strong" />
            </div>
            <Drawer.Content>
              <div className="flex h-10 items-center justify-between pr-1.5 pl-3.5">
                <Drawer.Title className="m-0 min-w-0 truncate text-sm font-medium text-foreground">
                  Sheets of <bdi>{file}</bdi>
                </Drawer.Title>
                <Drawer.Close aria-label="Close" className="flex size-9 cursor-pointer items-center justify-center rounded-md text-foreground-subtle hover:bg-surface-raised hover:text-foreground">
                  <Icon name="x" size={14} />
                </Drawer.Close>
              </div>
              <div role="radiogroup" aria-label={`Sheets of ${file}`} className="flex max-h-[60dvh] flex-col overflow-y-auto px-1.5 pb-2">
                {sheet.sheets.map((item) => (
                  <button
                    key={item.name}
                    type="button"
                    role="radio"
                    aria-checked={item.open}
                    data-sheet={item.name}
                    disabled={!item.pressable}
                    onClick={() => {
                      setOpen(false);
                      if (item.open) return;
                      done();
                      act(item.command);
                    }}
                    className="flex min-h-11 cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-left outline-none focus-visible:bg-surface-active disabled:cursor-default"
                  >
                    {sheetRow(item, true)}
                  </button>
                ))}
              </div>
              <div className="border-t border-border px-4 py-2.5 text-xs leading-[17px] text-pretty text-foreground-subtle">{sheet.foot}</div>
            </Drawer.Content>
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}

/** How a file was read (Read 1 and 7, JSONL 5): "How it was read", a row
 *  a fact, the foot, and for a CSV (`editable`) "Read it differently…",
 *  which closes the menu (`done`) and opens the editor; a JSON Lines
 *  file's reading is never corrected. */
function HowRead({ read, editable, done }: { read: ReadFacts; editable: boolean; done: () => void }) {
  return (
    <div data-read-facts className="flex flex-col gap-1.5">
      <span className="h-px bg-border" />
      <span className="pt-0.5 text-[11.5px] font-medium text-foreground-muted">How it was read</span>
      <dl className="m-0 flex flex-col gap-1.5">
        {read.rows.map((row) => (
          <div key={row.label} data-fact={row.label} className="flex items-baseline justify-between gap-3">
            <dt className="shrink-0 text-foreground-muted">{row.label}</dt>
            <dd className="m-0 min-w-0 text-right text-foreground [overflow-wrap:anywhere]">{row.value}</dd>
          </div>
        ))}
      </dl>
      <span className="text-[11.5px] leading-4 text-pretty text-foreground-subtle">{read.foot}</span>
      {editable && (
        <button
          type="button"
          data-read-open
          onClick={() => {
            done();
            openReadEditor({}, document.getElementById(FILE_MENU));
          }}
          className="mt-1 h-[26px] self-start cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] text-foreground hover:bg-surface-raised"
        >
          Read it differently…
        </button>
      )}
    </div>
  );
}

/** The file's name, and under it what's known about the file: a CSV's
 *  how it was read with them. */
function FileMenu({ state }: { state: FrameState }) {
  const file = state.file!;
  const [open, setOpen] = useState(false);
  // "Read it differently…" closes it and the editor takes focus: its
  // closing gives none back to the file's name.
  const toEditor = useRef(false);
  return (
    <Popover.Root
      open={open}
      onOpenChange={(now) => {
        if (now) toEditor.current = false;
        setOpen(now);
      }}
    >
      <Popover.Trigger id={FILE_MENU} className="flex h-7 min-w-0 cursor-pointer items-center gap-1.5 rounded-md px-1.5 text-[13px] font-medium text-foreground hover:bg-surface-raised data-[popup-open]:bg-surface-raised">
        <Icon name="file" className="text-foreground-muted" />
        <bdi className="min-w-0 truncate">{file.name}</bdi>
        <Icon name="chevd" size={12} className="text-foreground-subtle" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="start" sideOffset={6} className="z-20">
          <Popover.Popup finalFocus={() => !toEditor.current} className={`flex ${file.remote ? 'w-[400px]' : 'w-[380px]'} max-w-[calc(100vw-16px)] flex-col gap-2 rounded-[10px] border border-border-strong bg-surface px-3.5 py-3 text-xs text-foreground-muted shadow-[0_16px_40px_var(--shadow)] outline-none`}>
            <Popover.Title className="m-0 text-[13px] font-medium text-foreground [overflow-wrap:anywhere]">
              <bdi>{file.name}</bdi>
            </Popover.Title>
            <span className="tabular-nums">
              {file.facts}
              {file.sample && ' · the sample'}
            </span>
            {file.load && <span className="tabular-nums">{file.load}</span>}
            {file.notes.map((note) => (
              <span key={note.text} className={note.error ? 'text-error' : ''}>
                {note.text}
              </span>
            ))}
            {/* Where its rows come from, and what the host learns (URL 10). */}
            {file.remote && (
              <>
                <span className="h-px bg-border" />
                <span data-remote-read className="flex items-center gap-1.5 text-foreground tabular-nums">
                  <Icon name="link" size={13} className="shrink-0 text-foreground-muted" />
                  {file.remote.soFar}
                </span>
                <Address shown={file.remote.shown} host={file.remote.host} size={11.5} />
                <span className="leading-[18px] text-pretty">{file.remote.learns}</span>
              </>
            )}
            {file.read && (
              <HowRead
                read={file.read}
                editable={file.editor !== null || file.sheetEditor !== null}
                done={() => {
                  toEditor.current = true;
                  setOpen(false);
                }}
              />
            )}
            {file.credit && (
              <>
                <span className="h-px bg-border" />
                <span className="leading-[18px]">
                  <Credit text={file.credit} />
                </span>
              </>
            )}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** The page in its remote state, beside the theme button (URL 2, 3, 5,
 *  15): drawn from the page's mark, so the prerendered page has it; its
 *  menu says what the state is and turns it off. */
const REMOTE_MODE = 'This page can read files from other sites';
function Globe({ state }: { state: FrameState }) {
  return (
    <Popover.Root>
      <Popover.Trigger
        data-globe=""
        aria-label={REMOTE_MODE}
        title={REMOTE_MODE}
        className="remote-only relative flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-muted hover:bg-surface-raised data-[popup-open]:bg-surface-raised"
      >
        <Icon name="globe" />
        <span aria-hidden="true" className="absolute top-[3px] right-[3px] size-1.5 rounded-full bg-ok shadow-[0_0_0_1.5px_var(--surface)]" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} className="z-20">
          <Popover.Popup data-globe-menu="" className="w-[340px] max-w-[calc(100vw-16px)] rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none">
            <div className="flex flex-col gap-2 px-3.5 py-3">
              <Popover.Title className="m-0 flex items-center gap-[7px] text-[13px] font-medium text-foreground">
                <span aria-hidden="true" className="size-1.5 shrink-0 rounded-full bg-ok" />
                {REMOTE_MODE}
              </Popover.Title>
              <Popover.Description className="m-0 text-xs leading-[18px] text-pretty text-foreground-muted">
                You allowed it to open a file from a URL. A file from this device still stays in this tab. Turned off, the page connects to nothing but Tycho. Another tab keeps the state it loaded in until it reloads.
              </Popover.Description>
            </div>
            <div className="flex items-center gap-2.5 border-t border-border px-3.5 py-2.5">
              <button type="button" data-turn-off="" onClick={turnOff} className="h-7 shrink-0 cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] whitespace-nowrap text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent">
                Turn off
              </button>
              <span className="min-w-0 text-[11.5px] leading-4 text-pretty text-foreground-subtle">
                The page reloads
                {state.file && (
                  <>
                    , and <bdi>{state.file.name}</bdi> closes
                  </>
                )}
                .
              </span>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** Where the rows come from, in the status bar (and the phone's file
 *  head, `dot` its separator): "Local only" on the strict page; in the
 *  remote state, a remote file's host and what's been read (URL 2), a
 *  file from the device "Stays in this tab" (URL 7), and with none,
 *  nothing (URL 5). By the page's mark, so the prerendered page draws
 *  either. With a file open the line is the door to the Engine tab's
 *  Connections section (Trust 1, 8, and 9), in either state; before one
 *  it's text, since the panels come with a file (Option C2). `close`: the
 *  phone's views list, which the press closes as the sheet opens. */
const DOOR = 'What this page connects to: the Engine tab';
function WhereFrom({ state, dot, close }: { state: FrameState; dot?: boolean; close?: () => void }) {
  const phone = !!close;
  const words = (icon: 'lock' | 'link', text: string, className: string) => {
    const inner = (
      <>
        <Icon name={icon} size={12} className="shrink-0" />
        <span className="min-w-0 truncate tabular-nums">{text}</span>
      </>
    );
    return (
      <span data-where-from="" className={`flex min-w-0 items-center gap-[5px] ${className}`}>
        {dot && <span className="mr-1">·</span>}
        {state.file ? (
          <button
            type="button"
            data-action="connections"
            aria-label={`${text}: what this page connects to, in the Engine tab`}
            title={DOOR}
            onClick={close}
            className={
              phone
                ? '-ml-0.5 flex h-[22px] min-w-0 cursor-pointer items-center gap-[5px] rounded border border-border-strong px-1.5 text-foreground-muted outline-none hover:bg-surface-raised focus-visible:border-accent'
                : '-mx-1.5 flex h-5 min-w-0 cursor-pointer items-center gap-[5px] rounded px-1.5 outline-none hover:bg-surface-active hover:text-foreground focus-visible:ring-1 focus-visible:ring-accent'
            }
          >
            {inner}
            {phone && <Icon name="chevr" size={11} className="shrink-0 text-foreground-subtle" />}
          </button>
        ) : (
          inner
        )}
      </span>
    );
  };
  const remote = state.file?.remote;
  return (
    <>
      {words('lock', 'Local only', 'strict-only')}
      {remote ? words('link', remote.status, 'remote-only') : state.file && words('lock', 'Stays in this tab', 'remote-only')}
    </>
  );
}

function TopBar({ state }: { state: FrameState }) {
  const columnsOpen = useColumnsOpen();
  // At a phone the tasks' button takes the theme button's place (Task 3).
  const tasks = useShownTasks(state.tasks).length > 0;
  // Another file opening in the last one's place: its name, and the rest
  // of the bar where it was, taking no press until its rows are in.
  const coming = state.coming;
  const workbench = state.file !== null || coming !== null;
  return (
    // The bar in the middle, the file's name and the page's buttons in
    // two equal sides, so it stays centered.
    <header className="z-10 flex h-11 items-center gap-3 border-b border-border bg-surface pr-2.5 pl-3 [grid-area:top] max-sm:gap-2">
      <div className="flex min-w-0 flex-1 items-center gap-2.5">
        {workbench && <ColumnsButton />}
        <div className="flex shrink-0 items-center gap-[7px]">
          <Logo />
          <span className={`text-[13.5px] font-semibold tracking-[-0.01em] text-foreground ${workbench ? 'max-sm:hidden' : ''}`}>Tycho</span>
        </div>
        {coming !== null && (
          <span data-coming-file className="flex min-w-0 items-center gap-2.5">
            <span aria-hidden="true" className="h-4 w-px shrink-0 bg-border-strong max-sm:hidden" />
            <span className="flex h-7 min-w-0 items-center gap-1.5 px-1.5 text-[13px] font-medium text-foreground-muted">
              <Icon name="file" />
              <bdi className="min-w-0 truncate">{coming}</bdi>
            </span>
          </span>
        )}
        {state.file && (
          <>
            {/* At a wide page the file's menu, then the current view: a
                button opening the views list while the panel that holds
                it is closed (Views 2). At a phone the views list's button
                in their place, headed by the file's facts. */}
            <span className="contents max-sm:hidden">
              <span aria-hidden="true" className="h-4 w-px shrink-0 bg-border-strong" />
              <FileMenu state={state} />
              {state.file?.sheet && <SheetControl sheet={state.file.sheet} />}
              <Icon name="chevr" size={12} className="text-foreground-subtle" />
              <TopBarViews state={state} menu={!columnsOpen} />
            </span>
            <TopBarViews state={state} menu head={(close) => <PhoneFileHead state={state} close={close} />} className="flex-1 sm:hidden" />
          </>
        )}
      </div>
      {workbench && (
        <span className="contents" inert={coming !== null}>
          <TopBarCommand state={state} />
        </span>
      )}
      <div className="flex min-w-0 items-center justify-end gap-1.5 sm:flex-1">
        {workbench && (
          <span className="contents" inert={coming !== null}>
            <ShareButton state={state} />
          </span>
        )}
        {state.file && <TasksButton state={state} />}
        <Globe state={state} />
        <button
          type="button"
          data-action="theme"
          aria-label="Switch theme (Cmd/Ctrl+Shift+L)"
          title="Switch theme (Cmd/Ctrl+Shift+L)"
          className={`flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-muted hover:bg-surface-raised ${tasks ? 'max-sm:hidden' : ''}`}
        >
          {/* Both, shown by the theme: the page renders the same whatever it is. */}
          <Icon name="sun" className="theme-dark" />
          <Icon name="moon" className="theme-light" />
        </button>
        {workbench && <LogButton />}
      </div>
    </header>
  );
}

/** At a phone, where there's no status bar: the engine's state while it
 *  isn't ready, or the workbench's line, under the toolbar (Phone 5). With
 *  no file it takes the empty room over the first screen's heading, so the
 *  screen doesn't move as it goes (`frame.css`, `.phone-line`). */
function PhoneLine({ state }: { state: FrameState }) {
  // With no file the workbench's line is the first screen's own.
  const line: Line | null = state.engine.state === 'ready' ? (state.file ? state.message : null) : { text: state.engine.text, error: engineDown(state) };
  if (!line) return null;
  return (
    <div role="status" className="phone-line flex min-h-[26px] items-center gap-1.5 border-b border-border bg-surface px-3 py-1 text-[11.5px] text-foreground-muted [grid-area:line] sm:hidden">
      <span className="unloaded-hide flex items-center gap-1.5">
        {state.engine.state !== 'ready' && <Dot state={state.engine.state} />}
        <span className={line.error ? 'text-error' : ''}>{line.text}</span>
        {state.engine.retry && <RetryButton />}
      </span>
      <Unloaded />
    </div>
  );
}

/** The first screen: over a ghost of the table, a heading and the command
 *  bar, open, its rows the ways to open a file (`docs/DECISIONS.md`,
 *  "Scope", 2026-11-20, "The first screen is the command bar, open in a
 *  blank workbench"), a file from a URL among them (Start 1 and 3, Phone
 *  7, URL 5). Its line: the box's answer to what was typed in it, while
 *  the text stands, else the workbench's. */
function FirstScreen({ state }: { state: FrameState }) {
  const firstAsk = useSyncExternalStore(subscribeFirstAsk, getFirstAsk, () => null);
  // A file open: the table in its place, and its box not in the page at
  // all, so nothing fills a box no one sees (`docs/DECISIONS.md`, "Scope",
  // 2026-12-15, "The last answer is kept in the page…"). The prerendered
  // page has no file, so hydration draws the box, then this takes it out;
  // before React the prerendered one stays, hidden by CSS (`frame.css`).
  // Nor while another opens in its place: the workbench stays, and one
  // that's refused ends here.
  if (state.file || state.coming !== null) return null;
  const answered = state.answer && firstAsk !== null && state.answer.ask === firstAsk && state.answer.kind !== 'switch' && state.answer.kind !== 'url' ? state.answer : null;
  const line: Line | null = answered ? { text: answered.text, error: answered.error } : state.message;
  // A file from a URL refused: the alert's heading and its line, wide and
  // at a phone (URL 12, 15), in the line's place.
  const refused = !answered && state.refused;
  // A view's link waiting for its file: its keys and words in the foot.
  const block = shownBlock(state);
  return (
    // Over the canvas, which shows through (the perf panel draws there):
    // only its own controls take a press.
    <main id="first" className="pointer-events-none relative z-[1] overflow-hidden [grid-area:main]">
      <div aria-hidden="true" className="ghost absolute inset-0" />
      {/* The group (the heading, any line, the box, the instructions'
          link) in the middle row, its top fixed where the plain group is
          centered (half its 348.5px above the middle), so an ask taller
          than the rows grows downward and what arrives after the first
          paint moves nothing above it; the first row gives way only where
          the window is too short for the group. The kept files (Start 5)
          hang in the last row, scrolling where they're longer than the
          room. At a phone the group sits at the top. */}
      <div className="absolute inset-0 grid grid-rows-[minmax(0,calc(50%-174.25px))_auto_minmax(0,1fr)] justify-items-center p-6 max-sm:grid-rows-[0_auto_minmax(0,1fr)] max-sm:px-3 max-sm:pt-7">
      <div aria-hidden="true" />
      <div className="flex w-full flex-col items-center gap-[18px] max-sm:gap-4 [&>*]:pointer-events-auto">
        <h1 className="m-0 text-center text-[22px] leading-7 font-semibold tracking-[-0.015em] text-foreground max-sm:text-xl max-sm:leading-[26px]">
          <span className="max-sm:hidden">Drop a file, paste a URL, or pick one below</span>
          <span className="sm:hidden">Choose a file, or paste a URL</span>
        </h1>
        {refused && (
          <div data-refused="" role="alert" className="flex w-full max-w-[560px] items-start gap-2.5 rounded-[10px] border border-error bg-surface px-3.5 py-3 text-[13px] text-foreground">
            <Icon name="x" size={16} className="mt-px shrink-0 text-error" />
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="font-medium">{refused.title}</span>
              <span className="text-[12.5px] leading-[18px] text-pretty text-foreground-muted max-sm:hidden">{refused.detail}</span>
              <span className="text-[12.5px] leading-[18px] text-pretty text-foreground-muted sm:hidden">{refused.detailPhone}</span>
            </span>
            {/* The open's time passed in DuckDB's read: the worker is
                still held, so the way on is the Engine tab's own stop. */}
            {refused.restart && (
              <button type="button" data-action="restart-engine" className="h-[26px] shrink-0 cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] text-foreground hover:bg-surface-raised">
                Restart DuckDB
              </button>
            )}
          </div>
        )}
        {/* The footer's ask (URL 20) says what the open waits on in the
            box: no line above it. */}
        {line && !refused && !state.footer && (
          // The box's answer is said by the kept last answer
          // (`LastAnswer`); the workbench's own line, here.
          <div data-first-line="" role={answered ? undefined : line.error ? 'alert' : 'status'} className={`flex w-full max-w-[560px] items-start gap-2.5 rounded-[10px] border bg-surface px-3.5 py-3 text-[13px] ${line.error ? 'border-error text-foreground' : 'border-border text-foreground-muted'}`}>
            {line.error && <Icon name="x" size={16} className="mt-px text-error" />}
            {!answered && state.reopen && <Icon name="info" size={16} className="mt-px text-foreground-muted" />}
            <span className="min-w-0 flex-1">{line.text}</span>
            {!answered && engineDown(state) && state.engine.retry && <RetryButton />}
            {/* A file closed as changed on disk ("When DuckDB runs out"
                10): chosen again in the dialog, since a held file whose
                bytes changed can't be read again in Chromium or WebKit;
                one from a URL is fetched again. */}
            {!answered && state.reopen && (
              <button type="button" data-action={state.reopen === 'pick' ? 'pick' : 'open-now'} data-reopen className="h-[26px] shrink-0 cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] text-foreground hover:bg-surface-raised">
                {state.reopen === 'pick' ? 'Choose it again…' : 'Open it as it is now'}
              </button>
            )}
            {/* A file from a URL opening: "Waiting for <host>…", given up
                at Cancel. */}
            {!answered && state.busy === 'url' && (
              <button type="button" data-action="cancel-open" className="h-[26px] shrink-0 cursor-pointer rounded-md border border-border-strong px-2.5 text-[12.5px] text-foreground hover:bg-surface-raised">
                Cancel
              </button>
            )}
          </div>
        )}
        <div className="w-full max-w-[560px] overflow-hidden rounded-xl border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)]">
          {/* With no file, the bar's place: Cmd/Ctrl+K and focus come here. */}
          <CommandBox place="first" state={state} />
          {/* The ask has its own foot (URL 1, 14); a refusal at a phone
              leaves the one way on (URL 15). */}
          <div hidden={state.ask !== null || state.footer !== null} className={`${state.refused ? 'max-sm:hidden' : ''} first-foot flex items-center justify-between gap-3 border-t border-border px-3.5 py-2 text-[11.5px] text-foreground-subtle`}>
            {block ? (
              <span className="flex items-center gap-3 max-sm:hidden">
                <span className="flex items-center gap-[5px]">
                  <kbd className="kbd">↵</kbd>
                  {chooseWord(block)}
                </span>
                <span className="flex items-center gap-[5px]">
                  <kbd className="kbd">esc</kbd>
                  {block.dismiss.toLowerCase()}
                </span>
              </span>
            ) : (
              <span className="flex items-center gap-3 max-sm:hidden">
                <span className="flex items-center gap-[5px]">
                  <kbd className="kbd">↑↓</kbd>move
                </span>
                <span className="flex items-center gap-[5px]">
                  <kbd className="kbd">↵</kbd>open
                </span>
              </span>
            )}
            <span className="flex items-center gap-[5px]">
              <Icon name="lock" size={12} />
              {/* Once the page needs no network for a file from the
                  device (Trust 10, Option D1): the app's words, in the
                  page's state; prerendered absent. A link's block says
                  its own. */}
              {block ? (
                <span data-first-foot="link">{block.foot}</span>
              ) : state.trust.foot ? (
                <span data-first-foot="offline">{state.trust.foot}</span>
              ) : (
                <>
                  <span className="strict-only">Your file stays in this tab</span>
                  <span className="remote-only">A file from this device stays in this tab</span>
                </>
              )}
            </span>
          </div>
        </div>
        {/* Where the page names its instructions (Instructions 2): a plain
            link, prerendered, so it works before anything loads, in a tab
            of its own so the page stays; the page itself never requests the
            file. */}
        <a href="/llms.txt" target="_blank" rel="noreferrer" data-instructions="" className="text-[12.5px] text-foreground-subtle underline underline-offset-[3px] hover:text-foreground-muted">
          For an assistant or an agent: how to drive Tycho
        </a>
      </div>
      {/* Under the group: a link that can't be read (Link 2), then the
          kept files (Start 5), which scroll where they're longer than
          the room. */}
      <div className="flex min-h-0 w-full flex-col items-center gap-3 pt-[18px] max-sm:pt-4 [&>*]:pointer-events-auto">
        <LinkLine link={state.link} />
        <KeptFiles list={state.kept} className="max-h-full min-h-0 shrink" />
      </div>
      </div>
    </main>
  );
}

function StatusBar({ state }: { state: FrameState }) {
  const hint = state.file ? state.message : state.engine.state === 'loading' ? { text: 'You can drop a file now. It opens when the engine is ready.', error: false } : null;
  return (
    <footer className="flex h-[26px] items-center gap-3.5 border-t border-border bg-surface px-3 text-[11.5px] whitespace-nowrap text-foreground-subtle [grid-area:status] max-sm:hidden">
      <span role="status" className="flex items-center gap-1.5">
        <span className="unloaded-hide flex items-center gap-1.5">
          <Dot state={state.engine.state} />
          <span>{state.engine.text}</span>
          {state.engine.retry && <RetryButton />}
        </span>
        <Unloaded />
      </span>
      {state.file && (
        <span className="tabular-nums">
          {state.file.facts}
          {state.file.load && ` · ${state.file.load}`}
        </span>
      )}
      <WhereFrom state={state} />
      {/* The right end (Selection 1 to 4, Density): the workbench's line
          while it's up, else the selection's readout; the density menu
          stays at the end, so it never moves. */}
      <span className="ml-auto flex min-w-0 items-center gap-3.5 tabular-nums">
        {hint ? (
          <span data-hint className={`min-w-0 truncate ${hint.error ? 'text-error' : ''}`}>
            {hint.text}
          </span>
        ) : (
          state.readout && <Readout readout={state.readout} view={String(state.views.find((view) => view.current)?.id ?? '')} />
        )}
        {(state.file || state.coming !== null) && <DensityMenu />}
      </span>
    </footer>
  );
}

/** Over everything while a file is dragged (CSS shows it, on the root's
 *  `data-dragging`, which `core.ts` sets). */
const Haze = () => (
  <div aria-hidden="true" className="haze fixed inset-0 z-30 flex-col items-center justify-center gap-3 bg-[var(--haze)] text-center backdrop-blur-[4px]">
    <span className="flex size-14 items-center justify-center rounded-[14px] border border-border-strong bg-surface-active text-accent">
      <Icon name="file" size={26} />
    </span>
    <span className="mt-1 text-[22px] leading-7 font-semibold tracking-[-0.015em] text-[var(--haze-foreground)]">Drop to open</span>
    <span className="text-[13.5px] text-[var(--haze-foreground-muted)]">CSV, XLSX, JSONL, or Parquet</span>
  </div>
);

export function Frame() {
  const state = useFrame();
  // `disableStyleElements`: Base UI adds a `<style>` of its own to a
  // select's or a scroll area's popup, which the page's policy refuses
  // (`style-src 'self'`, worker/src/policy.ts); its rule is in frame.css
  // instead (`.base-ui-disable-scrollbar`).
  return (
    <CSPProvider disableStyleElements>
      <TopBar state={state} />
      <Toolbar state={state} />
      <PhoneLine state={state} />
      <FirstScreen state={state} />
      <TotalsRow state={state} />
      <TaskHaze state={state} />
      <ComingRows state={state} />
      <RowsAsk state={state} />
      <Notice state={state} />
      <ColumnsPanel state={state} />
      <LogPanel state={state} />
      <Menus state={state} />
      <GroupEditor state={state} />
      <ReadEditorView state={state} />
      <StatusBar state={state} />
      <TaskNews state={state} />
      {/* Beside the status bar, which a phone hides, and kept while its
          line is up, so its going doesn't speak the readout again. */}
      <SpokenReadout readout={state.readout} />
      <ReadNews state={state} />
      <ExportNews state={state} />
      <TrustNews state={state} />
      <KeptNews state={state} />
      <LastAnswer state={state} />
      {/* A file from a URL, for a screen reader: opening, then open. */}
      <span role="status" data-opening="" className="sr-only">
        {state.opening ?? ''}
      </span>
      <Haze />
    </CSPProvider>
  );
}
