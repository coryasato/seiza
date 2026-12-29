/**
 * The Engine tab (Review 10 and 12): what DuckDB holds, and the way to free
 * it, in the right panel beside Log and Row and in a phone's panels sheet
 * (`docs/DECISIONS.md`, "Scope", 2026-11-29). Drawn from the frame's
 * `holds`, every word and figure the app's (`crate/src/holds.rs`):
 *
 * - **DuckDB's memory:** what's held against the peak's line, with a bar,
 *   and what the line means.
 * - **Views:** every open view, as the views list has them, each with
 *   its tables (a filter's index, a sort's copy, a grouping's groups),
 *   their rows, and their size, or "Nothing built", and Close, with Close
 *   all over the column of them, which asks once: a view closes from here
 *   as from the views list, and Close all closes every view the list has
 *   but All rows (`docs/DECISIONS.md`, "Scope", 2026-11-29). All rows has
 *   no Close: its line says what to clear.
 * - **The rest,** a row each: queries under way, the shown table's loaded
 *   rows, and the file's bytes DuckDB keeps, marked "not counted".
 * - **Connections** (`connections.tsx`): what the page connects to, what
 *   came in, what was refused, and what is kept on the device.
 * - **Freeing memory:** what frees it, and "Restart DuckDB" (the Frame
 *   page's "When DuckDB runs out" 11 to 13): it asks once in place, saying
 *   what starts over and, for a file slow to open, what reading it again
 *   costs, and the notice's "Restart DuckDB" (nothing built can be kept
 *   until then) opens the tab on that ask; while DuckDB starts again it
 *   says so beside the button, which still restarts (a load can hang too);
 *   and a running task long unanswered is said over it, since a wedge
 *   sends no error.
 *
 * Nothing reads DuckDB on a timer: the app reads it when what's built
 * changes, and the tab asks once as it's shown (`readHolds`).
 */

import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Connections } from './connections.tsx';
import { canvasKeys, getRestartAsks, readHolds, subscribeRestart, takeRestartAsk, viewCalls } from './core.ts';
import { Icon, kindIcon } from './icons.tsx';
import type { FrameState, Restart } from './state.ts';
import { CLOSING_STOPS, STOP_IT, useWritingViews } from './stop-ask.ts';
import { Ring } from './tasks.tsx';

const BUTTON = 'flex h-[26px] shrink-0 cursor-pointer items-center rounded-md border border-border-strong px-2.5 text-xs text-foreground outline-none hover:bg-surface-active focus-visible:border-accent';
const HEAD = 'text-[12.5px] font-medium text-foreground';
const NOTE = 'm-0 text-[11.5px] leading-4 text-foreground-subtle';

/** Close all, over the column of Close buttons: it asks once in its own
 *  place, since a closed view has no undo. */
function CloseAll({ count, stops }: { count: number; stops: boolean }) {
  const [asking, setAsking] = useState(false);
  // Keep puts focus back on the button it answered.
  const [kept, setKept] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  // What it asked about is gone or grown: asked again.
  useEffect(() => setAsking(false), [count]);
  useEffect(() => {
    if (kept && !asking) {
      button.current?.focus({ preventScroll: true });
      setKept(false);
    }
  }, [kept, asking]);
  if (!asking)
    return (
      <button ref={button} type="button" data-close-all className={BUTTON} onClick={() => setAsking(true)}>
        Close all
      </button>
    );
  return (
    <span data-close-all-ask role="group" aria-label={`Close all ${count} views? A closed view has no undo.${stops ? ` ${CLOSING_STOPS}` : ''}`} title={stops ? CLOSING_STOPS : undefined} className="flex shrink-0 items-center gap-1.5">
      <button type="button" autoFocus className={`${BUTTON} border-error text-error`} onClick={() => viewCalls.closeAll()}>
        {stops ? 'Stop the export, close' : 'Close'} {count === 1 ? 'it' : `all ${count}`}
      </button>
      <button
        type="button"
        className={BUTTON}
        onClick={() => {
          setKept(true);
          setAsking(false);
        }}
      >
        Keep
      </button>
    </span>
  );
}

/** A view as the tab lists it, with Close; a view an export is being
 *  written of asks first, in its row. */
function BuiltRow({ view, writing }: { view: FrameState['holds']['built'][number]; writing: boolean }) {
  const [asking, setAsking] = useState(false);
  // Its export ended meanwhile: nothing left to ask.
  useEffect(() => {
    if (!writing) setAsking(false);
  }, [writing]);
  return (
    <li data-engine-view={view.id} className="flex items-center gap-2.5 py-1.5">
      <Icon name={kindIcon(view)} className="text-foreground-muted" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-medium text-foreground">{view.name}</span>
        <span className={`text-[11.5px] leading-4 ${asking ? 'text-foreground-muted' : 'text-foreground-subtle'}`}>{asking ? STOP_IT : view.what}</span>
      </span>
      {view.size && !asking && <span className="shrink-0 text-xs text-foreground-muted tabular-nums">{view.size}</span>}
      {view.fixed ? (
        // The Close column's place, so the sizes line up.
        <span aria-hidden="true" className="w-[52px] shrink-0" />
      ) : asking ? (
        <span data-export-ask role="group" aria-label={STOP_IT} className="flex shrink-0 items-center gap-1.5">
          <button type="button" autoFocus className={`${BUTTON} border-error text-error`} onClick={() => viewCalls.close(view.id)}>
            Stop it
          </button>
          <button type="button" className={BUTTON} onClick={() => setAsking(false)}>
            Keep
          </button>
        </span>
      ) : (
        <button type="button" aria-label={`Close ${view.name}`} className={`${BUTTON} w-[52px] justify-center px-0`} onClick={() => (writing ? setAsking(true) : viewCalls.close(view.id))}>
          Close
        </button>
      )}
    </li>
  );
}

/** "Restart DuckDB", asked once in its own place. */
function RestartDuckDB({ restart, shown }: { restart: Restart; shown: boolean }) {
  const [asking, setAsking] = useState(false);
  // The notice's press opened the tab on it: the ask, its Restart focused,
  // which scrolls it into view.
  const asks = useSyncExternalStore(subscribeRestart, getRestartAsks, () => 0);
  useEffect(() => {
    if (shown && takeRestartAsk()) setAsking(true);
  }, [asks, shown]);
  // Where focus goes as the ask is answered: the button again after
  // Cancel, the table after Restart.
  const [answered, setAnswered] = useState<'cancel' | 'restart' | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (asking || answered === null) return;
    if (answered === 'cancel') button.current?.focus({ preventScroll: true });
    else canvasKeys()?.focus({ preventScroll: true });
    setAnswered(null);
  }, [asking, answered]);
  return (
    <div data-restart className="flex flex-col gap-2.5 pt-1.5">
      {restart.unanswered && (
        <p data-unanswered role="status" className="m-0 flex items-start gap-2 rounded-md bg-surface-raised px-2.5 py-2 text-xs leading-[17px] text-foreground-muted">
          <Icon name="clock" className="mt-px shrink-0 text-accent" />
          <span>{restart.unanswered}</span>
        </p>
      )}
      {asking ? (
        <div data-restart-ask role="group" aria-label={restart.asks} className="flex flex-col gap-2.5 rounded-md border border-border-strong px-2.5 py-2.5">
          <p className="m-0 text-xs leading-[17px] text-foreground">{restart.asks}</p>
          <span className="flex items-center gap-1.5">
            <button
              type="button"
              autoFocus
              data-action="restart-engine"
              className={BUTTON.replace('border-border-strong', 'border-accent')}
              onClick={() => {
                setAnswered('restart');
                setAsking(false);
              }}
            >
              Restart
            </button>
            <button
              type="button"
              className={BUTTON}
              onClick={() => {
                setAnswered('cancel');
                setAsking(false);
              }}
            >
              Cancel
            </button>
          </span>
        </div>
      ) : (
        <span className="flex items-center gap-2.5">
          <button ref={button} type="button" data-restart-button className={BUTTON} onClick={() => setAsking(true)}>
            Restart DuckDB
          </button>
          {restart.starting && (
            <span role="status" className="flex min-w-0 items-center gap-1.5 text-xs text-foreground-muted">
              <Ring size={13} />
              <span className="truncate">{restart.starting}</span>
            </span>
          )}
        </span>
      )}
    </div>
  );
}

export function EngineTab({ state, shown }: { state: FrameState; shown: boolean }) {
  const { holds } = state;
  // Read as the tab is shown, and again for another file.
  const file = state.file?.name;
  useEffect(() => {
    if (shown) readHolds();
  }, [shown, file]);
  const { memory } = holds;
  const closable = holds.built.filter((view) => !view.fixed).length;
  const writing = useWritingViews();
  const stops = holds.built.some((view) => !view.fixed && writing.includes(view.id));
  return (
    // Positioned, so the Connections section's offset is the scroll's.
    <div id="engine" data-select-all data-engine-scroll className="relative flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain text-[12.5px]">
      <section aria-label="DuckDB's memory" className="flex flex-col gap-2 border-b border-border px-3 py-3">
        <div className="flex items-baseline justify-between gap-3">
          <h3 className={`m-0 ${HEAD}`}>DuckDB's memory</h3>
          <span data-engine-memory className="text-foreground-muted tabular-nums">
            {memory ? (
              <>
                <span className={`font-medium ${memory.full ? 'text-error' : 'text-foreground'}`}>{memory.used}</span> {memory.of}
              </>
            ) : (
              'reading…'
            )}
          </span>
        </div>
        <div role="progressbar" aria-label="DuckDB's memory" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((memory?.share ?? 0) * 100)} className="h-1 overflow-hidden rounded-full bg-border-strong">
          <div className={`h-full rounded-full ${memory?.full ? 'bg-error' : 'bg-accent'}`} style={{ width: `${(memory?.share ?? 0) * 100}%` }} />
        </div>
        {memory && <p className={NOTE}>{memory.note}</p>}
      </section>

      <section aria-label="Views" className="flex flex-col border-b border-border px-3 py-2.5">
        <div className="flex h-[26px] items-center gap-3">
          <h3 className="m-0 flex-1 text-xs font-normal text-foreground-muted">Views</h3>
          {holds.builtTotal && (
            <span data-engine-built className="text-xs text-foreground-muted tabular-nums">
              {holds.builtTotal}
            </span>
          )}
          {closable > 0 && <CloseAll count={closable} stops={stops} />}
        </div>
        {holds.built.length > 0 && (
          <ul className="m-0 flex list-none flex-col p-0">
            {holds.built.map((view) => (
              <BuiltRow key={view.id} view={view} writing={writing.includes(view.id)} />
            ))}
          </ul>
        )}
      </section>

      {holds.rows.length > 0 && (
        <dl className="m-0 flex flex-col gap-2.5 border-b border-border px-3 py-3">
          {holds.rows.map((row) => (
            <div key={row.label} data-engine-row className="flex flex-col gap-0.5">
              <div className="flex items-baseline justify-between gap-3">
                <dt className="text-foreground">{row.label}</dt>
                <dd className="m-0 shrink-0 text-foreground-muted tabular-nums">{row.value}</dd>
              </div>
              {row.note && <p className={NOTE}>{row.note}</p>}
            </div>
          ))}
        </dl>
      )}

      <Connections trust={state.trust} shown={shown} />

      <section aria-label="Freeing memory" className="flex flex-col gap-1.5 px-3 py-3">
        <h3 className={`m-0 ${HEAD}`}>Freeing memory</h3>
        <p className={NOTE}>
          {holds.freeing}
          {holds.freeingRestart && ` ${holds.freeingRestart}`}
        </p>
        {state.restart && <RestartDuckDB restart={state.restart} shown={shown} />}
      </section>
    </div>
  );
}
