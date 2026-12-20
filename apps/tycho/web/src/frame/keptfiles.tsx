/**
 * The files with kept views on the first screen (Start 5, Link 5 and 7;
 * `docs/DECISIONS.md`, "Scope", 2026-12-19, "A link's view is said on the
 * first screen before the file is chosen…"): a box of its own hanging
 * under the first screen's group, so the heading and the box never move as
 * it arrives after the first paint. Each row is its file's name and its
 * line ("5 views · opened 2 days ago", every word the app's,
 * `crate/src/written/keep.rs`), a press that asks for the file again (the
 * file dialog, the sample's download, or the box's address for a file
 * from a URL: `data-action`, `core.ts`), and Forget, asked once in its row.
 *
 * One piece the page can move: the owner means to draw the first screen
 * again, with the known files in a section of the right panel (`PLAN.md`'s
 * roadmap), so this holds no layout of the first screen's.
 *
 * `KeptNews` is the kept views' one live region, in the frame, so it
 * speaks with the panels shut.
 */

import { useEffect, useRef, useState } from 'react';
import { keptForget } from './core.ts';
import { Icon } from './icons.tsx';
import { type FrameState, getState, type KeptFile, type KeptList } from './state.ts';

/** What a row's press does, by where its file came from. */
const ACTION: Record<KeptFile['from'], string> = { device: 'pick', sample: 'sample', url: 'url' };

const BUTTON = 'flex h-[26px] shrink-0 cursor-pointer items-center rounded-md px-2.5 text-[12.5px] outline-none focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]';

function Row({ file, list }: { file: KeptFile; list: KeptList }) {
  const [asking, setAsking] = useState(false);
  const yes = useRef<HTMLButtonElement>(null);
  const forget = useRef<HTMLButtonElement>(null);
  // The ask takes focus on its first press; given up, focus goes back to
  // the row's Forget.
  const back = useRef(false);
  useEffect(() => {
    if (asking) yes.current?.focus({ preventScroll: true });
    else if (back.current) forget.current?.focus({ preventScroll: true });
    back.current = false;
  }, [asking]);
  const keep = () => {
    back.current = true;
    setAsking(false);
  };
  const icon = <Icon name="file" size={15} className="mt-0.5 shrink-0 text-foreground-muted" />;
  if (asking)
    return (
      <li
        data-kept-file={file.key}
        data-asking=""
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.preventDefault();
          keep();
        }}
        className="flex items-center gap-3 rounded-lg bg-surface-raised px-3 py-2"
      >
        {icon}
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="text-[13px] leading-[18px] text-foreground [overflow-wrap:anywhere]">
            <bdi>{file.ask}</bdi>
          </span>
          <span className="text-xs leading-4 text-foreground-muted">{list.note}</span>
        </span>
        <button ref={yes} type="button" data-kept-yes onClick={() => keptForget(file.key)} className={`${BUTTON} border border-border-strong text-foreground hover:bg-surface-active`}>
          {list.forget}
        </button>
        <button type="button" data-kept-no onClick={keep} className={`${BUTTON} text-foreground-muted hover:text-foreground`}>
          {list.keep}
        </button>
      </li>
    );
  return (
    <li data-kept-file={file.key} className="group/kept flex items-center gap-3 rounded-lg px-3 py-2 hover:bg-surface-raised">
      {icon}
      <button type="button" data-action={ACTION[file.from]} data-kept-open className="flex min-w-0 flex-1 cursor-pointer flex-col text-left outline-none focus-visible:underline">
        <span className="truncate text-[13px] leading-[18px] text-foreground">
          <bdi>{file.name}</bdi>
        </span>
        <span className="text-xs leading-4 text-foreground-muted">{file.line}</span>
      </button>
      <button ref={forget} type="button" data-kept-forget aria-label={`${list.forget}: ${file.name}`} onClick={() => setAsking(true)} className={`${BUTTON} text-foreground-muted hover:text-foreground`}>
        {list.forget}
      </button>
    </li>
  );
}

/** The list, or nothing with no file kept. `className` is its place's. */
export function KeptFiles({ list, className }: { list: KeptList; className?: string }) {
  if (!list.head || list.files.length === 0) return null;
  return (
    <section aria-label={list.head} data-kept-files className={`flex min-h-0 w-full max-w-[560px] flex-col overflow-y-auto overscroll-contain rounded-xl border border-border bg-surface p-1.5 ${className ?? ''}`}>
      <p className="m-0 px-3 pt-1.5 pb-1 text-[11.5px] leading-4 text-pretty text-foreground-subtle">{list.head}</p>
      {list.said && <p className="m-0 px-3 pb-1 text-[11.5px] leading-4 text-pretty text-foreground-muted">{list.said}</p>}
      <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
        {list.files.map((file) => (
          <Row key={file.key} file={file} list={list} />
        ))}
      </ul>
    </section>
  );
}

/** The kept views' one live region (`docs/DECISIONS.md`, "Scope",
 *  2026-12-19, "Views brought back…"): what is kept, forgotten, brought
 *  back, changed in another tab, opened from a link or refused, and moved,
 *  each the app's news as it was set (`state.keptNews`). A notice that
 *  says the same takes no role of its own (`quiet`). Polite; each news a
 *  new node, so the same words twice are heard twice. */
export function KeptNews({ state }: { state: FrameState }) {
  const news = state.keptNews;
  // Said only once the page has seen it change: news already set as
  // React's chunk loads is old.
  const [seen] = useState(() => getState().keptNews?.id ?? 0);
  const fresh = news && news.id !== seen ? news : null;
  return (
    <div role="status" data-kept-news className="sr-only">
      {fresh && <span key={fresh.id}>{fresh.text}</span>}
    </div>
  );
}
