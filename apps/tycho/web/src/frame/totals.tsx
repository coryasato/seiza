import { useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';

import { type FrameState, type Footing, type TotalCell, getFooting, getScrollX, subscribeFooting, subscribeScroll, totalsKept } from './state.ts';

/**
 * A grouped or pivoted view's totals row (`docs/DECISIONS.md`, "Scope",
 * 2026-12-07, "The totals row is drawn in the page"): DOM under the canvas,
 * which ends a row higher while a grouped view is shown (`data-totals`),
 * laid out from where the table's columns are (`Footing`: their places and
 * widths, the pin) and moved with its sideways scroll apart from React. The
 * row is there, empty, from the moment the view is shown (under its haze,
 * while its rows are made), so nothing shifts as its totals come. Its cells
 * are written in Rust (`crate/src/totals.rs`, `written`), a float fitted to
 * its cell as the table's are; a cut or rounded value has its exact text as
 * its tooltip.
 */
export function TotalsRow({ state }: { state: FrameState }) {
  const footing = useSyncExternalStore(subscribeFooting, getFooting, () => null);
  if (!totalsKept(state)) return null;
  const totals = state.totals;
  // Empty, it's space alone: no group for a screen reader to find.
  const drawn = !!(footing && totals);
  return (
    <div
      id="totals"
      role={drawn ? 'group' : undefined}
      aria-label={drawn ? 'Totals' : undefined}
      aria-hidden={drawn ? undefined : true}
      className="relative z-[1] self-end overflow-hidden border-t border-border bg-surface text-[14px] leading-none text-foreground tabular-nums [grid-area:main]"
      // The table's text size at its density (`Footing.textSize`).
      style={{ height: 'var(--totals-height, 30px)', fontSize: footing?.textSize }}
    >
      {footing && totals && <Cells footing={footing} totals={totals} />}
    </div>
  );
}

function Cells({ footing, totals }: { footing: Footing; totals: TotalCell[] }) {
  const scrolled = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const move = (x: number) => {
      if (scrolled.current) scrolled.current.style.transform = `translateX(${-x}px)`;
    };
    move(getScrollX());
    return subscribeScroll(move);
  }, []);
  const pinned = footing.columns.slice(0, footing.pinned);
  const rest = footing.columns.slice(footing.pinned);
  // The pin's edge: where the first column that scrolls starts.
  const edge = rest[0]?.x ?? pinned.reduce((end, column) => Math.max(end, column.x + column.width), 0);
  const cells = (columns: Footing['columns'], from: number) =>
    columns.map((column) => {
      const cell = totals[column.index];
      return cell ? <Cell key={column.index} cell={cell} left={column.x - from} width={column.width} pad={footing.pad} /> : null;
    });
  return (
    <>
      {/* The row numbers' gutter, empty, its edge as the gutter's. */}
      <div aria-hidden="true" className="absolute inset-y-0 left-0 border-r border-border-subtle" style={{ width: footing.left }} />
      <div className="absolute inset-y-0 overflow-hidden" style={{ left: footing.left, width: Math.min(edge, footing.cellsWidth) }}>
        {cells(pinned, 0)}
      </div>
      <div className="absolute inset-y-0 overflow-hidden" style={{ left: footing.left + edge, width: Math.max(0, footing.cellsWidth - edge) }}>
        <div ref={scrolled} className="absolute inset-y-0 left-0 will-change-transform">
          {cells(rest, edge)}
        </div>
      </div>
    </>
  );
}

/** A cell, padded each side as the table's cells are at its density
 *  (`Footing.pad`). */
function Cell({ cell, left, width, pad }: { cell: TotalCell; left: number; width: number; pad: number }) {
  const text = useRef<HTMLSpanElement>(null);
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    const element = text.current;
    if (element) setCut(element.scrollWidth > element.clientWidth);
  }, [cell, width]);
  if (!cell.text) return null;
  // A rounded or cut value's exact text, as the table's tooltip says it.
  const title = cell.rounded || cut ? (cell.exact ?? cell.text) : undefined;
  return (
    <span
      data-total={cell.text}
      title={title}
      className={`absolute inset-y-0 flex items-center ${cell.end ? 'justify-end' : ''} ${cell.muted ? 'text-foreground-muted' : ''}`}
      style={{ left, width, paddingInline: pad }}
    >
      {/* A line of its own height: at the row's 1, the overflow cut the
          tails of its letters. */}
      <span ref={text} className="min-w-0 truncate leading-[1.4]">
        {cell.text}
      </span>
    </span>
  );
}
