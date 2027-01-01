/**
 * The notice (Review 14 and 15): what the app refused, or said of a step,
 * while a file is open, floating over the table's last rows at a desk and
 * at a phone, so nothing moves to make room for it
 * (`docs/DECISIONS.md`, "Scope", 2026-11-29); its words wrap, up to three
 * lines (at a phone eight, its button on a row under them), since its end may be the only word of a change (2026-12-22, "How
 * a JSONL export says which values…"; Export 17). Its words, its tone, and its
 * button's are the app's (the frame's `notice`); a line of progress
 * ("Filtering…") is the frame's `message`, never here.
 *
 * It stays until the app takes it back (the next step of its kind) or its
 * × is pressed. The app numbers each one it says, so the same refusal said
 * again after a dismiss shows again. Its button, where it has one, opens
 * the Engine tab ("What it holds"), reads a stopped CSV whole, or answers
 * "An export is being written. Stop it?" ("Stop it"; its × drops the step
 * it held: an `undo`, a dropped file), runs a remote file's step asked
 * before it fetches ("Read 318 MB"; its × stops it), or asks a remote
 * file's host that stopped answering again at once ("Try now"), or opens
 * the Engine tab on the ask that restarts DuckDB ("Restart DuckDB"), or opens
 * a sheet's editor at its header's row ("Read it differently…"). While an
 * address opened over the file is asked of its host, its × gives it up.
 */

import { useState } from 'react';
import { cancelOpen, dismissLink, exportCalls, fetchAnswer, forgetUnopened, openEngine, openRestart, showHeld, takeLink, tryNow } from './core.ts';
import { usePressable } from './hold.ts';
import { Icon } from './icons.tsx';
import { openReadEditor } from './read.tsx';
import type { FrameState } from './state.ts';

/** The button of the question before a step that would stop an export
 *  (`crate/src/workbench.rs`, `STOP_EXPORT`). */
const STOP_IT = 'Stop it';

const TONE = { error: 'text-error', accent: 'text-accent', plain: 'text-foreground-muted' } as const;

export function Notice({ state }: { state: FrameState }) {
  const { notice } = state;
  // The number of the one dismissed: the next one said has another.
  const [dismissed, setDismissed] = useState(0);
  // A notice drawn in another's place (any other, a refusal's button where
  // a fetch's now is) takes no press for a moment (`hold.ts`); each fetch's
  // press names the ask it answers.
  const shown = state.file && notice && notice.id !== dismissed ? notice : null;
  const pressable = usePressable(shown?.id ?? null);
  if (!state.file || !notice || notice.id === dismissed) return null;
  const asked = notice.asked;
  return (
    // Over the table's foot, clear of its sideways scrollbar's ends; only
    // the notice itself takes a press.
    <div className="pointer-events-none relative z-[2] [grid-area:main]">
      <div
        data-notice={notice.tone}
        // Said by the kept views' live region where it's theirs
        // (`KeptNews`), so it isn't heard twice.
        role={notice.quiet ? undefined : notice.tone === 'plain' ? 'status' : 'alert'}
        className="pointer-events-auto absolute inset-x-5 bottom-[18px] flex items-center gap-2 rounded-lg max-sm:flex-wrap max-sm:items-start border border-border-strong bg-surface-raised py-[5px] pr-[5px] pl-3 text-[12.5px] text-foreground shadow-[0_16px_40px_var(--shadow)] max-sm:inset-x-2 max-sm:bottom-2"
      >
        <Icon name="info" className={`shrink-0 max-sm:mt-[5px] ${TONE[notice.tone]}`} />
        <span data-notice-text title={notice.text} className="my-[3px] line-clamp-3 min-w-0 flex-1 leading-[18px] max-sm:line-clamp-[8] max-sm:basis-[calc(100%-64px)] text-pretty [overflow-wrap:anywhere]">
          {notice.text}
        </span>
        {notice.button && (
          <button
            type="button"
            data-notice-button
            // A stopped read's way on is the page's action (`core.ts`);
            // "Stop it" answers the question held before a step that
            // would stop an export; a fetch's runs its step; "Try now"
            // asks the host again; "Forget it" forgets the kept views
            // this file doesn't fit; any other button opens the Engine tab,
            // "Restart DuckDB" on its ask.
            data-action={notice.button === 'Read the whole file' ? 'read-whole' : undefined}
            data-fetch={notice.fetch ? '' : undefined}
            data-try-now={notice.tryNow ? '' : undefined}
            // A try is out: a press would do nothing until it lands.
            disabled={notice.trying}
            aria-disabled={asked && !pressable ? true : undefined}
            onClick={
              notice.button === 'Read the whole file'
                ? undefined
                : notice.fetch
                  ? () => asked && pressable && fetchAnswer(asked, true)
                  : notice.tryNow
                    ? tryNow
                    : notice.forget
                      ? forgetUnopened
                      : notice.held
                        ? showHeld
                        : notice.link
                          ? takeLink
                          : notice.read
                            ? (event) => openReadEditor({ focus: 'header' }, event.currentTarget)
                          : notice.button === STOP_IT
                    ? () => exportCalls.stopAnswer(true)
                    : notice.restart
                      ? openRestart
                      : openEngine
            }
            className="flex h-[26px] shrink-0 cursor-pointer items-center rounded-md border border-border-strong bg-surface px-2.5 max-sm:order-last max-sm:mb-[3px] max-sm:ml-[22px] text-[12.5px] text-foreground outline-none hover:bg-surface-active focus-visible:border-accent disabled:cursor-default disabled:opacity-50 disabled:hover:bg-surface"
          >
            {notice.button}
          </button>
        )}
        <button
          type="button"
          aria-label={notice.probe ? 'Stop' : 'Dismiss'}
          title={notice.probe ? 'Stop' : 'Dismiss'}
          onClick={() => {
            // A fetch's ask just drawn in another's place: not yet.
            if (asked && !pressable) return;
            setDismissed(notice.id);
            // The export's question dismissed: the step it held is dropped.
            if (notice.fetch && asked) fetchAnswer(asked, false);
            else if (notice.button === STOP_IT) exportCalls.stopAnswer(false);
            // An address asked of its host over the file: given up.
            else if (notice.probe) cancelOpen();
            // A view's link offered over the file: let go.
            else if (notice.link) dismissLink();
          }}
          className="flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-subtle outline-none hover:bg-surface-active hover:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]"
        >
          <Icon name="x" />
        </button>
      </div>
    </div>
  );
}
