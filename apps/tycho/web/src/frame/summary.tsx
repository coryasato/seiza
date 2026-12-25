/**
 * The status bar's right end: the selection's readout and the density
 * menu, as the Selection page draws them (Selection 1 to 4, Density;
 * `docs/DECISIONS.md`, "Scope", 2026-12-08). The readout's words are the
 * crate's (`crate/src/summary/readout.rs`, `ReadoutView`); the page draws
 * them, holds the ring until a read has taken 0.4 s, and speaks them in
 * one polite live region once the selection has settled. The density is
 * `core.ts`'s setting; the menu sets it.
 */

import { Menu } from '@base-ui/react/menu';
import { useEffect, useState, useSyncExternalStore } from 'react';
import { canvasKeys, getDensity, setDensity, subscribeDensity, summaryFetch, type Density } from './core.ts';
import { usePressable } from './hold.ts';
import { Icon } from './icons.tsx';
import type { Readout as ReadoutState } from './state.ts';
import { Ring, useShownAfter } from './tasks.tsx';

/** ms the spoken readout waits for the selection to settle: the crate's
 *  settle (`summary::readout`), so a drag is heard once at its pause. */
const SPOKEN_AFTER = 150;

/** The readout's words, as one line: the head, the counts, and the wait,
 *  then each figure. What the live region says. */
function said(readout: ReadoutState): string {
  // One cell: its value, its column, and its row.
  if (readout.cell) return readout.cell;
  const lead = [readout.head, ...readout.counts, ...(readout.wait ? [readout.wait] : []), ...(readout.ask ? [readout.ask.line] : [])].join(' · ');
  return [lead, ...readout.figures.map((figure) => `${figure.name} ${figure.text}`)].join(', ');
}

/** The selection's readout (Selection 1 to 4): "8 cells", "· 16
 *  numbers", the wait, then Sum, Avg, Min, and Max, or Earliest and
 *  Latest, a label muted and its value bright; the ring and "reading…"
 *  once a read has taken 0.4 s. `view` is the shown view's id, so
 *  another view's read starts its own wait. */
export function Readout({ readout, view }: { readout: ReadoutState; view: string }) {
  const ring = useShownAfter('summary', view, readout.reading);
  // A new selection's ask drawn in another's place takes no press for a
  // moment (`hold.ts`); the press names the ask it answers.
  const pressable = usePressable(readout.ask?.ask ?? null);
  const lead = [readout.head, ...readout.counts, ...(readout.wait ? [readout.wait] : []), ...(ring ? ['reading…'] : [])].join(' · ');
  const figures = (
    <span data-readout aria-hidden="true" className="flex min-w-0 items-center gap-3 text-foreground-muted">
      {ring && <Ring size={12} />}
      <span data-readout-head title={lead} className="min-w-0 truncate">
        {lead}
      </span>
      {readout.figures.map((figure) => (
        <span key={figure.name} data-figure={figure.name} title={figure.exact} className="shrink-0">
          <span className="text-foreground-subtle">{figure.name}</span> <span className="text-foreground">{figure.text}</span>
        </span>
      ))}
    </span>
  );
  // A whole column's read of a remote file past the line waits for its
  // press (the crate's `ReadoutView.ask`), as the notice asks (URL 8): its
  // icon, its sentence, its button, in the status bar's size.
  const ask = readout.ask;
  if (!ask) return figures;
  return (
    <span className="flex min-w-0 items-center gap-2">
      {figures}
      <span data-readout-ask aria-hidden="true" className="flex min-w-0 items-center gap-[5px] text-foreground">
        <Icon name="info" size={12} className="shrink-0 text-accent" />
        <span className="min-w-0 truncate" title={ask.line}>
          {ask.line}
        </span>
      </span>
      <button
        type="button"
        data-readout-fetch
        aria-disabled={pressable ? undefined : true}
        onClick={() => pressable && summaryFetch(ask)}
        className="h-5 shrink-0 cursor-pointer rounded border border-border-strong px-[7px] text-[11.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:shadow-[0_0_0_1px_var(--accent)]"
      >
        {ask.button}
      </button>
    </span>
  );
}

/** What a screen reader hears of the readout: one polite live region,
 *  its text set once the selection has held for `SPOKEN_AFTER` and again
 *  when the figures land; the ring isn't spoken, nor a whole column's
 *  count growing with a CSV's chunks (its `steady` head holds, so the
 *  line is set again only when something else changes). Drawn whether or
 *  not a readout is, so the region exists before its first words. */
export function SpokenReadout({ readout }: { readout: ReadoutState | null }) {
  const text = readout ? said(readout) : '';
  const steady = readout ? said({ ...readout, head: readout.steady }) : '';
  const [spoken, setSpoken] = useState('');
  useEffect(() => {
    const timer = setTimeout(() => setSpoken(text), SPOKEN_AFTER);
    return () => clearTimeout(timer);
    // `text` as it is when `steady` changes, never on its own.
  }, [steady]);
  return (
    <span role="status" data-readout-said className="sr-only">
      {spoken}
    </span>
  );
}

const useDensity = (): Density => useSyncExternalStore(subscribeDensity, getDensity, () => 'comfortable');

const DENSITIES: { name: Density; label: string; sub: string }[] = [
  { name: 'comfortable', label: 'Comfortable', sub: 'the default' },
  { name: 'compact', label: 'Compact', sub: 'more rows in view' },
];

/** The density menu (Density): "Comfortable rows" with a chevron, opening
 *  upward from the status bar's end, its two densities each with a word
 *  on what it's for, the one set checked. Focus goes back to the table. */
export function DensityMenu() {
  const density = useDensity();
  const label = DENSITIES.find((each) => each.name === density)!.label;
  return (
    <Menu.Root>
      <Menu.Trigger
        data-density
        aria-label={`Row density: ${label}`}
        className="flex h-5 shrink-0 cursor-pointer items-center gap-1 rounded px-1.5 text-[11.5px] text-foreground-subtle outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-accent data-[popup-open]:bg-surface-active data-[popup-open]:text-foreground"
      >
        <span>{label} rows</span>
        <Icon name="chevu" size={10} className="text-foreground-muted" />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="top" align="end" sideOffset={4} collisionPadding={8} className="z-30 outline-none">
          <Menu.Popup
            data-density-menu
            finalFocus={() => canvasKeys()}
            className="w-[248px] rounded-[10px] border border-border-strong bg-surface p-1.5 shadow-[0_16px_40px_var(--shadow)] outline-none select-none transition-opacity duration-100 data-[ending-style]:opacity-0 motion-reduce:transition-none"
          >
            <Menu.RadioGroup value={density} onValueChange={(value: Density) => setDensity(value)}>
              {DENSITIES.map((each) => (
                <Menu.RadioItem
                  key={each.name}
                  value={each.name}
                  closeOnClick
                  data-density-item={each.name}
                  className="group flex h-[30px] cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-left outline-none data-[highlighted]:bg-surface-active"
                >
                  <Icon name={each.name === density ? 'check' : 'rows'} className={each.name === density ? 'text-accent' : 'text-foreground-muted'} />
                  <span className="flex-1 text-[13px] whitespace-nowrap text-foreground">{each.label}</span>
                  <span className="text-[11.5px] whitespace-nowrap text-foreground-subtle">{each.sub}</span>
                </Menu.RadioItem>
              ))}
            </Menu.RadioGroup>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
