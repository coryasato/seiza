/**
 * The strict page's ask before it reads from another site (URL 1, 4, and
 * 14; `docs/DECISIONS.md`, "Scope", 2026-12-10, "A file from a URL opens
 * on the one page…"): the crate publishes it (`crate/src/frame.rs`,
 * `AskView`) for an address typed or pasted, and this draws it, in the
 * first screen's box with no file open and under the top bar's box over
 * one. "Allow, and open the file" posts the switch's form (`core.ts`'s
 * `allowRemote`), the address after the `#`; "Not now", or Escape, lets
 * it go. A labeled group focus moves into, its first button the press.
 * The footer's ask (URL 20) takes the same place while an open waits on it.
 */

import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { allowRemote, dismissAsk, footerAnswer, openLinked, stopExportsAndAllow } from './core.ts';
import { usePressable } from './hold.ts';
import { STOP_IT, useWritingViews } from './stop-ask.ts';
import { Icon } from './icons.tsx';
import type { AskState, FooterAskState } from './state.ts';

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

/** `foot`: the keys and what nothing is asked of until the press (the
 *  first screen's box, wide). `back`: where focus goes on "Not now". */
export function AskPanel({ ask, foot, back }: { ask: AskState; foot: boolean; back: () => void }) {
  const title = useId();
  const allow = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    allow.current?.focus({ preventScroll: true });
  }, [ask.fragment]);
  // Allow reloads the page: an export being written is asked about first,
  // where it was pressed, as a row of the bar asks (`stop-ask.ts`). A
  // link's one press on the remote page opens in place, and the app asks.
  const writing = useWritingViews().length > 0 && ask.kind !== 'open';
  const [stopAsked, setStopAsked] = useState(false);
  const asking = writing && stopAsked;
  const notNow = () => {
    dismissAsk(ask.kind === 'link' || ask.kind === 'open' ? ask.fragment : undefined);
    back();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    notNow();
  };
  // A link's file is named first (URL 6); on the page in its remote state
  // its one press opens it, with no heading.
  const press = () => {
    if (ask.kind === 'open') openLinked();
    else if (!writing) allowRemote(ask.fragment);
    else if (!stopAsked) setStopAsked(true);
    else stopExportsAndAllow(ask.fragment);
  };
  return (
    <div role="group" aria-labelledby={title} data-ask={ask.kind} onKeyDown={onKeyDown}>
      <div className="flex flex-col gap-2 px-4 pt-3.5 pb-4 max-sm:px-3.5">
        {ask.lead && (
          <div className="flex flex-col gap-1 pb-1.5">
            <span id={ask.title ? undefined : title} className="text-xs text-foreground-subtle">
              {ask.lead}
            </span>
            <bdi className="text-sm font-medium text-foreground [overflow-wrap:anywhere]">{ask.name}</bdi>
            <Address shown={ask.shown} host={ask.host} />
          </div>
        )}
        {ask.title && (
          <span id={title} className="text-sm font-medium text-foreground">
            {ask.title}
          </span>
        )}
        <span className="text-[13px] leading-[18px] text-pretty text-foreground-muted">{ask.detail}</span>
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
            onClick={press}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] bg-accent-fill px-4 text-[13.5px] font-semibold text-accent-on outline-none focus-visible:shadow-[0_0_0_2px_var(--surface),0_0_0_4px_var(--accent)] max-sm:h-11 max-sm:w-full"
          >
            {ask.allow}
          </button>
          <button
            type="button"
            data-ask-not-now=""
            onClick={notNow}
            className="h-[34px] shrink-0 cursor-pointer rounded-[7px] border border-border-strong px-3 text-[13.5px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent max-sm:h-11 max-sm:w-full"
          >
            {ask.notNow}
          </button>
        </div>
      </div>
      {foot && (
        <div className="flex items-center justify-between gap-3 border-t border-border px-3.5 py-2 text-[11.5px] text-foreground-subtle max-sm:hidden">
          <span className="flex items-center gap-3">
            <span className="flex items-center gap-[5px]">
              <kbd className="kbd">↵</kbd>
              {ask.kind === 'open' ? 'open' : 'allow'}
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
