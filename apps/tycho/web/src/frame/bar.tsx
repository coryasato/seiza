/**
 * The command bar (`docs/DECISIONS.md`, "Scope", 2026-11-20, "The input is
 * a command bar at the top center, apart from the log"), as the design
 * canvas's "Command bar" page draws it: an input, the list of what matches
 * the part being typed, and what Enter would do. The crate parses,
 * completes, and runs (`App.complete`, `App.command`); this draws what it
 * says. Built on Base UI's Autocomplete, inline, so its focus, keys, and
 * ARIA are the component's.
 *
 * One box, two places: with no file open it's the first screen's box (its
 * rows the ways to open one, prerendered and run by `core.ts` until React
 * hydrates); with one open it sits in the top bar and opens over the page
 * on a press or Cmd/Ctrl+K (`core.ts`'s `openBar`).
 */

import { Autocomplete } from '@base-ui/react/autocomplete';
import { type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import sample from 'virtual:tycho-sample';
import { isAddress } from './address.ts';
import { AskPanel, FooterAskPanel } from './ask.tsx';
import { appNow, boxHydrated, canvasKeys, closeBar, commandOf, dismissAsk, focusTable, getOpenAsked, isBarOpen, modKey, openBar, sendCommand, setFirstAsk, subscribeBar, subscribeBarSeed, subscribeOpenAsked, takeBarSeed } from './core.ts';
import { Badge, Icon, type IconName } from './icons.tsx';
import { LinkBlock, pressBlock, shownBlock } from './link.tsx';
import { TopValues } from './log.tsx';
import { copyContext, useContextSaidHere } from './share.tsx';
import { STOP_IT } from './stop-ask.ts';
import { type Completion, type CompletionItem, type FrameState, type Sentence, takeBarFrom } from './state.ts';

type Place = 'first' | 'bar';

/** A row of the bar's list: a completion, or a way to open a file. */
type Entry =
  | { id: string; kind: 'complete'; item: CompletionItem }
  | { id: string; kind: 'open'; action: 'pick' | 'sample' | 'url'; head: string; sub: string; key: string };

interface Group {
  value: string;
  items: Entry[];
}

const PLACEHOLDER = 'Type a command or paste an action';
/** The first screen's: its box takes a Parquet file's address. */
const FIRST_PLACEHOLDER = "Paste a Parquet file's URL";

/** The sample's size, some megabytes, as the app writes a file's
 *  (`crate/src/remote.rs`, `mb`). */
const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(bytes < 9.95e6 ? 1 : 0).replace('.0', '')} MB`;

/** The ways to open a file: the first screen's rows, and the end of the
 *  open bar's list. Pressed by their `data-action` (Base UI names an
 *  item's DOM id, which the input's `aria-activedescendant` points at).
 *  The first screen's last is the URL row: it puts focus in the box. */
function openRows(place: Place): Entry[] {
  const url: Entry[] =
    place === 'first' ? [{ id: 'open-url', kind: 'open', action: 'url', key: 'U', head: 'Open a Parquet file from a URL', sub: "Only the parts in view are read. The file's host has to allow it." }] : [];
  return [
    { id: 'open-file', kind: 'open', action: 'pick', key: 'O', head: 'Choose a file', sub: 'CSV, XLSX, JSONL, or Parquet, any size. Read here in your browser, never uploaded.' },
    {
      id: 'try-sample',
      kind: 'open',
      action: 'sample',
      key: 'S',
      head: 'Try the sample',
      sub: `${sample.title} · ${sample.rows.toLocaleString('en-US')} rows · a ${megabytes(sample.bytes)} download`,
    },
    ...url,
  ];
}

const VERB_ICONS: Record<string, IconName> = { pin: 'pin', unpin: 'pin', jump: 'rows', undo: 'restore', find: 'search', clear: 'x', top: 'rows', nulls: 'hash', distinct: 'hash' };

const Kbd = ({ children }: { children: ReactNode }) => <kbd className="kbd">{children}</kbd>;

function Keys({ pairs, right }: { pairs: [string, string][]; right?: string }) {
  return (
    <div className="flex items-center justify-between gap-3 border-t border-border px-3 py-2 text-[11.5px] text-foreground-subtle max-sm:hidden">
      <span className="flex items-center gap-3">
        {pairs.map(([key, what]) => (
          <span key={key} className="flex items-center gap-[5px]">
            <Kbd>{key}</Kbd>
            {what}
          </span>
        ))}
      </span>
      {right && (
        <span data-foot-right className="min-w-0 truncate">
          {right}
        </span>
      )}
    </div>
  );
}

/** The command's parts across the top, the one being typed marked. */
function Slots({ slots }: { slots: Completion['slots'] }) {
  if (slots.length === 0) return null;
  const look = { done: 'border-border-strong text-foreground', now: 'border-transparent bg-accent-tint text-accent', next: 'border-border-strong text-foreground-subtle' };
  return (
    <div className="flex flex-wrap items-center gap-1.5 border-b border-border px-3 py-2.5">
      {slots.map((slot, i) => (
        <span key={i} className={`rounded-[5px] border px-[7px] font-mono text-[11.5px] leading-5 whitespace-nowrap ${look[slot.state]}`}>
          {slot.text}
        </span>
      ))}
    </div>
  );
}

/** The list's heading for what's being completed. */
function groupLabel(completion: Completion, text: string): string {
  const parts: Partial<Record<Completion['part'], string>> = { operator: 'Operators', value: 'Values', direction: 'Directions', clear: 'Clear' };
  const named = parts[completion.part];
  if (named) return named;
  if (completion.part !== 'column') return 'Commands';
  const typed = text.slice(completion.from, completion.to).replace(/^"/, '').trim();
  return typed ? `Columns matching "${typed}"` : 'Columns';
}

/** The part being typed as a name: a quote opening it taken off, one
 *  closing it too, and a quote inside written twice read as one (as the
 *  crate's `tokenize` reads it). */
function partOf(completion: Completion, text: string): string {
  const part = text.slice(completion.from, completion.to);
  if (!part.startsWith('"')) return part;
  return part.slice(1).replace(/"$/, '').replaceAll('""', '"');
}

/** A whole command's own match: the column its part names, matched as the
 *  crate matches it, without regard to case. What Enter would do shows it,
 *  so the list doesn't. */
function ownMatch(completion: Completion, text: string, item: CompletionItem): boolean {
  return completion.preview.kind === 'command' && item.label.toLowerCase() === partOf(completion, text).toLowerCase();
}

/** The groups the list shows: on the first screen its rows alone; in the
 *  bar, with nothing typed, the commands and then the rows; while a part
 *  is typed, what matches it. */
function groupsOf(place: Place, completion: Completion | null, text: string): Group[] {
  if (place === 'first') return [{ value: 'Open', items: openRows(place) }];
  // A whole command lists only what else the part could be.
  const items: Entry[] = (completion?.items ?? [])
    .filter((item) => !ownMatch(completion!, text, item))
    .map((item, i) => ({ id: `complete-${i}`, kind: 'complete', item }));
  if (text.trim() === '') return [{ value: 'Commands', items }, { value: 'Open', items: openRows(place) }].filter((group) => group.items.length > 0);
  return items.length > 0 && completion ? [{ value: groupLabel(completion, text), items }] : [];
}

/** `phone`: shown at a phone too; a refused file from a URL leaves the
 *  one way on there (URL 15). */
function FirstRow({ entry, busy, phone, address }: { entry: Extract<Entry, { kind: 'open' }>; busy: boolean; phone: boolean; address: boolean }) {
  // An address in the box: Enter sends it, so the URL row alone is drawn
  // as Enter's, whatever Base UI's own highlight is on, and its press does
  // the same (`core.ts`, `ACTIONS.url`).
  const enters = address && entry.action === 'url';
  const look = enters ? 'bg-surface-active text-accent' : address ? 'hover:bg-surface-raised' : 'data-[highlighted]:bg-surface-active data-[highlighted]:text-accent';
  return (
    <Autocomplete.Item
      value={entry}
      data-action={entry.action}
      data-key={entry.key}
      data-enters={enters || undefined}
      aria-busy={busy}
      className={`group flex cursor-pointer items-center gap-3 rounded-lg px-3 py-2.5 text-foreground-muted outline-none ${look} max-sm:items-start ${phone ? '' : 'max-sm:hidden'}`}
    >
      <Icon name={entry.action === 'pick' ? 'file' : entry.action === 'url' ? 'link' : 'rows'} size={16} className="max-sm:mt-0.5" />
      <span className="flex min-w-0 flex-1 flex-col gap-px">
        <span className="text-sm font-medium text-foreground">{busy ? `${entry.head}…` : entry.head}</span>
        <span className="text-[12.5px] leading-[17px] text-foreground-muted">{entry.sub}</span>
      </span>
      <kbd className="kbd max-sm:hidden">{enters ? '↵' : entry.key}</kbd>
    </Autocomplete.Item>
  );
}

/** A row of the open bar's list: a finger tall at a phone. */
function BarRow({ entry, typed, onComplete }: { entry: Entry; typed: string; onComplete: (item: CompletionItem) => void }) {
  const row = 'flex h-8 w-full cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-left outline-none hover:bg-surface-raised data-[highlighted]:bg-surface-active max-sm:h-11 max-sm:rounded-none max-sm:px-3';
  const asked = useSyncExternalStore(subscribeOpenAsked, getOpenAsked, () => null);
  if (entry.kind === 'open' && asked === entry.action) {
    // Asked while an export is written: a second press opens, and stops it.
    return (
      <Autocomplete.Item value={entry} data-action={entry.action} data-export-ask="" className={`${row} h-auto min-h-8 py-1.5 max-sm:h-auto`}>
        <Icon name="info" className="text-error" />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="text-[13px] text-foreground max-sm:text-sm">{STOP_IT}</span>
          <span className="text-xs text-error">{entry.action === 'pick' ? 'Press again to stop it and choose a file' : 'Press again to stop it and open the sample'}</span>
        </span>
      </Autocomplete.Item>
    );
  }
  if (entry.kind === 'open') {
    return (
      <Autocomplete.Item value={entry} data-action={entry.action} className={row}>
        <Icon name={entry.action === 'pick' ? 'file' : 'rows'} className="text-foreground-muted" />
        <span className="min-w-0 flex-1 truncate text-[13px] text-foreground max-sm:text-sm">{entry.head}</span>
        <span className="min-w-0 truncate text-xs text-foreground-subtle max-sm:hidden">{entry.action === 'pick' ? 'CSV, XLSX, JSONL, or Parquet, from this device' : sample.title}</span>
      </Autocomplete.Item>
    );
  }
  const { item } = entry;
  const label =
    item.kind && typed && item.label.toLowerCase().startsWith(typed.toLowerCase()) ? (
      <>
        <span className="text-accent">{item.label.slice(0, typed.length)}</span>
        {item.label.slice(typed.length)}
      </>
    ) : (
      item.label
    );
  return (
    <Autocomplete.Item value={entry} onClick={() => onComplete(item)} className={`${row} ${item.later ? 'opacity-60' : ''}`}>
      {item.kind ? <Badge kind={item.kind} /> : <Icon name={VERB_ICONS[item.label] ?? 'prompt'} className="text-foreground-muted" />}
      <span className={`min-w-0 flex-1 truncate ${item.kind ? 'text-[13px] max-sm:text-sm' : 'font-mono text-[12.5px]'} text-foreground`}>{label}</span>
      <span className="shrink-0 text-xs whitespace-nowrap text-foreground-subtle">{item.kind ? `${item.kind} · ${item.detail}` : item.detail}</span>
    </Autocomplete.Item>
  );
}

/** The view an action runs in, where it isn't the one in front: its line
 *  over the steps (Context 6). */
function RunsIn({ line }: { line: string }) {
  return (
    <div data-runs-in className="flex items-center gap-2 px-0.5 pb-1 text-[12.5px] text-foreground">
      <Icon name="info" className="text-accent" />
      <span>{line}</span>
    </div>
  );
}

/** What the view an action reads or is added to holds already: its line
 *  over the steps, under `RunsIn`'s where both show. */
function Holds({ line }: { line: string }) {
  return (
    <div data-holds className="flex items-start gap-2 px-0.5 pb-1 text-[12.5px] text-foreground-muted">
      <Icon name="info" className="mt-0.5 shrink-0 text-foreground-subtle" />
      <span className="text-pretty">{line}</span>
    </div>
  );
}

/** The lines over an action's steps: where it runs, and what that view
 *  holds. */
function OverSteps({ preview }: { preview: Completion['preview'] }) {
  if (!preview.runsIn && !preview.holds) return null;
  return (
    <div className="flex flex-col">
      {preview.runsIn && <RunsIn line={preview.runsIn.line} />}
      {preview.holds && <Holds line={preview.holds} />}
    </div>
  );
}

/** The answer to a sentence, one block before Enter and after it (Command
 *  5, Context 1 and 2), every word the app's: Copy context (the plain
 *  context alone) and See the commands, and the line under them, which a
 *  copy's outcome takes the place of, said once in the block's own region
 *  (a copy answers a press, not a command). `answered`: after Enter, when
 *  its words are the bar's answer, said by the kept last answer
 *  (`LastAnswer`), never here. */
function SentenceAnswer({ words, answered, onCommands }: { words: Sentence; answered: boolean; onCommands: () => void }) {
  const said = useContextSaidHere('bar');
  return (
    <div data-sentence data-answered={answered || undefined} className="flex flex-col gap-3 px-4 pt-[18px] pb-4">
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium text-foreground">{words.heading}</span>
        <span className="text-[13px] leading-[19px] text-pretty text-foreground-muted">{words.body}</span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          data-copy-context
          onClick={() => copyContext(false, 'bar')}
          className="flex h-[30px] cursor-pointer items-center gap-1.5 rounded-[7px] bg-accent-fill px-3 text-[13px] font-semibold text-accent-on outline-none focus-visible:shadow-[0_0_0_2px_var(--accent)]"
        >
          <Icon name="copy" />
          Copy context
        </button>
        <button
          type="button"
          onClick={onCommands}
          className="h-[30px] cursor-pointer rounded-[7px] border border-border-strong px-3 text-[13px] text-foreground outline-none hover:bg-surface-raised focus-visible:border-accent"
        >
          See the commands
        </button>
      </div>
      <div data-context-line className={`flex items-start gap-1.5 text-xs leading-[18px] ${said?.error ? 'text-error' : said ? 'text-foreground' : 'text-foreground-subtle'}`}>
        {said && !said.error && <Icon name="check" size={13} className="mt-0.5 shrink-0 text-ok" />}
        <span className="text-pretty">{said?.text ?? words.context}</span>
      </div>
      <div role="status" data-context-said className="sr-only">
        {said && <span key={said.seq}>{said.text}</span>}
      </div>
    </div>
  );
}

/** What Enter would do, or what the last Enter was answered. */
function Preview({ completion, answer, onCommands }: { completion: Completion | null; answer: FrameState['answer']; onCommands: () => void }) {
  const sentence = answer?.sentence ?? completion?.preview.sentence ?? null;
  if (answer?.kind === 'sentence' && sentence) return <SentenceAnswer words={sentence} answered onCommands={onCommands} />;
  // The answer's words, drawn; a screen reader hears them once, from the
  // kept last answer (`LastAnswer`), so this holds no role.
  if (answer) {
    return (
      <div data-bar-answer className={`flex flex-col gap-2 px-3.5 py-3 text-[13px] leading-[19px] ${answer.error ? 'text-error' : 'text-foreground-muted'}`}>
        <span>{answer.text}</span>
        {answer.values.length > 0 && <TopValues values={answer.values} />}
      </div>
    );
  }
  const preview = completion?.preview;
  if (!preview) return null;
  switch (preview.kind) {
    case 'command':
      return (
        <div className="flex flex-col gap-3 px-3 py-3.5">
          <OverSteps preview={preview} />
          {preview.steps.map((step) => (
            <div key={step} className="flex items-center gap-2 text-[13.5px] text-foreground">
              <Icon name={VERB_ICONS[completion.slots[0]?.text ?? ''] ?? 'prompt'} className="text-accent" />
              <span>{step}</span>
            </div>
          ))}
          {preview.json && (
            <div className="flex flex-col gap-[5px]">
              <span className="text-[11px] text-foreground-subtle">The action it becomes</span>
              <div className="rounded-md border border-border bg-background px-2.5 py-[9px] font-mono text-xs leading-[18px] break-all text-foreground-muted">{preview.json}</div>
            </div>
          )}
        </div>
      );
    case 'action': {
      const count = preview.steps.length;
      return (
        <>
          <div className="flex items-center gap-2 border-b border-border px-3 py-2.5 text-[12.5px] text-foreground-muted">
            <Icon name="clipboard" className="text-accent" />
            <span className="font-medium text-foreground">A pasted action</span>
            <span>
              · {count} {count === 1 ? 'step' : 'steps'} · checked against this file's columns
            </span>
          </div>
          <div className="flex flex-col gap-1.5 p-3">
            <OverSteps preview={preview} />
            {preview.steps.map((step, i) => (
              <div key={i} className="flex h-8 items-center gap-2.5 rounded-md border border-border bg-background px-2.5">
                <span className="text-[11px] text-foreground-subtle tabular-nums">{i + 1}</span>
                <span className="text-[13px] text-foreground">{step}</span>
              </div>
            ))}
            <div className="pt-1.5 text-xs leading-[18px] text-foreground-subtle">Nothing runs until you press Enter. An action can change this view; it can't open another file, save one, or send data anywhere.</div>
          </div>
        </>
      );
    }
    case 'sentence':
      return sentence && <SentenceAnswer words={sentence} answered={false} onCommands={onCommands} />;
    case 'refused':
    case 'later':
    case 'open':
    case 'ask':
    case 'url':
      return (
        <div role={preview.error ? 'alert' : 'status'} className={`px-3.5 py-3 text-[13px] leading-[19px] ${preview.error ? 'text-error' : 'text-foreground-muted'}`}>
          {preview.text}
        </div>
      );
    default:
      return null;
  }
}

/** The foot's keys for what's shown. */
function footKeys(completion: Completion | null, text: string, answered: FrameState['answer'], views: FrameState['views']): { pairs: [string, string][]; right?: string } {
  const kind = completion?.preview.kind ?? 'empty';
  // A command that makes a view names the view it reads (Review 7), as
  // "+"'s menu and the group editor do; one that runs in the view a
  // grouping came from names that view, whatever it does there (Context 6).
  const runsIn = completion?.preview.runsIn;
  const shown = runsIn ? views.find((view) => view.id === runsIn.view) : completion?.preview.opens ? views.find((view) => view.current) : undefined;
  const reads = shown && (completion?.preview.opens ? `Reads the view "${shown.name}"${shown.rows ? ` · ${shown.rows}` : ''}` : `Added to the view "${shown.name}"`);
  if (answered?.kind === 'asking') return { pairs: [['esc', 'cancel']] };
  if (answered) return { pairs: [['esc', 'close']] };
  if (text.trim() === '') return { pairs: [['↑↓', 'move'], ['↵', 'choose'], ['esc', 'close']], right: 'Or paste an action from your assistant' };
  if (kind === 'command') return { pairs: [['↵', 'run'], ['esc', 'close']], right: reads };
  if (kind === 'action') {
    const count = completion!.preview.steps.length;
    return { pairs: [['↵', count === 2 ? 'run both' : count === 1 ? 'run' : `run all ${count}`], ['esc', 'cancel']], right: reads };
  }
  if ((completion?.items.length ?? 0) > 0) return { pairs: [['↑↓', 'move'], ['tab', 'complete'], ['esc', 'close']] };
  return { pairs: [['esc', 'close']] };
}

/**
 * The box: input, list, and what Enter would do. `place` says which:
 * `first` (no file; its rows, prerendered) or `bar` (over the page).
 */
export function CommandBox({ place, state }: { place: Place; state: FrameState }) {
  // The bar's box takes what it was opened on (`openBarWith`); the first
  // screen's, nothing.
  const [seed] = useState(() => (place === 'bar' ? takeBarSeed() : ''));
  const [text, setText] = useState(seed);
  const [caret, setCaret] = useState(seed.length);
  /** The text came from a paste, not keys: set by the change a paste
   *  makes (`onPaste` comes first and marks the next change), cleared by
   *  any other. */
  const pasted = useRef(false);
  const pasting = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  const highlighted = useRef<Entry | undefined>(undefined);
  /** The command whose answer is shown: this box's last, until the text
   *  changes. An answer to another command (one sent before, answered
   *  late) is never shown or acted on (`Answer.ask`). */
  const [shown, setShown] = useState<number | null>(null);
  /** This box's command still to be answered. */
  const asked = useRef<number | null>(null);
  const nextCaret = useRef<number | null>(seed ? seed.length : null);

  // Read at once (`App.complete` is synchronous) for the text, the caret,
  // and the view the app last published. None on the first screen, which
  // lists its rows alone, or before the first frame.
  const completion = useMemo(() => {
    const app = appNow();
    return place === 'bar' && app ? app.complete(text, caret) : null;
    // `state` changes as the view does (a command ran, a column dragged).
  }, [place, text, caret, state]);

  const answer = state.answer && shown !== null && state.answer.ask === shown && text.trim() !== '' ? state.answer : null;

  // A command that ran closes the bar and gives the table the keys; any
  // other answer stays in it.
  useEffect(() => {
    if (asked.current === null || state.answer?.ask !== asked.current) return;
    // A question's own answer comes after its `asking`: kept for it.
    if (state.answer!.kind === 'asking') return;
    asked.current = null;
    // A file from a URL opening replaces the open one: the bar goes with it.
    if (place === 'bar' && (state.answer!.kind === 'done' || state.answer!.kind === 'undone' || state.answer!.kind === 'url')) closeBar('table');
    // The ask over the open file is drawn under the top bar's box, which
    // takes focus (URL 4).
    if (place === 'bar' && state.answer!.kind === 'switch') closeBar('none');
    // In the bar, a question's answer or a sentence's: its command's text
    // selected, so the next key or a paste replaces it, never adds to it
    // (`docs/DECISIONS.md`, "Scope", 2026-12-15, "The last answer is kept
    // in the page…"). A refusal's, or an ask's, is left as it is.
    if (place === 'bar' && (state.answer!.kind === 'answer' || state.answer!.kind === 'sentence') && !state.answer!.error) input.current?.select();
  }, [state.answer, place]);

  useLayoutEffect(() => {
    if (nextCaret.current === null || !input.current) return;
    // Set by `complete` for the text it wrote, which this render shows.
    input.current.setSelectionRange(nextCaret.current, nextCaret.current);
    setCaret(nextCaret.current);
    nextCaret.current = null;
  }, [text]);

  /** The first box's text typed or pasted before React took it (`core.ts`'s
   *  `firstKeys`): kept, so nothing is lost at the hand-over, and its
   *  change replayed by React is no edit, so what it was answered stays. */
  const handed = useRef<string | null>(null);
  const edit = (next: string) => {
    setText(next);
    setShown(null);
    if (place === 'first' && next === handed.current) {
      handed.current = null;
    } else if (place === 'first') {
      handed.current = null;
      setFirstAsk(null);
      // The ask is of the address it was asked for: let go, nothing said.
      if (state.ask) dismissAsk(undefined, false);
    }
  };

  useLayoutEffect(() => {
    if (place === 'first') boxHydrated();
    const typed = input.current?.value ?? '';
    if (place === 'first' && typed !== '') {
      handed.current = typed;
      nextCaret.current = typed.length;
      setText(typed);
    }
  }, [place]);

  // Opened on a verb while it's open (`openBarWith`): the text replaced,
  // the caret at its end.
  useEffect(() => {
    if (place !== 'bar') return;
    return subscribeBarSeed(() => {
      const seed = takeBarSeed();
      nextCaret.current = seed.length;
      edit(seed);
    });
  }, [place]);

  const run = () => {
    const app = appNow();
    if (!app || text.trim() === '') return;
    // A link's address, shown without its query: Enter is the ask's press.
    if (linked !== null && text === linked) {
      document.querySelector<HTMLButtonElement>('[data-ask-allow]')?.focus();
      return;
    }
    const ask = sendCommand(app, text, pasted.current ? 'pasted' : 'typed');
    asked.current = ask;
    setShown(ask);
    if (place === 'first') setFirstAsk(ask);
  };

  /** An item put in place of the part being typed; one a part follows (a
   *  verb, a filter's column or operator) takes a space after it, ready
   *  for that part. */
  const complete = (item: CompletionItem) => {
    if (!completion) return;
    const tail = text.slice(completion.to);
    const insert = item.text + (item.space && !tail.startsWith(' ') ? ' ' : '');
    const next = text.slice(0, completion.from) + insert + tail;
    input.current?.focus();
    // The same text again renders nothing, so the caret is put now.
    if (next === text) {
      const at = completion.from + insert.length;
      input.current?.setSelectionRange(at, at);
      setCaret(at);
      return;
    }
    nextCaret.current = completion.from + insert.length;
    pasted.current = false;
    edit(next);
  };

  const asking = place === 'first' && state.ask !== null && state.file === null;
  // An open waiting on its footer's ask (URL 20) takes the rows' place too.
  const footer = place === 'first' && state.footer !== null && state.file === null ? state.footer : null;
  // A link's address shows in the box, as if pasted (URL 6).
  const linked = asking && (state.ask!.kind === 'link' || state.ask!.kind === 'open') ? state.ask!.shown : null;
  const wasLinked = useRef<string | null>(null);
  useEffect(() => {
    // Shown, never sent: its query is the ask's alone. Let go, it leaves.
    if (linked !== null) setText(linked);
    else if (wasLinked.current !== null) setText((now) => (now === wasLinked.current ? '' : now));
    wasLinked.current = linked;
  }, [linked]);
  const groups = asking ? [] : groupsOf(place, completion, text);
  // A view's link waiting for its file (Link 1): its block in the rows'
  // place, at their height, the rows kept under it unseen so nothing
  // moves; Enter chooses the file and Escape dismisses the link while the
  // box is empty.
  const block = place === 'first' && !asking && footer === null ? shownBlock(state) : null;

  /** The bar closed by Escape or its button: a question it shows still
   *  out is canceled (the next command cancels one too, in the app). */
  const close = () => {
    if (answer?.kind === 'asking') appNow()?.cancel_question();
    closeBar('back');
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement> & { preventBaseUIHandler: () => void }) => {
    if (block && text.trim() === '' && ['Enter', 'Escape', 'ArrowUp', 'ArrowDown'].includes(event.key)) {
      // The rows under the block are unseen: their arrows and Enter too.
      event.preventBaseUIHandler();
      event.preventDefault();
      if (event.key === 'Enter') pressBlock('choose');
      else if (event.key === 'Escape') pressBlock('dismiss');
    } else if (event.key === 'Escape' && place === 'bar') {
      event.preventBaseUIHandler();
      event.preventDefault();
      close();
    } else if (event.key === 'Tab' && !event.shiftKey && completion && completion.items.length > 0 && text.trim() !== '') {
      event.preventBaseUIHandler();
      event.preventDefault();
      // What the arrows chose, else the first the list shows: never a
      // whole command's own match, which it doesn't.
      const entry = highlighted.current;
      const first = completion.items.find((item) => !ownMatch(completion, text, item));
      const item = entry?.kind === 'complete' ? entry.item : first;
      if (item) complete(item);
    } else if (event.key === 'Enter' && text.trim() !== '' && !(place === 'bar' && highlighted.current)) {
      // A line typed or pasted runs; a row the arrows chose is Base UI's
      // to press. On the first screen a row is always highlighted, and a
      // typed line is answered that a file opens first.
      event.preventBaseUIHandler();
      event.preventDefault();
      run();
    }
  };

  const busy = (action: string) => (action === 'pick' ? state.busy === 'file' : action === 'sample' && state.busy === 'sample');
  const keys = footKeys(completion, text, answer, state.views);
  const typed = completion ? partOf(completion, text) : '';

  return (
    <Autocomplete.Root
      items={groups}
      value={text}
      onValueChange={(value, details) => {
        // An item's press is ours: a completion goes in place of its part
        // (`complete`), and a row runs its `data-action` (`core.ts`).
        if (details.reason === 'item-press') return;
        pasted.current = pasting.current;
        pasting.current = false;
        // The caret with the text, so completion never reads one against
        // the other's last state (`onSelect` follows only after a render).
        setCaret(input.current?.selectionStart ?? value.length);
        edit(value);
      }}
      onItemHighlighted={(value) => {
        highlighted.current = value as Entry | undefined;
      }}
      itemToStringValue={(entry: Entry) => (entry.kind === 'open' ? entry.head : entry.item.label)}
      mode="none"
      inline
      open
      autoHighlight={place === 'first' ? 'always' : false}
      highlightItemOnHover={place === 'first'}
    >
      <label
        data-bar-box=""
        className={
          place === 'first'
            ? 'flex h-11 items-center gap-[9px] border-b border-border px-3.5 max-sm:h-[46px]'
            : 'flex h-10 items-center gap-[9px] border-b border-border px-3 max-sm:h-11 max-sm:border-accent max-sm:bg-surface max-sm:pr-1.5'
        }
      >
        <Icon name="prompt" className="text-accent" />
        <Autocomplete.Input
          ref={input}
          aria-label="Command"
          placeholder={place === 'first' ? FIRST_PLACEHOLDER : PLACEHOLDER}
          autoComplete="off"
          spellCheck={false}
          onKeyDown={onKeyDown}
          onPaste={() => {
            pasting.current = true;
          }}
          onSelect={(event) => setCaret(event.currentTarget.selectionStart ?? 0)}
          className="min-w-0 flex-1 border-0 bg-transparent font-mono text-[13px] text-foreground outline-none placeholder:font-sans placeholder:text-foreground-subtle max-sm:text-sm"
        />
        {place === 'first' ? (
          <kbd data-mod-key="" suppressHydrationWarning className="kbd max-sm:hidden">
            {modKey()}
          </kbd>
        ) : (
          <button
            type="button"
            aria-label="Close the command bar"
            onClick={close}
            className="flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-foreground-muted hover:bg-surface-raised sm:hidden"
          >
            <Icon name="x" />
          </button>
        )}
      </label>
      {place === 'bar' && completion && <Slots slots={completion.slots} />}
      {/* The first box's answer is the first screen's line, above it
          (Start 3's place); the ask takes the rows' place (URL 1, 14). */}
      {asking && <AskPanel ask={state.ask!} link={state.link} foot back={() => input.current?.focus({ preventScroll: true })} />}
      {footer && !asking && <FooterAskPanel ask={footer} back={() => input.current?.focus({ preventScroll: true })} />}
      <div className={place === 'first' ? 'relative' : 'contents'}>
      {block && <LinkBlock block={block} />}
      <Autocomplete.List hidden={asking || footer !== null} inert={block !== null} className={place === 'first' ? `flex flex-col gap-0.5 p-1.5 ${block ? 'invisible max-sm:hidden' : ''}` : 'max-h-[min(55dvh,360px)] overflow-y-auto px-1.5 pt-1 pb-1.5 empty:hidden max-sm:max-h-none max-sm:px-0'}>
        {(group: Group) => (
          <Autocomplete.Group key={group.value} items={group.items}>
            {place === 'bar' && <Autocomplete.GroupLabel className="px-2.5 pt-2 pb-1 text-[11px] text-foreground-subtle max-sm:px-3">{group.value}</Autocomplete.GroupLabel>}
            <Autocomplete.Collection>
              {(entry: Entry) =>
                place === 'first' && entry.kind === 'open' ? (
                  <FirstRow key={entry.id} entry={entry} busy={busy(entry.action)} phone={!state.refused || entry.action === 'pick'} address={isAddress(text)} />
                ) : (
                  <BarRow key={entry.id} entry={entry} typed={completion?.part === 'column' ? typed : ''} onComplete={complete} />
                )
              }
            </Autocomplete.Collection>
          </Autocomplete.Group>
        )}
      </Autocomplete.List>
      </div>
      {place === 'bar' && (
        <>
          {(answer || (completion && text.trim() !== '' && (completion.items.length === 0 || completion.preview.kind === 'command'))) && <Preview completion={completion} answer={answer} onCommands={() => edit('')} />}
          <Keys pairs={keys.pairs} right={keys.right} />
        </>
      )}
    </Autocomplete.Root>
  );
}

/** A command kept whole up to this many characters, cut with "…" past
 *  it: a pasted action may be 10,000 (`LINE_MOST`). */
const KEPT_COMMAND_MOST = 300;

/** An answer's words as one text: the steps that ran, then the reply; a
 *  sentence's heading and its line; `top`'s values a line each. */
function answerWords(answer: NonNullable<FrameState['answer']>): string {
  if (answer.kind === 'sentence' && answer.sentence) return `${answer.sentence.heading}. ${answer.sentence.body}`;
  const steps = answer.kind === 'done' ? answer.steps : [];
  const values = answer.values.map((value) => `${value.value} · ${value.count} · ${value.share}`);
  return [...steps, answer.text, ...values].join('\n');
}

/**
 * The last answer, kept in the page whatever the bar and the panel are
 * doing (`docs/DECISIONS.md`, "Scope", 2026-12-15, "The last answer is
 * kept in the page…"): one element the frame always renders, not drawn
 * (`sr-only`), marked `data-last-answer`, holding the command, its reply,
 * and the view's row count. An agent that reads the page's text reads it
 * after each command (the instructions name it); a screen reader hears
 * each reply here once, the one live region for answers, the bar's own
 * answer holding no role. A question still out is kept as asked, its
 * answer replacing it; an answer to no command (a refusal of the way
 * back's) has none. Replaced by the next answer, cleared when another
 * file opens (the app clears its answer then), and left by a view switch,
 * the row count then the shown view's. A refusal the notice says too is
 * kept here unsaid while it does: a click's (`crate/src/workbench.rs`,
 * `command`), and an address refused by its probe over the open file,
 * named by the notice's number (`Answer.notice`).
 *
 * A reply that lands later (a step's rows counting, a grouping, a question
 * out) is followed: its words still out are here at once, for an agent
 * that reads them, and the region is busy until the reply lands, so a
 * screen reader that honors `aria-busy` says it once, in its last words
 * (`docs/DECISIONS.md`, "Scope", 2026-12-16, "The kept answer follows
 * what it holds…").
 */
export function LastAnswer({ state }: { state: FrameState }) {
  const answer = state.answer;
  const command = answer ? commandOf(answer.ask) : null;
  const view = state.file ? state.views.find((view) => view.current) : undefined;
  const inNotice = answer !== null && ((command?.source === 'click' && state.notice?.text === answer.text) || (answer.notice !== null && state.notice?.id === answer.notice));
  const text = command && (command.text.length > KEPT_COMMAND_MOST ? `${command.text.slice(0, KEPT_COMMAND_MOST)}…` : command.text);
  return (
    <div data-last-answer className="sr-only">
      {answer && text !== null && <p data-command>{text}</p>}
      <p role="status" data-reply aria-busy={answer?.out || undefined} className="whitespace-pre-line">
        {answer && (
          <span key={answer.seq} aria-hidden={inNotice || undefined}>
            {answerWords(answer)}
          </span>
        )}
      </p>
      {answer && view?.rows && <p data-rows>{`In the view "${view.name}": ${view.rows}`}</p>}
    </div>
  );
}

const useBarOpen = (): boolean => useSyncExternalStore(subscribeBar, isBarOpen, () => false);

/**
 * The bar in the top bar, with a file open: a box that opens the bar over
 * the page (a press, or Cmd/Ctrl+K), and at a phone a button whose bar
 * takes the top bar's row. When a file opens from the first screen, the
 * box moves from where the first screen's was (about 200 ms; none under
 * reduced motion).
 */
export function TopBarCommand({ state }: { state: FrameState }) {
  const open = useBarOpen();
  const box = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const from = takeBarFrom();
    const to = box.current?.getBoundingClientRect();
    if (!from || !to || to.width === 0 || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    // The box is centered in the bar: a move of its center and a change of
    // its size, never a scale, so its text isn't stretched.
    const dx = from.left + from.width / 2 - (to.left + to.width / 2);
    const dy = from.top + from.height / 2 - (to.top + to.height / 2);
    box.current!.animate(
      [
        { transform: `translate(${dx}px, ${dy}px)`, width: `${from.width}px`, height: `${from.height}px`, borderRadius: '12px' },
        { transform: 'none', width: `${to.width}px`, height: `${to.height}px`, borderRadius: '8px' },
      ],
      { duration: 200, easing: 'cubic-bezier(0.2, 0, 0, 1)' },
    );
  }, []);

  // Opened: its input takes the keys. A press outside, or focus leaving
  // it, closes it and leaves focus where it went. Focus that a script moves
  // to the canvas's input (a press on the table has closed the bar by then)
  // is a new view's or a closed popup's, landing a frame after the bar
  // opened: the bar takes it back, its line and caret kept. That input is a
  // tab stop too, so a Tab there, or a screen reader's move, closes the bar.
  useEffect(() => {
    if (!open) return;
    panel.current?.querySelector<HTMLInputElement>('[role=combobox]')?.focus();
    const outside = (event: PointerEvent) => {
      if (!panel.current?.contains(event.target as Node)) closeBar('none');
    };
    let tabbing = false;
    const tab = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Tab') return;
      // The focus it moves is moved before the next task.
      tabbing = true;
      setTimeout(() => (tabbing = false));
    };
    const away = (event: FocusEvent) => {
      const to = event.relatedTarget as Node | null;
      if (to && to === canvasKeys() && !tabbing) {
        // A microtask waits for the script that moves the focus to end (GPUI
        // may be mid-frame), so the move is over by then; it runs before a
        // move of the browser's own is.
        const from = event.target as HTMLElement;
        queueMicrotask(() => {
          if (!isBarOpen() || panel.current?.contains(document.activeElement)) return;
          if (from.isConnected && document.activeElement === to) from.focus({ preventScroll: true });
          else closeBar('none');
        });
      } else if (to && !panel.current?.contains(to)) closeBar('none');
    };
    const node = panel.current;
    document.addEventListener('pointerdown', outside, true);
    node?.addEventListener('keydown', tab, true);
    node?.addEventListener('focusout', away);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
      node?.removeEventListener('keydown', tab, true);
      node?.removeEventListener('focusout', away);
    };
  }, [open]);

  return (
    <>
      <button
        ref={box}
        type="button"
        onClick={openBar}
        aria-label={`Open the command bar (${modKey()})`}
        aria-expanded={open}
        className="flex h-[30px] w-[440px] min-w-0 shrink cursor-text items-center gap-2 overflow-hidden rounded-lg border border-border-strong bg-surface-raised pr-2 pl-2.5 text-left max-lg:w-[300px] max-sm:hidden"
      >
        <Icon name="prompt" className="text-accent" />
        <span className="min-w-0 flex-1 truncate text-[13px] text-foreground-subtle">{PLACEHOLDER}</span>
        <Kbd>{modKey()}</Kbd>
      </button>
      <button
        type="button"
        onClick={openBar}
        aria-label="Open the command bar"
        className="flex size-[26px] shrink-0 cursor-pointer items-center justify-center rounded-md text-accent hover:bg-surface-raised sm:hidden"
      >
        <Icon name="prompt" />
      </button>
      {/* An address in the bar, a file open: the ask under the box, naming
          the file the reload closes (URL 4). */}
      {!open && state.ask && state.file && (
        <div
          id="remote-ask"
          className="fixed top-[42px] left-1/2 z-20 w-[460px] max-w-[calc(100vw-16px)] -translate-x-1/2 overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)]"
        >
          <AskPanel ask={state.ask} link={state.link} foot={false} back={focusTable} />
        </div>
      )}
      {open && (
        <div
          ref={panel}
          id="command-bar"
          role="dialog"
          aria-label="Command bar"
          className="fixed top-1.5 left-1/2 z-20 w-[560px] max-w-[calc(100vw-16px)] -translate-x-1/2 overflow-hidden rounded-[10px] border border-border-strong bg-surface shadow-[0_16px_40px_var(--shadow)] max-sm:inset-0 max-sm:top-0 max-sm:w-auto max-sm:max-w-none max-sm:translate-x-0 max-sm:overflow-y-auto max-sm:rounded-none max-sm:border-0"
        >
          <CommandBox place="bar" state={state} />
        </div>
      )}
    </>
  );
}
