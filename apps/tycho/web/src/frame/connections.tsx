/**
 * The Engine tab's Connections section (Trust 1 to 7 on the design canvas;
 * `docs/DECISIONS.md`, "Scope", 2026-12-16): what the browser enforces,
 * then what was counted, every word the app's (`crate/src/trust.rs`,
 * `TrustView`). Under what DuckDB holds and over Freeing memory
 * (`engine.tsx`); opened at it by the status bar's "Local only" and the
 * phone's file head (`openConnections`).
 *
 * - **The rule in one sentence,** and its scope beside the name: this site
 *   only, or any https site on the page in its remote state, never the
 *   strict page's promise there.
 * - **What came in:** "Fetched from …", opening to the files by kind; a
 *   remote host's reads as the ledger names them; what was read from the
 *   device, said apart.
 * - **What was refused:** a row a site and a kind, counted, five sites then
 *   "and N more". A host is text from outside: drawn as text, never a link
 *   or markup.
 * - **"Sent: No figure",** with why; **"Kept on this device",** each thing
 *   with its way out: an export's copy with Remove, none while an export
 *   still writes or saves it (`exportCalls.removeKept`).
 * - **The offline line** from the moment it's true; Safari's silence on
 *   the worker's refusals; the rule's text, opening, and where the browser
 *   shows the one it enforces; what the rule doesn't cover.
 *
 * Its news (a site's first refusal, the offline line as it becomes true)
 * is said by `TrustNews`, in the frame, so it's heard with the panel shut.
 */

import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { loadXlsxSupport, readStoredAgain } from '../trust.ts';
import { exportCalls, getConnectionsAsks, keptForget, keptForgetAll, subscribeConnections, takeConnectionsAsk } from './core.ts';
import { Icon } from './icons.tsx';
import type { FrameState, TrustRow, TrustView } from './state.ts';

const NOTE = 'm-0 text-[11.5px] leading-4 text-pretty text-foreground-subtle';
const SUB = 'flex items-baseline gap-2.5 pl-4 text-[11.5px] leading-4';

/** A line: its label, its figure, a note under it; `open` makes the label
 *  a disclosure (the files by kind, the rule's text). */
function Line({ row, open, toggle, controls }: { row: TrustRow; open?: boolean; toggle?: () => void; controls?: string }) {
  const label = toggle ? (
    <button type="button" aria-expanded={open} aria-controls={controls} onClick={toggle} className="-ml-0.5 flex min-w-0 cursor-pointer items-center gap-1 rounded text-left text-foreground outline-none hover:text-foreground focus-visible:ring-1 focus-visible:ring-accent">
      <Icon name={open ? 'chevd' : 'chevr'} size={12} className="shrink-0 text-foreground-subtle" />
      <span>{row.label}</span>
    </button>
  ) : (
    <dt className="min-w-0 text-foreground">{row.label}</dt>
  );
  return (
    <div data-trust-row={row.label} className="flex flex-col gap-0.5">
      <div className="flex items-baseline justify-between gap-3">
        {toggle ? <dt className="contents">{label}</dt> : label}
        <dd className="m-0 shrink-0 whitespace-nowrap text-foreground-muted tabular-nums">{row.value}</dd>
      </div>
      {row.note && <p className={NOTE}>{row.note}</p>}
    </div>
  );
}

function Blocked({ blocked, webkit }: { blocked: TrustView['blocked']; webkit: string | null }) {
  return (
    <div data-trust-blocked className="flex flex-col gap-1">
      <dl className="m-0">
        <Line row={{ label: 'Blocked', value: blocked.value, note: null }} />
      </dl>
      {blocked.rows.length > 0 && (
        <ul aria-label="Blocked connections" className="m-0 flex list-none flex-col gap-[3px] p-0">
          {blocked.rows.map((row) => (
            <li key={`${row.host} ${row.kind}`} data-blocked-host className={SUB}>
              {/* Text from outside: never a link. */}
              <span className="min-w-0 flex-1 truncate font-mono text-error" title={row.host}>
                {row.host}
              </span>
              <span className="shrink-0 text-foreground-subtle">{row.kind}</span>
              <span className="w-10 shrink-0 text-right text-foreground-muted tabular-nums">{row.count}</span>
            </li>
          ))}
          {blocked.more && <li className="pl-4 text-[11.5px] leading-4 text-foreground-subtle">{blocked.more}</li>}
        </ul>
      )}
      {webkit && <p className={NOTE}>{webkit}</p>}
    </div>
  );
}

function Kept({ kept, all }: { kept: TrustView['kept']; all: TrustView['keptAll'] }) {
  // The head alone ("No copy of a file"), or with its value empty, each
  // thing kept under it. Where the page's storage holds anything, its
  // total moves to the foot with "Forget everything" (Trust 11).
  const nested = kept.length > 1;
  const head = kept[0];
  const total = head?.forgetAll ? head.value : null;
  return (
    <div data-trust-kept className="flex flex-col gap-2">
      {kept.map((row, index) => (
        // An export's copy by its stored name (two under way share a
        // label); the head, the switch, and the tab's note by their own.
        <div key={row.forget ?? row.file ?? `label ${row.label}`} data-kept={index === 0 ? 'head' : (row.file ?? '')} className={`flex flex-col gap-1 ${nested && index > 0 ? 'pl-4' : ''}`}>
          <div className="flex min-h-6 items-center justify-between gap-2.5">
            <span className="min-w-0 text-foreground [overflow-wrap:anywhere]">
              <bdi>{row.label}</bdi>
            </span>
            <span className="flex shrink-0 items-center gap-2 whitespace-nowrap text-foreground-muted tabular-nums">
              {row.forgetAll ? null : row.value}
              {row.remove && <RemoveButton file={row.remove} label={row.label} />}
              {row.forget && <ForgetButton keyName={row.forget} label={row.label} />}
            </span>
          </div>
          {row.note && <p className={NOTE}>{row.note}</p>}
        </div>
      ))}
      {total !== null && <ForgetAll total={total} all={all} />}
    </div>
  );
}

const ROW_BUTTON =
  'flex h-6 shrink-0 cursor-pointer items-center rounded-md border border-border-strong px-2.5 text-xs text-foreground outline-none hover:bg-surface-active focus-visible:border-accent disabled:cursor-default disabled:opacity-60';

/** A kept file's Forget: at once, since the section names what it
 *  forgets; the open file's is its switch turned off (the app's). */
function ForgetButton({ keyName, label }: { keyName: string; label: string }) {
  const [pressed, setPressed] = useState(false);
  return (
    <button
      type="button"
      data-forget-kept={keyName}
      aria-label={`Forget ${label}'s views`}
      disabled={pressed}
      onClick={() => {
        setPressed(true);
        keptForget(keyName);
      }}
      className={ROW_BUTTON}
    >
      Forget
    </button>
  );
}

/** "In all" with the total and "Forget everything", asked once in its
 *  place (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The switch is one
 *  file's…"). */
function ForgetAll({ total, all }: { total: string; all: TrustView['keptAll'] }) {
  const [asking, setAsking] = useState(false);
  const yes = useRef<HTMLButtonElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const back = useRef(false);
  useEffect(() => {
    if (asking) yes.current?.focus({ preventScroll: true });
    else if (back.current) button.current?.focus({ preventScroll: true });
    back.current = false;
  }, [asking]);
  const keep = () => {
    back.current = true;
    setAsking(false);
  };
  if (asking)
    return (
      <div
        data-forget-all-ask
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.preventDefault();
          event.stopPropagation();
          keep();
        }}
        className="flex flex-col gap-1.5 rounded-md bg-surface-raised px-2.5 py-2"
      >
        <span className="text-foreground">{all.ask}</span>
        <p className={NOTE}>{all.note}</p>
        <span className="flex items-center gap-2">
          <button ref={yes} type="button" data-forget-all-yes onClick={() => keptForgetAll()} className={ROW_BUTTON}>
            {all.yes}
          </button>
          <button type="button" data-forget-all-no onClick={keep} className="flex h-6 cursor-pointer items-center rounded-md px-2.5 text-xs text-foreground-muted outline-none hover:text-foreground focus-visible:shadow-[inset_0_0_0_1px_var(--accent)]">
            {all.no}
          </button>
        </span>
      </div>
    );
  return (
    <div data-kept="all" className="flex min-h-6 items-center justify-between gap-2.5">
      <span className="text-foreground">{all.label}</span>
      <span className="flex shrink-0 items-center gap-2 whitespace-nowrap text-foreground-muted tabular-nums">
        {total}
        <button ref={button} type="button" data-forget-all onClick={() => setAsking(true)} className={ROW_BUTTON}>
          {all.button}
        </button>
      </span>
    </div>
  );
}

function RemoveButton({ file, label }: { file: string; label: string }) {
  // Pressed once: the row goes when the storage is read again.
  const [pressed, setPressed] = useState(false);
  return (
    <button
      type="button"
      data-remove-kept={file}
      aria-label={`Remove ${label}`}
      disabled={pressed}
      onClick={() => {
        setPressed(true);
        exportCalls.removeKept(file);
      }}
      className="flex h-6 shrink-0 cursor-pointer items-center rounded-md border border-border-strong px-2.5 text-xs text-foreground outline-none hover:bg-surface-active focus-visible:border-accent disabled:cursor-default disabled:opacity-60"
    >
      Remove
    </button>
  );
}

/** The section. `shown`: its tab is the one shown, so a door's press
 *  scrolls to it and gives it focus. */
export function Connections({ trust, shown }: { trust: TrustView; shown: boolean }) {
  const [kinds, setKinds] = useState(false);
  const [rule, setRule] = useState(false);
  const section = useRef<HTMLElement>(null);
  const asks = useSyncExternalStore(subscribeConnections, getConnectionsAsks, () => 0);
  // Shown, or its door pressed: the storage read again, which another tab
  // may have changed (its export, or its Remove of this tab's copy).
  useEffect(() => {
    if (shown) readStoredAgain();
  }, [asks, shown]);
  useEffect(() => {
    if (!shown || !takeConnectionsAsk()) return;
    // After the tab (or the phone's sheet) has laid out; never canceled,
    // since the ask is taken.
    requestAnimationFrame(() => {
      const at = section.current;
      const scroller = at?.closest<HTMLElement>('[data-engine-scroll]');
      if (!at || !scroller) return;
      scroller.scrollTop = at.offsetTop;
      at.focus({ preventScroll: true });
    });
  }, [asks, shown]);
  return (
    <section
      ref={section}
      id="connections"
      tabIndex={-1}
      aria-labelledby="connections-title"
      data-remote={trust.remote ? '' : undefined}
      className="flex flex-col gap-2.5 border-b border-border px-3 py-3 outline-none focus:shadow-[inset_2px_0_0_var(--accent)]"
    >
      <div className="flex items-baseline justify-between gap-3">
        <h3 id="connections-title" className="m-0 text-[12.5px] font-medium text-foreground">
          {trust.title}
        </h3>
        <span data-trust-scope className="flex items-center gap-[5px] text-xs text-foreground-muted">
          <Icon name={trust.remote ? 'globe' : 'lock'} size={12} className="shrink-0" />
          {trust.scope}
        </span>
      </div>
      <p data-trust-lead className="m-0 text-[11.5px] leading-4 text-pretty text-foreground-muted">
        {trust.lead}
      </p>
      <dl className="m-0 flex flex-col gap-2.5">
        <div className="flex flex-col gap-1">
          <Line row={trust.fetched} open={kinds} toggle={trust.kinds.length > 0 ? () => setKinds(!kinds) : undefined} controls="connections-kinds" />
          {kinds && (
            <ul id="connections-kinds" className="m-0 flex list-none flex-col gap-[3px] p-0">
              {trust.kinds.map((kind) => (
                <li key={kind.label} data-trust-kind className={`${SUB} text-foreground-muted`}>
                  <span className="min-w-0 flex-1 text-pretty">{kind.label}</span>
                  <span className="shrink-0 text-foreground-subtle tabular-nums">{kind.files}</span>
                  <span className="w-[76px] shrink-0 text-right whitespace-nowrap tabular-nums">{kind.size}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
        {trust.remoteRead && <Line row={trust.remoteRead} />}
        {trust.device && <Line row={trust.device} />}
      </dl>
      <Blocked blocked={trust.blocked} webkit={trust.webkit} />
      <dl className="m-0">
        <Line row={trust.sent} />
      </dl>
      <Kept kept={trust.kept} all={trust.keptAll} />
      {trust.offline && (
        <p data-trust-offline className="m-0 flex items-start gap-1.5 text-xs leading-[17px] text-foreground">
          <Icon name="check" size={13} className="mt-0.5 shrink-0 text-ok" />
          <span>{trust.offline}</span>
        </p>
      )}
      {/* XLSX support, fetched apart, until it is in (Excel 21): the
          message and its press together. */}
      {trust.xlsx && (
        <p role="status" data-trust-xlsx={trust.xlsx.state} className="m-0 flex items-start gap-1.5 text-xs leading-[17px] text-foreground-muted">
          <Icon name="download" size={13} className="mt-0.5 shrink-0 text-foreground-subtle" />
          <span>
            {trust.xlsx.text}
            {trust.xlsx.button && (
              <>
                {' '}
                <button type="button" data-trust-xlsx-load onClick={loadXlsxSupport} className="cursor-pointer whitespace-nowrap text-accent outline-none hover:underline focus-visible:underline">
                  {trust.xlsx.button}
                </button>
              </>
            )}
          </span>
        </p>
      )}
      {trust.remoteNote && <p className="m-0 text-[11.5px] leading-4 text-pretty text-foreground-muted">{trust.remoteNote}</p>}
      {trust.rule.length > 0 && (
        <div data-trust-rule className="flex flex-col gap-1.5">
          <button type="button" aria-expanded={rule} aria-controls="connections-rule" onClick={() => setRule(!rule)} className="-ml-0.5 flex cursor-pointer items-center gap-1 self-start rounded text-left text-[12.5px] text-foreground outline-none focus-visible:ring-1 focus-visible:ring-accent">
            <Icon name={rule ? 'chevd' : 'chevr'} size={12} className="shrink-0 text-foreground-subtle" />
            {trust.ruleTitle}
          </button>
          {rule && (
            <div id="connections-rule" className="flex flex-col gap-1.5">
              <pre className="m-0 rounded-md border border-border bg-background px-2.5 py-2 font-mono text-[10.5px] leading-[15px] whitespace-pre-wrap text-foreground-muted [overflow-wrap:anywhere]">{trust.rule.join('\n')}</pre>
              <p className={NOTE}>{trust.ruleWhere}</p>
            </div>
          )}
        </div>
      )}
      <p className={NOTE}>{trust.limits}</p>
    </section>
  );
}

/** The section's news, said once each (a site's first refusal, the
 *  offline line as it becomes true), politely, with the panel open or not. */
export function TrustNews({ state }: { state: FrameState }) {
  const news = state.trust.news;
  return (
    <div role="status" data-trust-news className="sr-only">
      {news && <span key={news.id}>{news.text}</span>}
    </div>
  );
}
