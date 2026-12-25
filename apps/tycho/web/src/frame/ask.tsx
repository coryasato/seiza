/**
 * The strict page's ask before it reads from another site (URL 1, 4, and
 * 14; `docs/DECISIONS.md`, "Scope", 2026-12-10, "A file from a URL opens
 * on the one page…"): the crate publishes it (`crate/src/frame.rs`,
 * `AskView`) for an address typed or pasted, and this draws it, in the
 * first screen's box with no file open and under the top bar's box over
 * one. "Allow, and open the file" posts the switch's form (`core.ts`'s
 * `allowRemote`), the address after the `#`; "Not now", or Escape, lets
 * it go. A link's view of the file is named under its address (Link 4).
 * A labeled group focus moves into, its first button the press.
 * On the page in its remote state an address typed over a file still
 * shown asks the same way (Context 7): "Open the file", Enter's, or "Keep
 * gcat.parquet", Escape's, its foot drawn in either place. Enter, the
 * primary button, and the foot's first key are one action in every ask
 * (`docs/DECISIONS.md`, "Scope", 2026-12-15); a link's takes Tab first,
 * and its foot says so. The footer's ask (URL 20) takes the same place
 * while an open waits on it.
 */

import { type KeyboardEvent, useEffect, useId, useRef, useState, useSyncExternalStore } from 'react';
import { addressOf } from './address.ts';
import { allowRemote, dismissAsk, exportHoldsThePage, footerAnswer, getAllowGivenUp, getAllowing, openLinked, stopExportsAndAllow, subscribeAddress } from './core.ts';
import { usePressable } from './hold.ts';
import { NOT_ALLOWED_STOPPED, NOT_ALLOWED_WAIT, STOP_IT, useWritingViews } from './stop-ask.ts';
import { Icon } from './icons.tsx';
import type { AskState, FooterAskState, LinkView } from './state.ts';

/** A file's address, its host the part that reads: `https://` and the
 *  path quieter (URL 6 and 10). */
export function Address({ shown, host, size = 12 }: { shown: string; host: string; size?: number }) {
  const at = shown.indexOf(host);
  const [before, after] = at < 0 ? [shown, ''] : [shown.slice(0, at), shown.slice(at + host.length)];
  return (
    <span dir="ltr" className="font-mono text-foreground-subtle [overflow-wrap:anywhere]" style={{ fontSize: size, lineHeight: `${size + 6}px` }}>
      {before}
      {at >= 0 && <span className="text-foreground">{host}</span>}
      {after}
    </span>
  );
}

/** "Keep gcat.parquet" as the foot's key says it. */
const lowerFirst = (words: string): string => words.charAt(0).toLowerCase() + words.slice(1);

/** `foot`: the keys and what nothing is asked of until the press (the
 *  first screen's box, wide; the ask over a file draws it in either
 *  place). `back`: where focus goes on "Not now". */
/** ms a link's ask takes no press as it draws, as a browser's own
 *  permission prompt holds its buttons: a key held or a click from the
 *  page the link was on never answers it. */
const LINK_HELD_FOR = 500;

export function AskPanel({ ask, foot, back, link }: { ask: AskState; foot: boolean; back: () => void; link: LinkView | null }) {
  // A link's view of this file, said under its address (Link 4): only a
  // view that came with this address, never one an earlier link left.
  const view = (ask.kind === 'link' || ask.kind === 'open') && link?.block?.from === 'url' && addressOf(link.fragment) === addressOf(ask.fragment) ? link.block : null;
  const title = useId();
  const group = useRef<HTMLDivElement>(null);
  const allow = useRef<HTMLButtonElement>(null);
  // A link's ask (on either page) came with no press of the visitor's: the
  // keys start on its group, never its yes, and both buttons are held a
  // moment. A typed or pasted address keeps them on Allow: the visitor's
  // Enter asked for it.
  const linked = ask.kind === 'link' || ask.kind === 'open';
  const pressable = usePressable(linked ? ask.fragment : null, true, LINK_HELD_FOR) || !linked;
  useEffect(() => {
    (linked ? group : allow).current?.focus({ preventScroll: true });
  }, [ask.fragment, linked]);
  // An allow waiting on an export's stop (`address.ts`): Allow is off
  // meanwhile, "Not now" takes it back.
  const allowing = useSyncExternalStore(subscribeAddress, getAllowing, () => null) !== null;
  const givenUp = useSyncExternalStore(subscribeAddress, getAllowGivenUp, () => null);
  // Allow reloads the page: an export being written is asked about first,
  // where it was pressed, as a row of the bar asks (`stop-ask.ts`). A
  // link's one press on the remote page, and the ask over a file there,
  // open in place, and the app asks.
  const opens = ask.kind === 'open' || ask.kind === 'replace';
  const writing = useWritingViews().length > 0 && !opens;
  const [stopAsked, setStopAsked] = useState(false);
  const asking = writing && stopAsked;
  // A pending allow given up: the question is asked again on the next press.
  useEffect(() => {
    if (givenUp) setStopAsked(false);
  }, [givenUp]);
  const letGo = () => {
    dismissAsk(linked ? ask.fragment : undefined);
    back();
  };
  // Escape is a no, so it's never held.
  const notNow = () => pressable && letGo();
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    letGo();
  };
  // A link's file is named first (URL 6); on the page in its remote state
  // its one press opens it, with no heading. An export with nothing left
  // to stop that still holds the page (its stop under way, a save past
  // DuckDB) is waited for, asking nothing: so is the press after a wait
  // given up.
  const press = () => {
    if (!pressable || allowing) return;
    if (opens) openLinked();
    else if (writing && !stopAsked) setStopAsked(true);
    else if (writing || exportHoldsThePage()) stopExportsAndAllow(ask.fragment);
    else allowRemote(ask.fragment);
  };
  return (
    <div ref={group} tabIndex={-1} role="group" aria-labelledby={title} data-ask={ask.kind} onKeyDown={onKeyDown} className="outline-none">
      <div className="flex flex-col gap-2 px-4 pt-3.5 pb-4 max-sm:px-3.5">
        {ask.lead && (
          <div className="flex flex-col gap-1 pb-1.5">
            <span id={ask.title ? undefined : title} className="text-xs text-foreground-subtle">
              {ask.lead}
            </span>
            <bdi className="text-sm font-medium text-foreground [overflow-wrap:anywhere]">{ask.name}</bdi>
            <Address shown={ask.shown} host={ask.host} />
            {view && (
              <span data-ask-view="" className="pt-1 text-[12.5px] leading-[18px] text-pretty text-foreground-muted">
                {view.lead} <bdi className="font-medium text-foreground [overflow-wrap:anywhere]">{view.name}</bdi>. {view.what}
              </span>
            )}
          </div>
        )}
        {ask.title && (
          <span id={title} className="text-sm font-medium text-foreground [overflow-wrap:anywhere]">
            {ask.title}
          </span>
        )}
        {ask.kind === 'replace' && <Address shown={ask.shown} host={ask.host} />}
        <span className="text-[13px] leading-[18px] text-pretty text-foreground-muted">{ask.detail}</span>
        {givenUp && !asking && (
          <span data-ask-given-up="" role="alert" className="flex items-start gap-2 pt-1 text-[12.5px] leading-[18px] text-foreground">
            <Icon name="info" size={14} className="mt-0.5 shrink-0 text-error" />
            {givenUp === 'stopped' ? NOT_ALLOWED_STOPPED : NOT_ALLOWED_WAIT}
          </span>
        )}
        {asking && (
          <span data-ask-export="" role="alert" className="flex items-start gap-2 pt-1 text-[12.5px] leading-[18px] text-foreground">
            <Icon name="info" size={14} className="mt-0.5 shrink-0 text-error" />
            <span className="flex flex-col">
              {STOP_IT}
              <span className="text-xs text-error">Press again to stop it and allow</span>
            </span>
          </span>
        )}
        <div className="flex gap-2 pt-1.5 max-sm:flex-col max-sm:gap-3 max-sm:pt-2">
          <button
            ref={allow}
            type="button"
            data-ask-allow=""
            aria-disabled={pressable && !allowing ? undefined : true}
            // Held, a click moves no focus here either, or the next Enter
            // would be its answer.
            onMouseDown={(event) => !pressable && event.preventDefault()}
            onClick={press}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] bg-accent-fill px-4 text-[13.5px] font-semibold text-accent-on outline-none focus-visible:shadow-[0_0_0_2px_var(--surface),0_0_0_4px_var(--accent)] max-sm:h-11 max-sm:w-full"
          >
            {ask.allow}
          </button>
          <button
            type="button"
            data-ask-not-now=""
            aria-disabled={pressable ? undefined : true}
            onClick={notNow}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] border border-border-strong px-3 text-[13.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent max-sm:h-11 max-sm:w-full"
          >
            {ask.notNow}
          </button>
        </div>
      </div>
      {(foot || ask.kind === 'replace') && (
        <div data-ask-foot="" className="flex items-center justify-between gap-3 border-t border-border px-3.5 py-2 text-[11.5px] text-foreground-subtle max-sm:hidden">
          <span className="flex min-w-0 items-center gap-3">
            {/* A link's yes takes Tab first: its keys start on the group. */}
            <span className="flex shrink-0 items-center gap-[5px]">
              {linked && (
                <>
                  <kbd className="kbd">tab</kbd>then
                </>
              )}
              <kbd className="kbd">↵</kbd>
              {opens ? 'open' : 'allow'}
            </span>
            <span className="flex min-w-0 items-center gap-[5px]">
              <kbd className="kbd">esc</kbd>
              <span className="min-w-0 truncate">{lowerFirst(ask.notNow)}</span>
            </span>
          </span>
          {ask.foot && (
            <span className="flex min-w-0 items-center gap-[5px]">
              <Icon name="lock" size={12} className="shrink-0" />
              <span className="min-w-0 truncate">{ask.foot}</span>
            </span>
          )}
        </div>
      )}
    </div>
  );
}

/** A file's footer past the line, asked before the open reads it (URL
 *  20; `crate/src/frame.rs`, `FooterAskView`), in the first screen's box:
 *  "Read about N MB" lets the open go on, "Not now", or Escape, takes it
 *  back. Each press names the ask and the bytes it showed, and one drawn
 *  in another's place takes no press for a moment (`hold.ts`). */
export function FooterAskPanel({ ask, back }: { ask: FooterAskState; back: () => void }) {
  const title = useId();
  const allow = useRef<HTMLButtonElement>(null);
  // Held as it's drawn: it takes the list's place, and focus.
  const pressable = usePressable(ask.ask, true);
  useEffect(() => {
    allow.current?.focus({ preventScroll: true });
  }, [ask.ask]);
  const answer = (read: boolean) => {
    if (!pressable) return;
    footerAnswer(ask, read);
    if (!read) back();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    answer(false);
  };
  return (
    <div role="group" aria-labelledby={title} data-footer-ask="" onKeyDown={onKeyDown}>
      <div className="flex flex-col gap-2 px-4 pt-3.5 pb-4 max-sm:px-3.5">
        <span id={title} className="text-sm font-medium text-foreground">
          {ask.title}
        </span>
        <span className="text-[13px] leading-[18px] text-pretty text-foreground-muted">{ask.detail}</span>
        <div className="flex gap-2 pt-1.5 max-sm:flex-col max-sm:gap-3 max-sm:pt-2">
          <button
            ref={allow}
            type="button"
            data-footer-allow=""
            aria-disabled={pressable ? undefined : true}
            onClick={() => answer(true)}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] bg-accent-fill px-4 text-[13.5px] font-semibold text-accent-on outline-none focus-visible:shadow-[0_0_0_2px_var(--surface),0_0_0_4px_var(--accent)] max-sm:h-11 max-sm:w-full"
          >
            {ask.allow}
          </button>
          <button
            type="button"
            data-footer-not-now=""
            aria-disabled={pressable ? undefined : true}
            onClick={() => answer(false)}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] border border-border-strong px-3 text-[13.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent max-sm:h-11 max-sm:w-full"
          >
            {ask.notNow}
          </button>
        </div>
      </div>
      <div className="flex items-center justify-between gap-3 border-t border-border px-3.5 py-2 text-[11.5px] text-foreground-subtle max-sm:hidden">
        <span className="flex items-center gap-3">
          <span className="flex items-center gap-[5px]">
            <kbd className="kbd">↵</kbd>read
          </span>
          <span className="flex items-center gap-[5px]">
            <kbd className="kbd">esc</kbd>not now
          </span>
        </span>
        <span className="flex min-w-0 items-center gap-[5px]">
          <Icon name="lock" size={12} className="shrink-0" />
          <span className="min-w-0 truncate">{ask.foot}</span>
        </span>
      </div>
    </div>
  );
}
