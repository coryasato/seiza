/**
 * The ask in the table's place (the design canvas's URL 16 to 19): a remote
 * file's filtered view whose next page would fetch past 32 MB, its rows far
 * apart in the file, holds that page until a press
 * (`crate/src/table/ask.rs`; `docs/DECISIONS.md`, "Scope", 2026-12-11 and
 * 2026-12-12). It sits where the rows not read would be, under the header
 * or under the rows read, so nothing on screen moves; its words and its
 * place are the app's (the frame's `rowsAsk`). "This screen" and "Scroll
 * freely" each allow an amount and fetch nothing by themselves: the pages
 * are read as the table asks for them. Its words are said once by the live
 * region as it shows, and again as it's asked again past an allowance;
 * focus stays with the table. At a phone its presses stack.
 */

import { useEffect, useState } from 'react';
import { allowRows, canvasKeys } from './core.ts';
import { Icon } from './icons.tsx';
import type { FrameState } from './state.ts';

/** A press allows, and the ask goes with the focus on it: the table
 *  takes the keys back. */
const allow = (view: boolean) => {
  allowRows(view);
  canvasKeys()?.focus({ preventScroll: true });
};

const PRESS =
  'flex h-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md border border-border-strong bg-surface px-2.5 text-[12.5px] text-foreground outline-none hover:bg-surface-active focus-visible:border-accent max-sm:h-10 max-sm:w-full';

export function RowsAsk({ state }: { state: FrameState }) {
  const ask = state.file ? state.rowsAsk : null;
  // Said once as it shows, and once more as it's asked again: its first
  // words tell the two apart.
  const kind = ask ? ask.line.split('.')[0] : null;
  const [said, setSaid] = useState('');
  useEffect(() => setSaid(kind && ask ? ask.line : ''), [kind]);
  return (
    <>
      <span role="status" data-rows-ask-said="" className="sr-only">
        {said}
      </span>
      {ask && (
        <div className="pointer-events-none relative z-[1] [grid-area:main]">
          {/* The rows not read give way to it (URL 16): the table's own
              ground from where they start, its scrollbars left showing, and
              a wheel over it still the table's. */}
          <div aria-hidden="true" style={{ top: ask.top }} className="absolute left-0 right-3 bottom-3 bg-background" />
          <div
            role="group"
            aria-label="Rows not read yet"
            data-rows-ask=""
            style={{ top: ask.at }}
            className="pointer-events-auto absolute left-1/2 -ml-[300px] flex w-[600px] flex-col gap-2.5 rounded-lg border border-border-strong bg-surface-raised px-3.5 py-3 text-[12.5px] text-foreground shadow-[0_16px_40px_var(--shadow)] max-sm:inset-x-3 max-sm:ml-0 max-sm:w-auto"
          >
            <div className="flex items-start gap-2">
              <Icon name="info" className="mt-px shrink-0 text-accent" />
              <span data-rows-ask-text="" className="min-w-0 flex-1 leading-[18px] text-pretty">
                {ask.line}
              </span>
            </div>
            <div className="flex gap-2 pl-6 max-sm:flex-col max-sm:pl-0">
              <button type="button" data-rows-allow="screen" onClick={() => allow(false)} className={PRESS}>
                {ask.screen}
              </button>
              <button type="button" data-rows-allow="view" onClick={() => allow(true)} className={PRESS}>
                {ask.view}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
