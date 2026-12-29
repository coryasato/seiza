/**
 * The task component, as the design canvas's Task 1, 3, and 4 draw it
 * (the research's "A task under way"; `docs/DECISIONS.md`, "Scope",
 * 2026-11-27), drawn from the frame's `tasks` (`crate/src/task.rs`, every
 * word the app's):
 *
 * - **Its forms** (`TaskLine`, Task 4): the task's name; a bar and what's
 *   read of the whole where how far it has read is known, a ring and what
 *   it reads where it isn't (every task so far: DuckDB tells nothing of a
 *   query's progress, `docs/DECISIONS.md`, "Scope", 2026-11-29); a clock
 *   and what it waits for while it waits its turn; and Stop where stopping
 *   does something. Nothing is drawn for a task asked under `SHOWN_AFTER`
 *   ago, so a quick answer never flashes one.
 * - **A new view reads under a haze** (`TaskHaze`, Task 1): its columns and
 *   placeholder rows show through, the task on the haze; Stop closes the
 *   view. Its row in the views list shows a ring (`views.tsx`).
 * - **A view opened with filters** ("Show rows", a duplicate, a kept or a
 *   linked view) is new too, though its rows are a filter's index
 *   (`tools.toCome`): its placeholder rows are drawn at once, and the haze
 *   with its task once that's drawn.
 * - **A file opening in another's place** (`ComingRows`): the same, in the
 *   table's place, what it waits for the app's line.
 * - **A sort's copy and a filter's index** are tasks too (`making` false):
 *   their view isn't new, so no haze; its row's ring, the chip that asked
 *   its own (the toolbar's, `useShownAfter`), and the top bar's list,
 *   where Stop gives back what the rows show, as the chip's × does.
 *   One stopped while DuckDB builds it stays in the list, stopping, until
 *   DuckDB answers the cancel: the next waits for it, and says so.
 * - **The top bar's button** (`TasksButton`, Task 3), there only while a
 *   task is drawn, opens the list of them, the same at the desk and at a
 *   phone: one running, the next waiting its turn.
 * - **A screen reader hears each task start and end once** (`TaskNews`):
 *   one live region for the page, never the component's own text.
 */

import { Popover } from '@base-ui/react/popover';
import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { canvasKeys, stopTask, taskAllow, viewCalls } from './core.ts';
import { Icon } from './icons.tsx';
import type { FrameState, TaskFacts, ViewFacts } from './state.ts';

/** ms a task waits, from when the page first saw it, before it's drawn. */
const SHOWN_AFTER = 400;

/** When the page first saw each task, by id (`performance.now()`). */
const seen = new Map<number, number>();

/** The tasks asked at least `SHOWN_AFTER` ago, the rest drawn once they
 *  are: a render is scheduled for the next. */
export function useShownTasks(tasks: TaskFacts[]): TaskFacts[] {
  const [, redraw] = useState(0);
  const now = typeof performance === 'undefined' ? 0 : performance.now();
  for (const task of tasks) if (!seen.has(task.id)) seen.set(task.id, now);
  for (const id of [...seen.keys()]) if (!tasks.some((task) => task.id === id)) seen.delete(id);
  const due = tasks.map((task) => seen.get(task.id)! + SHOWN_AFTER - now).filter((wait) => wait > 0);
  const next = due.length ? Math.min(...due) : null;
  useEffect(() => {
    if (next === null) return;
    const timer = setTimeout(() => redraw((n) => n + 1), next + 1);
    return () => clearTimeout(timer);
  });
  return tasks.filter((task) => now - seen.get(task.id)! >= SHOWN_AFTER);
}

/** When the page first saw each chip's wait on, by its name, and whose
 *  it was (the view's id). */
const waits = new Map<string, { whose: string; since: number }>();

/** Whether the wait `name` (`filter`, `sort`) of `whose` (the shown
 *  view) has been on for `SHOWN_AFTER`: a chip's wait drawn as a task is
 *  (Task 2), so a quick sort or filter never flashes its ring. Kept by
 *  name, so every place that draws it (the control, the filters' list
 *  opened meanwhile) draws it from the same moment; another view's wait
 *  starts its own. */
export function useShownAfter(name: string, whose: string, on: boolean): boolean {
  const [, redraw] = useState(0);
  const now = typeof performance === 'undefined' ? 0 : performance.now();
  const wait = waits.get(name);
  if (!on) waits.delete(name);
  else if (wait?.whose !== whose) waits.set(name, { whose, since: now });
  const left = on ? waits.get(name)!.since + SHOWN_AFTER - now : null;
  useEffect(() => {
    if (left === null || left <= 0) return;
    const timer = setTimeout(() => redraw((n) => n + 1), left + 1);
    return () => clearTimeout(timer);
  });
  return left !== null && left <= 0;
}

/** The views whose rows a task is making (the app's `reading`), once
 *  that task is drawn: their rows show a ring. */
export function useReadingViews(state: FrameState): Set<number> {
  const shown = useShownTasks(state.tasks);
  return new Set(state.views.filter((view) => view.reading && shown.some((task) => task.view === view.id)).map((view) => view.id));
}

/** The views a task builds for without making their rows (a sort's copy,
 *  a filter's index), once that task is drawn: their rows show a ring. */
export function useBuildingViews(state: FrameState): Set<number> {
  const shown = useShownTasks(state.tasks);
  return new Set(shown.filter((task) => !task.making && !task.stopping).map((task) => task.view));
}

/** A task under way whose end isn't known: an arc going round a track. */
export function Ring({ size = 14, className }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="none" strokeWidth="2" aria-hidden="true" className={`shrink-0 animate-spin motion-reduce:animate-none ${className ?? ''}`}>
      <circle cx="8" cy="8" r="5.5" stroke="var(--border-strong)" />
      <path d="M8 2.5a5.5 5.5 0 0 1 5.2 7.3" stroke="var(--accent)" strokeLinecap="round" />
    </svg>
  );
}

/** How far a task has read, where that's known: its share of the whole and
 *  the words for it ("457,000 of 1,204,566 rows"). */
export interface Progress {
  share: number;
  read: string;
}

/** An export's bar (Export 4 and 6): its bytes written of its estimate,
 *  in the app's words ("3.4 of about 8 MB", its `reads`); none for every
 *  other task, and for a file built in memory, which draws the ring. */
export function progressOf(task: TaskFacts): Progress | undefined {
  if (!task.progress) return undefined;
  const { done, whole } = task.progress;
  return { share: whole > 0 ? Math.min(done / whole, 1) : 0, read: task.reads };
}

/** One task (Task 4's forms). `big` on a view's haze; else the list's. `progress` gives the bar; `stoppable` false
 *  draws no Stop where pressing it would do nothing. */
export function TaskLine({ task, big = false, progress, stoppable = task.stoppable, stopped }: { task: TaskFacts; big?: boolean; progress?: Progress; stoppable?: boolean; stopped?: () => void }) {
  // On the veil, the page's own ground in either theme, the page's text
  // colors hold (Review 13).
  const name = 'text-foreground';
  const note = 'text-foreground-muted';
  const stop = stoppable && (
    <button
      type="button"
      data-task-stop={task.id}
      aria-label={`Stop ${task.label}`}
      onClick={() => {
        stopped?.();
        stopTask(task.id);
      }}
      className={`shrink-0 cursor-pointer border outline-none focus-visible:shadow-[0_0_0_1px_var(--accent)] ${
        big
          ? 'h-[30px] rounded-md border-border-strong bg-surface px-3 text-[13px] text-foreground hover:bg-surface-active'
          : 'h-5 rounded border-border-strong px-[7px] text-[11.5px] text-foreground hover:bg-surface-raised'
      }`}
    >
      Stop
    </button>
  );
  // A task asking before it fetches of a remote file: its press here too,
  // beside the notice's, so it's never left with none.
  const asked = task.asked;
  const allow = task.asks && asked && (
    <button
      type="button"
      data-task-allow={task.id}
      onClick={() => taskAllow(task.id, asked)}
      className={`shrink-0 cursor-pointer border outline-none focus-visible:shadow-[0_0_0_1px_var(--accent)] ${
        big
          ? 'h-[30px] rounded-md border-accent bg-surface px-3 text-[13px] text-foreground hover:bg-surface-active'
          : 'h-5 rounded border-accent px-[7px] text-[11.5px] text-foreground hover:bg-surface-raised'
      }`}
    >
      {task.asks}
    </button>
  );
  const waiting = !task.running;
  const known = progress && !waiting;
  return (
    <div data-task={task.id} className={`flex min-w-0 flex-col ${big ? 'gap-3' : 'gap-2'}`}>
      <div className={`flex min-w-0 items-center gap-2 font-medium ${big ? 'text-[13.5px]' : 'text-[12.5px]'} ${name}`}>
        {!known && (waiting ? <Icon name="clock" className={note} /> : <Ring size={15} />)}
        <span className="min-w-0 flex-1 truncate">{task.label}</span>
        {!known && allow}
        {!known && stop}
      </div>
      {known && (
        <span className="flex h-1 w-full rounded-sm bg-border-strong">
          <span className="h-1 rounded-sm bg-accent" style={{ width: `${Math.round(progress.share * 100)}%` }} />
        </span>
      )}
      {/* With the bar, Stop sits beside what's read; else on the name's row. */}
      <div className={`flex items-center justify-between gap-3 ${known ? (big ? 'min-h-[30px]' : 'min-h-5') : ''}`}>
        <span className={`text-xs leading-[17px] text-pretty tabular-nums ${note}`}>{known ? progress.read : waiting ? task.waiting : task.reads}</span>
        {known && stop}
      </div>
    </div>
  );
}

const HAZE_BUTTON = 'h-[30px] shrink-0 cursor-pointer rounded-md border bg-surface px-3 text-[13px] text-foreground outline-none hover:bg-surface-active focus-visible:shadow-[0_0_0_1px_var(--accent)]';
const HAZE_NOTE = 'text-xs leading-[17px] text-pretty text-foreground-muted tabular-nums';

/** A line on the haze: an icon (a ring for work under way, an info sign
 *  for what stopped), its label, a button on its row, a bar where how far
 *  it is is known, its note, and buttons under it. An alert's label wraps:
 *  it says what went wrong, and of which build, so it's never cut. */
function HazeLine({ icon, label, button, progress, note, below, live = 'status' }: { icon: 'ring' | 'stopped'; label: string; button?: ReactNode; progress?: { share: number; read: string } | null; note?: string; below?: ReactNode; live?: 'status' | 'alert' }) {
  return (
    <div role={live} data-haze-line className="flex min-w-0 flex-col gap-3">
      <div className="flex min-w-0 items-center gap-2 text-[13.5px] font-medium text-foreground">
        {icon === 'ring' ? <Ring size={15} /> : <Icon name="info" className="shrink-0 text-error" />}
        <span className={`min-w-0 flex-1 ${live === 'alert' ? 'text-pretty break-words' : 'truncate'}`}>{label}</span>
        {button}
      </div>
      {progress && (
        <>
          <span className="flex h-1 w-full rounded-sm bg-border-strong">
            <span className="h-1 rounded-sm bg-accent" style={{ width: `${Math.round(progress.share * 100)}%` }} />
          </span>
          <span className={HAZE_NOTE}>{progress.read}</span>
        </>
      )}
      {note && <span className={HAZE_NOTE}>{note}</span>}
      {below && <div className="flex items-center gap-2">{below}</div>}
    </div>
  );
}

/** What the shown view's haze holds, if anything, first that applies:
 *  DuckDB stopped under the file and isn't back (the Frame page's "When
 *  DuckDB runs out" 1, 3, and 4); its rows couldn't be built again (7);
 *  they're being built again (6); a task making its rows (Task 1); or a
 *  view's answer (Review 9). Each with the key its focus follows. */
function useHazeContent(state: FrameState, current: ViewFacts | undefined, reading: Set<number>, shown: TaskFacts[], refs: { lead: RefObject<HTMLButtonElement | null> }): { key: string; body: ReactNode } | null {
  const { recovery, tools } = state;
  const focusTable = () => canvasKeys()?.focus({ preventScroll: true });
  if (!current) return null;
  if (recovery) {
    const close = (
      <button type="button" data-action="close-file" className={`${HAZE_BUTTON} border-border-strong`}>
        Close the file
      </button>
    );
    if (recovery.state === 'asked')
      return {
        key: 'asked',
        body: (
          <HazeLine
            icon="stopped"
            live="alert"
            label={recovery.label}
            note={recovery.note}
            below={
              <>
                <button ref={refs.lead} type="button" data-action="read-again" className={`${HAZE_BUTTON} border-accent`}>
                  Read it again
                </button>
                {close}
              </>
            }
          />
        ),
      };
    // A correction's read, DuckDB up: Stop keeps the rows read so far.
    const stop = (
      <button type="button" data-action="stop-read" className={`${HAZE_BUTTON} border-border-strong`}>
        Stop
      </button>
    );
    const button = recovery.state === 'reading' ? close : recovery.state === 'correcting' ? stop : undefined;
    return {
      key: recovery.state,
      body: <HazeLine icon="ring" label={recovery.label} note={recovery.note} progress={recovery.progress} button={button} />,
    };
  }
  if (tools.rest)
    return {
      key: 'rest',
      body: (
        <HazeLine
          icon="stopped"
          live="alert"
          label={tools.rest.label}
          note={tools.rest.note}
          button={
            <button ref={refs.lead} type="button" data-action="try-again" className={`${HAZE_BUTTON} border-accent`}>
              Try again
            </button>
          }
        />
      ),
    };
  if (tools.rebuild) {
    // Its task, running or waiting its turn: Stop gives up the rebuild.
    const task = state.tasks.find((task) => task.view === current.id && !task.stopping);
    return {
      key: 'rebuild',
      body: (
        <HazeLine
          icon="ring"
          label={tools.rebuild.label}
          note={tools.rebuild.note}
          button={
            task?.stoppable && (
              <button
                type="button"
                data-task-stop={task.id}
                aria-label={`Stop ${task.label}`}
                onClick={() => {
                  focusTable();
                  stopTask(task.id);
                }}
                className={`${HAZE_BUTTON} border-border-strong`}
              >
                Stop
              </button>
            )
          }
        />
      ),
    };
  }
  // The view's own task: the one making its rows.
  const own = reading.has(current.id) ? state.tasks.find((task) => task.view === current.id && task.making) : undefined;
  const task = own ?? (tools.toCome ? shown.find((task) => task.view === current.id && !task.stopping) : undefined);
  if (task) return { key: `task-${task.id}`, body: <TaskLine task={task} big stopped={focusTable} /> };
  // Nothing to show for it (`duplicates` with nothing repeating, Review
  // 9): the haze and the placeholder rows stay, and the answer takes the
  // task's place, "Close this view" exactly where Stop was, with the
  // focus, so Enter closes it.
  const answer = current.answer;
  if (!answer) return null;
  return {
    key: `answer-${current.id}`,
    body: (
      <div data-view-answer role="status" className="flex min-w-0 flex-col gap-3">
        <div className="flex min-w-0 items-center gap-2 text-[13.5px] font-medium text-foreground">
          <span className="min-w-0 flex-1 truncate">{answer.head}</span>
          <button ref={refs.lead} type="button" onClick={() => viewCalls.close(current.id)} className={`${HAZE_BUTTON} border-accent`}>
            Close this view
          </button>
        </div>
        <span className={HAZE_NOTE}>
          {answer.code && <code className="font-mono text-[11.5px]">{answer.code}</code>}
          {answer.text}
        </span>
      </div>
    ),
  };
}

/** Whether the haze may take the focus from `at`: the table, the body, the
 *  haze itself, or a button or link outside a popup. Never a field typed
 *  in (the command bar, find's bar, a filter's, a name's) nor anything in
 *  a menu, a list of options, a popover, or a sheet, whose keys would land
 *  on the press and whose popup would close. */
function yields(at: Element | null, haze: HTMLElement | null): boolean {
  if (!at || at === document.body || at === canvasKeys() || haze?.contains(at)) return true;
  return (at instanceof HTMLButtonElement || at instanceof HTMLAnchorElement) && !at.closest('[role=menu], [role=listbox], [role=dialog]');
}

/** The shown view's haze over its placeholder rows, under its headers
 *  (Task 1, and "When DuckDB runs out"): over the table's slot, the canvas
 *  showing through. A press it asks for (Read it again, Try again, Close
 *  this view) takes the focus as it comes, but only from where its keys
 *  would land on nothing of the visitor's (`yields`; `docs/DECISIONS.md`,
 *  "Jump to row and focus", 2026-12-07); focus inside it when its
 *  content changes or it goes is given to the table. */
export function TaskHaze({ state }: { state: FrameState }) {
  const reading = useReadingViews(state);
  const current = state.views.find((view) => view.current);
  const lead = useRef<HTMLButtonElement>(null);
  const shown = useShownTasks(state.tasks);
  const content = useHazeContent(state, current, reading, shown, { lead });
  const key = content ? `${current?.id}:${content.key}` : null;
  const focused = useRef(false);
  const haze = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // What it held went, with the focus: the table takes it.
    if (focused.current && (document.activeElement === document.body || document.activeElement === null)) {
      focused.current = false;
      canvasKeys()?.focus({ preventScroll: true });
    }
    if (key !== null && yields(document.activeElement, haze.current)) lead.current?.focus({ preventScroll: true });
  }, [key]);
  if (!content) {
    // A view opened with filters, its rows on their way: placeholders from
    // the switch on, never the file's rows, and no words under 0.4 s.
    return state.tools.toCome ? (
      <div data-rows-to-come aria-hidden="true" className="pointer-events-none relative z-[1] [grid-area:main]">
        <div className="placeholder-rows absolute inset-x-0 top-[31px] bottom-0" />
      </div>
    ) : null;
  }
  return (
    // Under the header row (the table's header is a row high: the ghost's
    // 30 px and its rule), which stays drawn and in use.
    <div
      ref={haze}
      data-task-haze={content.key}
      onFocus={() => (focused.current = true)}
      // Focus that leaves it for nothing is still its own: Safari blurs a
      // button as it presses it, and the table would never take the keys.
      onBlur={(event) => {
        const to = event.relatedTarget as Node | null;
        if (to && !event.currentTarget.contains(to)) focused.current = false;
      }}
      className="pointer-events-none relative z-[1] [grid-area:main]"
    >
      {/* The rows to come, as placeholders: the table has none to draw
          until they're in. */}
      <div aria-hidden="true" className="placeholder-rows absolute inset-x-0 top-[31px] bottom-0" />
      <div className="pointer-events-auto absolute inset-x-0 top-[31px] bottom-0 flex justify-center bg-[var(--veil)] px-4 pt-[84px] backdrop-blur-[2px] max-sm:pt-16">
        <div className="w-[380px] max-w-full">{content.body}</div>
      </div>
    </div>
  );
}

/** Where the rows of a file opening in another's place will be:
 *  placeholder rows at once, and the haze with what it waits for once
 *  that has taken as long as a drawn task's; a file from a URL is given
 *  up there, as on the first screen. */
export function ComingRows({ state }: { state: FrameState }) {
  const { coming, message } = state;
  const drawn = useShownAfter('coming', coming ?? '', coming !== null);
  if (coming === null) return null;
  return (
    <div data-coming-rows className="pointer-events-none relative z-[1] [grid-area:main]">
      <div aria-hidden="true" className="ghost absolute inset-0" />
      <div aria-hidden="true" className="placeholder-rows absolute inset-x-0 top-[31px] bottom-0" />
      {drawn && message && (
        <div className="pointer-events-auto absolute inset-x-0 top-[31px] bottom-0 flex justify-center bg-[var(--veil)] px-4 pt-[84px] backdrop-blur-[2px] max-sm:pt-16">
          <div className="w-[380px] max-w-full">
            <HazeLine
              icon={message.error ? 'stopped' : 'ring'}
              live={message.error ? 'alert' : 'status'}
              label={message.text}
              button={
                state.busy === 'url' && (
                  <button type="button" data-action="cancel-open" className={`${HAZE_BUTTON} border-border-strong`}>
                    Cancel
                  </button>
                )
              }
            />
          </div>
        </div>
      )}
    </div>
  );
}

/** The top bar's button, there while a task is drawn (or its list is
 *  open), and the list of every task under it (Task 3). */
export function TasksButton({ state }: { state: FrameState }) {
  const shown = useShownTasks(state.tasks);
  const [open, setOpen] = useState(false);
  // Drawn until the list's closing has played, its button with it.
  const [drawn, setDrawn] = useState(false);
  // The list and its count hold the drawn tasks alone, so a quick one
  // never flashes in them either.
  const none = shown.length === 0;
  useEffect(() => {
    if (none && open) setOpen(false);
  }, [none, open]);
  if (shown.length === 0 && !open && !drawn) return null;
  return (
    <Popover.Root
      open={open}
      onOpenChange={(now) => {
        if (now) setDrawn(true);
        setOpen(now);
      }}
      onOpenChangeComplete={(now) => !now && setDrawn(false)}
    >
      <Popover.Trigger
        data-tasks
        aria-label={`Tasks: ${state.tasksHead || 'none'}`}
        title="Tasks"
        className="flex h-[26px] shrink-0 cursor-pointer items-center gap-[5px] rounded-md border border-transparent bg-accent-tint pr-2 pl-1.5 text-xs text-accent tabular-nums outline-none focus-visible:border-accent data-[popup-open]:border-accent"
      >
        <Ring />
        <span>{shown.length}</span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-20">
          <Popover.Popup
            id="tasks"
            tabIndex={-1}
            // Focus goes back only from the list (or from nowhere): the list
            // closing once its last task ends never takes it from where the
            // visitor has gone since, the command bar opened meanwhile.
            finalFocus={() => {
              const at = document.activeElement;
              const fromList = !at || at === document.body || !!document.getElementById('tasks')?.contains(at);
              if (!fromList) return false;
              return none ? canvasKeys() : true;
            }}
            className="w-[360px] max-w-[calc(100vw-16px)] overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] outline-none select-none"
          >
            <div className="flex h-[34px] items-center gap-1.5 border-b border-border px-3">
              <Popover.Title className="m-0 text-[12.5px] font-medium text-foreground">Tasks</Popover.Title>
              <span className="min-w-0 truncate text-[11.5px] text-foreground-subtle">{state.tasksHead}</span>
            </div>
            <ul aria-label="Tasks" className="m-0 list-none divide-y divide-border p-0">
              {shown.map((task) => (
                <li key={task.id} className="p-3">
                  {/* Its row goes with it: focus stays in the list. */}
                  <TaskLine task={task} progress={progressOf(task)} stopped={() => document.getElementById('tasks')?.focus({ preventScroll: true })} />
                </li>
              ))}
            </ul>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** What a screen reader hears of the tasks: each drawn one as it starts,
 *  and as it ends, once (the log and the bar hold its answer). */
export function TaskNews({ state }: { state: FrameState }) {
  const shown = useShownTasks(state.tasks);
  // Each task told, by id: its label, and whether it was running then.
  const told = useRef(new Map<number, { label: string; running: boolean }>());
  // Counts the news: each is a new node, so the same words twice (two
  // groupings by orbit ending) are still a change the reader hears.
  const [news, setNews] = useState({ text: '', seq: 0 });
  useEffect(() => {
    const said: string[] = [];
    for (const task of shown) {
      const was = told.current.get(task.id);
      // Told while it waited: its start is news too.
      if (was && (was.running || !task.running)) continue;
      told.current.set(task.id, { label: task.label, running: task.running });
      said.push(`${task.label}. ${task.running ? task.reads : (task.waiting ?? '')}`);
    }
    for (const [id, { label }] of told.current) {
      if (state.tasks.some((task) => task.id === id)) continue;
      told.current.delete(id);
      said.push(`${label}: ended. The log has its answer.`);
    }
    if (said.length) setNews((last) => ({ text: said.join(' '), seq: last.seq + 1 }));
  });
  return (
    <div role="status" data-task-news className="sr-only">
      <span key={news.seq}>{news.text}</span>
    </div>
  );
}
