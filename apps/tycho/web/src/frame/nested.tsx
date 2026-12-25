/**
 * A nested value read whole, as the Row tab draws it (the design canvas's
 * Nested 1 to 8; `docs/DECISIONS.md`, "Scope", 2026-12-21, "The tree: what is
 * open, its limits, and its copy" and "The tree on the page"): an object's
 * keys and a list's items a line each, a nested one a twist with its count,
 * its whole line the press; a list of numbers as running text over its least
 * and greatest; "Show all" for more lines, more numbers, or a long text's
 * rest, "Show less" in its place after; "Collapse all" at the field's head
 * while a level inside is open. Every count and every press's words are the crate's
 * (`crate/src/nested/tree.rs`); a level's lines are asked of it as its twist
 * opens, so nothing past what is drawn is on the page.
 *
 * Lists of buttons with their state, not a tree's roles; every key and value
 * a text node, so the browser's find and select-all reach them.
 */

import { memo, type ReactNode } from 'react';
import { nestedLevel } from './core.ts';
import { Icon } from './icons.tsx';
import type { NestedLevel, NestedShown, NestedStep, NestedText, NestedValues, RowValues } from './state.ts';

/** A level as it's drawn. */
export type DrawnLevel = NestedLevel & { first?: NestedLevel };

/** The Row tab's row as it's drawn. */
export interface DrawnRow {
  values: RowValues;
  /** Its nested values; null while they're read ("Reading…"). */
  nested: NestedValues | null;
  /** Each level drawn or once opened, a value's own at no steps, with the
   *  lines a press added (`levelKey`) and, for "Show less", the level as it
   *  was before the first (`first`). */
  levels: ReadonlyMap<string, DrawnLevel>;
  /** Each long text shown past its start. */
  texts: ReadonlyMap<string, NestedText>;
  /** The columns whose trees landed late, in the line that said
   *  "Reading…": closed there, so nothing moves. */
  shut: ReadonlySet<number>;
  /** The row's press ("Read about 22 MB", "Try again") is out. */
  asking: boolean;
}

/** Where a level or a text is: its column, and the steps to it. */
export const levelKey = (column: number, path: NestedStep[]): string => `${column}:${JSON.stringify(path)}`;

/** What the visitor opened and closed, by `levelKey`: kept from row to row
 *  until the view or the file changes. */
let twists: { of: string; open: Map<string, boolean> } = { of: '', open: new Map() };
export function twistsOf(view: string): Map<string, boolean> {
  if (twists.of !== view) twists = { of: view, open: new Map() };
  return twists.open;
}

/** The levels the visitor left open inside `level`, read into `into`, so
 *  they're drawn with it; one the row has (`held`) isn't read again, and
 *  keeps the lines a press added. */
export async function openInside(row: { rows: string; row: number }, column: number, path: NestedStep[], level: NestedLevel, open: Map<string, boolean>, into: Map<string, DrawnLevel>, held?: ReadonlyMap<string, DrawnLevel>): Promise<void> {
  if (open.size === 0) return;
  await Promise.all(
    level.lines.map(async (line) => {
      if (line.value.kind !== 'closed') return;
      const at = [...path, line.step];
      const key = levelKey(column, at);
      if (!open.get(key) || into.has(key)) return;
      const next = held?.get(key) ?? (await nestedLevel(row.rows, row.row, column, at, 0));
      if (!next) return;
      into.set(key, next);
      await openInside(row, column, at, next, open, into, held);
    }),
  );
}

/** Column `column`'s own level, and whether it's drawn open. */
export function ownLevel(drawn: DrawnRow, column: number, open: Map<string, boolean>): { level: DrawnLevel; open: boolean } | null {
  const key = levelKey(column, []);
  const level = drawn.levels.get(key);
  return level ? { level, open: !drawn.shut.has(column) && (open.get(key) ?? level.opens) } : null;
}

/** What a press in a tree does (`rowview.tsx`): `from` is what holds the
 *  lines or the text the press adds to. */
export interface TreePresses {
  twist: (column: number, path: NestedStep[], open: boolean) => void;
  more: (column: number, path: NestedStep[], from: HTMLElement | null) => void;
  text: (column: number, path: NestedStep[], from: HTMLElement | null) => void;
  /** The lines, the numbers, or the text a press added, taken back. */
  less: (column: number, path: NestedStep[]) => void;
  /** Every level open inside the value shut, its own left open. */
  collapse: (column: number) => void;
}

/** "Show less", where "Show all" was, at the foot of what it added: held in
 *  view while any of it is, so a long value is never scrolled through to
 *  shut it. */
export function ShowLess({ left = 0, onPress }: { left?: number; onPress: (button: HTMLElement) => void }) {
  return (
    <button type="button" data-show-less style={{ marginLeft: left }} onClick={(event) => onPress(event.currentTarget)} className={`sticky bottom-1 mt-0.5 flex h-[22px] w-max cursor-pointer items-center gap-1 self-start rounded-md border border-border-strong bg-surface-raised px-1.5 text-xs whitespace-nowrap text-accent select-none hover:bg-surface-active ${FOCUS}`}>
      <Icon name="chevd" size={11} className="rotate-180" />
      <span>Show less</span>
    </button>
  );
}

/** A line of a tree: 14 px a level, a twist's place at its start. */
const LINE = 'flex min-h-5 w-full items-baseline gap-2';
const MONO = 'font-mono text-[12px] leading-[18px]';
const COUNT = 'text-[11.5px] leading-[18px] text-foreground-subtle';
const indent = (depth: number): { paddingLeft: number } => ({ paddingLeft: depth * 14 });
const FOCUS = 'rounded-[3px] outline-none focus-visible:shadow-[0_0_0_1px_var(--accent)]';

function Twist({ open }: { open: boolean }) {
  return (
    <span className="flex w-2.5 shrink-0 self-center text-foreground-subtle">
      <Icon name={open ? 'chevd' : 'chevr'} size={10} />
    </span>
  );
}

/** "Show all 768", "Show all 1,012 characters". */
function More({ words, left, onPress }: { words: string; left: number; onPress: (button: HTMLElement) => void }) {
  return (
    <button type="button" data-nested-more style={{ marginLeft: left }} onClick={(event) => onPress(event.currentTarget)} className={`mt-0.5 flex h-[22px] cursor-pointer items-center gap-1 text-xs whitespace-nowrap text-accent select-none ${FOCUS}`}>
      <Icon name="chevd" size={11} />
      <span>{words}</span>
    </button>
  );
}

/** A line's value where it has no level to open. */
function Leaf({ value, text }: { value: Exclude<NestedShown, { kind: 'closed' }>; text: NestedText | undefined }): ReactNode {
  if (value.kind === 'null') return <span className="text-[11px] leading-[18px] tracking-[0.04em] text-foreground-subtle">NULL</span>;
  if (value.kind === 'empty') return <span className={COUNT}>{value.counted}</span>;
  const quote = value.quoted ? '"' : '';
  // The closing quote is where the text ends.
  const ends = text ? !text.line : value.more === null;
  return (
    <span data-nested-value className={`min-w-0 flex-1 whitespace-pre-wrap text-foreground outline-none [overflow-wrap:anywhere] ${MONO}`}>
      {quote}
      {text ? text.text : value.text}
      {ends ? quote : ''}
    </span>
  );
}

interface LevelProps {
  drawn: DrawnRow;
  open: Map<string, boolean>;
  presses: TreePresses;
  column: number;
  path: NestedStep[];
  level: DrawnLevel;
  depth: number;
  label?: string;
}

/** A list of numbers: running text, its least and greatest under it. */
function Numbers({ presses, column, path, level, depth, label }: LevelProps) {
  const left = depth === 0 ? 0 : depth * 14 + 18;
  return (
    <div role="group" aria-label={label} style={{ paddingLeft: left }}>
      <div data-nested-numbers className={`text-foreground outline-none [overflow-wrap:anywhere] ${MONO}`}>
        {level.lines.map((line) => (line.value.kind === 'leaf' ? line.value.text : 'NULL')).join(', ')}
        {level.more && ', …'}
      </div>
      {level.ends && (
        <div data-nested-ends className="flex flex-wrap justify-between gap-x-2 text-[11px] leading-4 text-foreground-subtle tabular-nums">
          <span>least {level.ends[0]}</span>
          <span>greatest {level.ends[1]}</span>
        </div>
      )}
      {level.more && <More words={level.more} left={0} onPress={(button) => presses.more(column, path, button.parentElement!.querySelector('[data-nested-numbers]'))} />}
      {level.first && <ShowLess onPress={() => presses.less(column, path)} />}
    </div>
  );
}

function Level(props: LevelProps) {
  const { drawn, open, presses, column, path, level, depth, label } = props;
  if (level.what === 'numbers') return <Numbers {...props} />;
  return (
    <>
      {/* The role is said: Safari drops an unmarked list's. */}
      <ul role="list" aria-label={label} className="m-0 list-none p-0">
        {level.lines.map((line) => {
          const at = [...path, line.step];
          const key = levelKey(column, at);
          // An empty key is there to be read.
          const name = <span className={`max-w-[45%] shrink-0 text-foreground-muted [overflow-wrap:anywhere] ${MONO}`}>{line.key === null ? line.at : line.key || '""'}</span>;
          const { value } = line;
          if (value.kind === 'closed') {
            const inner = open.get(key) ? drawn.levels.get(key) : undefined;
            return (
              <li key={line.at} className="outline-none">
                <button type="button" data-twist aria-expanded={!!inner} style={indent(depth)} onClick={() => presses.twist(column, at, !inner)} className={`${LINE} cursor-pointer text-left select-text ${FOCUS}`}>
                  <Twist open={!!inner} />
                  {name} <span className={COUNT}>{value.counted}</span>
                </button>
                {inner && <Level {...props} path={at} level={inner} depth={depth + 1} label={undefined} />}
              </li>
            );
          }
          const text = drawn.texts.get(key);
          return (
            <li key={line.at} className="outline-none">
              <div style={indent(depth)} className={LINE}>
                <span className="w-2.5 shrink-0" />
                {name} <Leaf value={value} text={text} />
              </div>
              {value.kind === 'leaf' && value.more && !text && <More words={value.more} left={depth * 14 + 18} onPress={(button) => presses.text(column, at, button.parentElement!.querySelector('[data-nested-value]'))} />}
              {text && <ShowLess left={depth * 14 + 18} onPress={() => presses.less(column, at)} />}
              {text?.line && (
                <div style={{ paddingLeft: depth * 14 + 18 }} className="text-[11px] leading-4 text-foreground-subtle select-none">
                  {text.line}
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {level.more && <More words={level.more} left={depth * 14 + 18} onPress={(button) => presses.more(column, path, button.previousElementSibling as HTMLElement | null)} />}
      {level.first && <ShowLess left={depth * 14 + 18} onPress={() => presses.less(column, path)} />}
    </>
  );
}

/** Column `column`'s tree: its own level open, or closed as one line, the
 *  height "Reading…" had. Drawn again only as the row's trees change, never
 *  with every frame the app publishes: a level may be thousands of lines. */
export const Tree = memo(function Tree({ drawn, view, column, name, presses }: { drawn: DrawnRow; view: string; column: number; name: string; presses: TreePresses }) {
  const open = twistsOf(view);
  const own = ownLevel(drawn, column, open);
  if (!own) return null;
  const { level } = own;
  if (level.lines.length === 0) return <div className={`min-h-5 ${COUNT}`}>{level.counted}</div>;
  if (!own.open) {
    return (
      <button type="button" data-twist="own" aria-expanded={false} aria-label={`${name}, ${level.counted}`} onClick={() => presses.twist(column, [], true)} className={`${LINE} cursor-pointer text-left select-text ${FOCUS}`}>
        <Twist open={false} />
        <span className={COUNT}>{level.counted}</span>
      </button>
    );
  }
  return <Level drawn={drawn} open={open} presses={presses} column={column} path={[]} level={level} depth={0} label={name} />;
});

/** The count at the end of a field's head while its tree is open, which
 *  closes it. */
export function OwnCount({ drawn, view, column, name, presses }: { drawn: DrawnRow; view: string; column: number; name: string; presses: TreePresses }) {
  const open = twistsOf(view);
  const own = ownLevel(drawn, column, open);
  if (!own?.open || own.level.lines.length === 0) return null;
  return (
    <>
    {opensInside(drawn, column, [], own.level, open) && (
      <button type="button" data-collapse-all aria-label={`Collapse all of ${name}`} onClick={() => presses.collapse(column)} className={`shrink-0 cursor-pointer text-[10.5px] whitespace-nowrap text-accent select-none hover:underline ${FOCUS}`}>
        Collapse all
      </button>
    )}
    <button type="button" data-twist="own" aria-expanded aria-label={`${name}, ${own.level.counted}`} title="Close" onClick={() => presses.twist(column, [], false)} className={`min-w-0 cursor-pointer truncate text-[10.5px] text-foreground-subtle select-none hover:text-foreground ${FOCUS}`}>
      {own.level.counted}
    </button>
    </>
  );
}

/** Whether a level is drawn open inside `level`. */
const opensInside = (drawn: DrawnRow, column: number, path: NestedStep[], level: NestedLevel, open: Map<string, boolean>): boolean =>
  level.lines.some((line) => {
    const key = levelKey(column, [...path, line.step]);
    return line.value.kind === 'closed' && !!open.get(key) && drawn.levels.has(key);
  });

/** A nested field's one line while its value is read. */
export function Reading() {
  return (
    <div data-nested-reading className={`min-h-5 select-none ${COUNT}`}>
      Reading&hellip;
    </div>
  );
}
