/**
 * A view's link on the first screen (Link 1, 2, and 6; `docs/DECISIONS.md`,
 * "Scope", 2026-12-19, "A link's view is said on the first screen before
 * the file is chosen…"), every word the app's (`crate/src/written/link.rs`,
 * `LinkView`):
 *
 * - **The block,** in the first screen's box in its rows' place and at
 *   their height, so nothing moves as the app reads the link after the
 *   first paint: the lead, the view's name and the file's (the link
 *   writer's text, drawn as data), the view in words, "Choose the file…"
 *   (or the sample's "Open the sample"; Enter's, the accent button) and
 *   "Dismiss the link" (Escape's). Both presses are `data-action`s
 *   (`core.ts`). At a phone it takes the room it needs, its buttons full
 *   width, the accent one first: the group sits at the top there, so
 *   nothing above it moves.
 * - **A link that can't be read:** one line hanging under the first
 *   screen's group, the first screen as ever.
 *
 * A remote file's view is said in its ask instead (Link 4, `ask.tsx`).
 */

import { Icon } from './icons.tsx';
import type { FrameState, LinkBlock as Block, LinkView } from './state.ts';

/** The block the first screen's box draws in its rows' place, if any: a
 *  view of a file from the device or the sample, with no file open and no
 *  ask or footer's ask in the box. */
export function shownBlock(state: FrameState): Block | null {
  const block = state.link?.block;
  if (!block || block.from === 'url' || !block.choose) return null;
  if (state.file || state.ask || state.footer) return null;
  return block;
}

/** What the block's primary press runs (`core.ts`' `ACTIONS`). */
const actionOf = (block: Block): string => (block.from === 'sample' ? 'sample' : 'pick');

/** The foot's word for Enter: the primary press's, lower case, with no
 *  ellipsis. */
export const chooseWord = (block: Block): string => {
  const words = (block.choose ?? '').replace('…', '');
  return words.charAt(0).toLowerCase() + words.slice(1);
};

/** The press `place` names in the block, for a key the box takes. */
export function pressBlock(place: 'choose' | 'dismiss'): void {
  document.querySelector<HTMLButtonElement>(`[data-link-${place}]`)?.click();
}

const BUTTON = 'h-[34px] shrink-0 cursor-pointer rounded-[7px] px-4 text-[13.5px] outline-none max-sm:h-11 max-sm:w-full';

export function LinkBlock({ block }: { block: Block }) {
  return (
    <div data-link-block={block.from} role="group" aria-labelledby="link-name" className="absolute inset-0 flex flex-col gap-2 overflow-hidden px-4 py-3.5 max-sm:static max-sm:gap-2.5 max-sm:px-3.5">
      <span className="text-xs text-foreground-subtle">{block.lead}</span>
      {/* At a wide page the block keeps to the rows' height: a long name
          is cut to a line, and the words to three, both whole in the
          page's text (a screen reader, find, and `title` read all of it). */}
      <bdi id="link-name" title={block.name} className="truncate text-sm font-medium text-foreground max-sm:whitespace-normal max-sm:[overflow-wrap:anywhere]">
        {block.name}
      </bdi>
      <span className="line-clamp-3 text-[12.5px] leading-[18px] text-pretty text-foreground-muted max-sm:line-clamp-none">
        {block.what}{' '}
        {block.file ? (
          <>
            {block.over} <bdi className="text-foreground [overflow-wrap:anywhere]">{block.file}</bdi>
            {block.hint}
          </>
        ) : (
          block.hint
        )}
      </span>
      <span className="flex-1 max-sm:hidden" />
      <div className="flex items-center gap-2 max-sm:flex-col max-sm:gap-3 max-sm:pt-1">
        <button
          type="button"
          data-action={actionOf(block)}
          data-link-choose=""
          className={`${BUTTON} bg-accent-fill font-semibold text-accent-on focus-visible:shadow-[0_0_0_2px_var(--surface),0_0_0_4px_var(--accent)]`}
        >
          {block.choose}
        </button>
        <button type="button" data-action="link-dismiss" data-link-dismiss="" className={`${BUTTON} border border-border-strong px-3 text-foreground hover:bg-surface-raised focus-visible:border-accent`}>
          {block.dismiss}
        </button>
      </div>
    </div>
  );
}

/** A link that can't be read: its one line, under the first screen's
 *  group. Over an open file the notice says it instead. */
export function LinkLine({ link }: { link: LinkView | null }) {
  if (!link?.refused) return null;
  return (
    <div data-link-refused="" role="alert" className="flex w-full max-w-[560px] shrink-0 items-start gap-2.5 rounded-xl border border-error bg-surface px-3.5 py-[11px] text-[13px] leading-[18px] text-foreground">
      <Icon name="x" size={16} className="mt-px shrink-0 text-error" />
      <span className="min-w-0 flex-1 text-pretty">{link.refused}</span>
    </div>
  );
}
