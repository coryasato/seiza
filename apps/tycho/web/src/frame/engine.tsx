/**
 * The Engine tab (Review 10 and 12): what DuckDB holds, and the way to free
 * it, in the right panel beside Log and Row and in a phone's panels sheet
 * (`docs/DECISIONS.md`, "Scope", 2026-11-29). Drawn from the frame's
 * `holds`, every word and figure the app's (`crate/src/holds.rs`):
 *
 * - **DuckDB's memory:** what's counted against the budget, with a bar,
 *   and what the budget means.
 * - **Views:** every open view, as the views list has them, each with
 *   its tables (a filter's index, a sort's copy, a grouping's groups),
 *   their rows, and their size, or "Nothing built", and Close, with Close
 *   all over the column of them, which asks once: a view closes from here
 *   as from the views list, and Close all closes every view the list has
 *   but All rows (`docs/DECISIONS.md`, "Scope", 2026-11-29). All rows has
 *   no Close: its line says what to clear.
 * - **The rest,** a row each: queries under way, the shown table's loaded
 *   rows, and the file's bytes DuckDB keeps, marked "not counted".
 * - **Freeing memory:** what frees it. Starting DuckDB again comes with
 *   "When DuckDB runs out".
 *
 * Nothing reads DuckDB on a timer: the app reads it when what's built
 * changes, and the tab asks once as it's shown (`readHolds`).
 */

import { useEffect, useState } from 'react';
import { readHolds, viewCalls } from './core.ts';
import { Icon } from './icons.tsx';
import type { FrameState } from './state.ts';

const BUTTON = 'flex h-[26px] shrink-0 cursor-pointer items-center rounded-md border border-border-strong px-2.5 text-xs text-foreground outline-none hover:bg-surface-active focus-visible:border-accent';
const HEAD = 'text-[12.5px] font-medium text-foreground';
const NOTE = 'm-0 text-[11.5px] leading-4 text-foreground-subtle';

/** Close all, over the column of Close buttons: it asks once in its own
 *  place, since a closed view has no undo. */
function CloseAll({ count }: { count: number }) {
  const [asking, setAsking] = useState(false);
  // What it asked about is gone or grown: asked again.
  useEffect(() => setAsking(false), [count]);
  if (!asking)
    return (
      <button type="button" data-close-all className={BUTTON} onClick={() => setAsking(true)}>
        Close all
      </button>
    );
  return (
    <span data-close-all-ask role="group" aria-label={`Close all ${count} views? A closed view has no undo.`} className="flex shrink-0 items-center gap-1.5">
      <button type="button" autoFocus className={`${BUTTON} border-error text-error`} onClick={() => viewCalls.closeAll()}>
        Close {count === 1 ? 'it' : `all ${count}`}
      </button>
      <button type="button" className={BUTTON} onClick={() => setAsking(false)}>
        Keep
      </button>
    </span>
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
  return (
    <div id="engine" data-select-all className="flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain text-[12.5px]">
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
          {closable > 0 && <CloseAll count={closable} />}
        </div>
        {holds.built.length > 0 && (
          <ul className="m-0 flex list-none flex-col p-0">
            {holds.built.map((view) => (
              <li key={view.id} data-engine-view={view.id} className="flex items-center gap-2.5 py-1.5">
                <Icon name={view.kind === 'group' ? 'group' : 'rows'} className="text-foreground-muted" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate font-medium text-foreground">{view.name}</span>
                  <span className="text-[11.5px] leading-4 text-foreground-subtle">{view.what}</span>
                </span>
                {view.size && <span className="shrink-0 text-xs text-foreground-muted tabular-nums">{view.size}</span>}
                {view.fixed ? (
                  // The Close column's place, so the sizes line up.
                  <span aria-hidden="true" className="w-[52px] shrink-0" />
                ) : (
                  <button type="button" aria-label={`Close ${view.name}`} className={`${BUTTON} w-[52px] justify-center px-0`} onClick={() => viewCalls.close(view.id)}>
                    Close
                  </button>
                )}
              </li>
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

      <section aria-label="Freeing memory" className="flex flex-col gap-1.5 px-3 py-3">
        <h3 className={`m-0 ${HEAD}`}>Freeing memory</h3>
        <p className={NOTE}>{holds.freeing}</p>
      </section>
    </div>
  );
}
