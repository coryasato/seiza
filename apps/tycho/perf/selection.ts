// The selection's summary and the table's density through the page, in
// Chromium, Firefox, and WebKit, driven as a visitor drives them (presses
// and Shift-presses on the canvas, a drag, a header, Cmd/Ctrl+A, the
// command bar, the density menu), each readout read from the status bar
// (`[data-readout]`: its head's whole text, each `[data-figure]`'s value and
// exact tooltip) and the live region (`[data-readout-said]`), against
// figures written here by hand, as `data/summary-check.ts` writes them
// (each view's rows numbered in its order by a `WHERE` and a window, a
// grouping as a `GROUP BY`, sharing none of the crate's SQL), sent through
// `?bench`'s bridge to the page's own DuckDB over the file it opened (its
// relation read from the app's own grouping, then undone, as
// `perf/summary.ts` reads it). Counts and exact sums compare exactly; a
// double within what its text rounds (or 1e-9 of its tooltip's exact
// value); a time by its date.
//
// At 1440×900, in the sample, `mass_kg`, `launch_date`, and
// `days_in_orbit` pinned to the left:
// 1. One cell: "Selected: row 3, satcat_no", no figures.
// 2. A range of numbers with nulls (Sum, Avg, Min, Max; "N nulls"); of
//    text (the count alone); of dates (Earliest, Latest); a block across
//    unlike columns ("· N numbers"); a whole column; every cell.
// 3. A drag down and back: the figures the last range's.
// 4. Under a sort (`sort mass_kg asc`) and a filter (`filter object_type =
//    Payload`): a block, and the filter's whole column.
//    And "Show all rows" (`duplicates end_date`, NULL's rows among them): a
//    block and a whole column, then a block under a filter typed there,
//    each read by the view's index, its condition in none of the summary's
//    queries.
// 5. A grouped view (`group owner sum(mass_kg)`) and a pivoted one (`group
//    orbit across object_type sum(mass_kg)`): a whole column each.
// Density:
// 6. Compact from the menu: 22 px rows, its text 12/14 of Comfortable's
//    (the layout's advances), the top row and the selection kept, focus on
//    the table; every open view at 22 px.
// 7. At a 500 px window no readout and Comfortable rows; at 1440 again
//    Compact.
// 8. A 1 GB CSV opened next (`drop/asteroids-x6.csv`, gitignored: `just
//    tycho drop-files x6.csv`; `--csv` names another, which must load for
//    several seconds: the 178 MB fixture is done before Firefox's presses):
//    Compact; while it
//    loads a block's count and its wait, a whole column's count growing
//    with the live region unchanged; once loaded, its figures against
//    the hand's; and "Show all rows" of its `duplicates pdes`, which are
//    every row, a block read by the index, and a whole column, past the
//    rows that takes, by the condition.
// 9. A reload: Compact still, the density a kept setting.
// No console errors, in each browser.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/selection.ts [url] [--only chromium,firefox,webkit] [--csv <path>]

import { existsSync } from "node:fs";
import { basename, join } from "node:path";
import {
  chromium,
  firefox,
  webkit,
  type BrowserType,
  type Page,
} from "@playwright/test";
import { waitMark } from "../../../shared-web/perf/harness.ts";
import { panel } from './panels.ts';

const url = new URL(
  process.argv.find((arg) => /^https?:/.test(arg)) ?? "http://localhost:5173/",
);
url.searchParams.set("bench", "");
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const TIMEOUT = 120_000;
const STEP = 30_000;
const MOD = "ControlOrMeta";
const CSV =
  flag("csv") ?? join(import.meta.dirname, "../data/drop/asteroids-x6.csv");
const ROW = "__seiza_row";
/** Pointer moves a drag is made of: a drag needs more than one to start. */
const DRAG_MOVES = 8;
const COMFORTABLE = 30;
const COMPACT = 22;

interface LayoutColumn {
  name: string;
  x: number;
  width: number;
  hidden: boolean;
  icon?: { x: number; width: number } | null;
}
interface Layout {
  left: number;
  top: number;
  rowHeight: number;
  columns: LayoutColumn[];
  advances?: [string, number][];
}
interface Selection {
  kind: "cells" | "rows" | "columns";
  anchor: [number, number];
  head: [number, number];
}
interface Table {
  rows: number;
  top: number;
  first: number;
  selection: Selection | null;
}
interface Figure {
  name: string;
  text: string;
  exact: string | null;
}
interface Drawn {
  lead: string;
  figures: Figure[];
  ring: boolean;
  said: string;
  shown: boolean;
}
type Bridge = {
  query(
    sql: string,
    id: number,
    options?: { background?: boolean },
  ): Promise<Uint8Array>;
};
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __selectionLog?: string[];
  __summaries?: string[];
  __tychoTable?: Table;
  __tychoTableLayout?: Layout;
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: {
    views: { id: number; current: boolean; error?: boolean }[];
    tasks: unknown[];
  };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
};

// ------------------------------------------------------------ the page

/** The app's `CREATE`s into `__selectionLog` (an init script, in place
 *  before the app), for the relation a grouping reads, and what its
 *  summaries send into `__summaries`. */
function logCreates(): void {
  const g = globalThis as unknown as {
    __tychoBridge?: Bridge;
    __selectionLog: string[];
    __summaries: string[];
  };
  g.__selectionLog = [];
  g.__summaries = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, "__tychoBridge", {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (args[1] < 900_000 && /^CREATE TABLE tycho_view\./.test(args[0]))
          g.__selectionLog.push(args[0]);
        // A summary names each column by its place (`p0`, …).
        if (args[1] < 900_000 && /^SELECT count\(\*\) AS n, .* AS p0\b/.test(args[0]))
          g.__summaries.push(args[0]);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

const table = (page: Page) =>
  page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
/** The layout, its `left` and `top` moved from the canvas's pixels to the page's. */
const layout = (page: Page): Promise<Layout> =>
  page.evaluate(() => {
    const probe = (globalThis as CheckGlobal).__tychoTableLayout!;
    const canvas = document
      .querySelector("#table-slot canvas")!
      .getBoundingClientRect();
    return {
      ...probe,
      left: probe.left + canvas.left,
      top: probe.top + canvas.top,
    };
  });
const frames = (page: Page) =>
  page.evaluate(
    () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve)),
      ),
  );

/** `get(page)` once `test` holds of it, or as it is after the timeout. */
async function until<T>(
  page: Page,
  get: (page: Page) => Promise<T>,
  test: (value: T) => boolean,
  timeout = STEP,
): Promise<T> {
  const end = Date.now() + timeout;
  let value = await get(page);
  while (!test(value) && Date.now() < end) {
    // wait: poll
    await page.waitForTimeout(50);
    value = await get(page);
  }
  return value;
}

/** A column's places in the page: its header's middle and row `row`'s
 *  cell (from the top drawn), read in the frame it's pressed. */
async function at(page: Page, name: string, row: number | "header") {
  const l = await layout(page);
  const t = await table(page);
  const c = l.columns.find((c) => c.name === name && !c.hidden);
  if (!c)
    throw new Error(
      `no shown column ${name} (${l.columns.map((c) => c.name).join(", ")})`,
    );
  const top = Math.floor(t?.top ?? 0);
  const y =
    row === "header"
      ? l.top - l.rowHeight / 2
      : l.top + l.rowHeight * (row - top + 0.5);
  // A header's middle, past its icon (which opens its menu), as table.ts presses one.
  const x =
    row === "header"
      ? l.left + c.x + c.width / 2 + (c.icon ? 10 : 0)
      : l.left + c.x + Math.min(30, c.width / 2);
  return { x, y };
}
/** Waits until `(x, y)` is the canvas (`.claude/rules/perf-harness.md`). */
async function overCanvas(page: Page, x: number, y: number): Promise<void> {
  const over = await page
    .waitForFunction(
      ([x, y]) => document.elementFromPoint(x!, y!)?.tagName === "CANVAS",
      [x, y],
      { timeout: STEP },
    )
    .catch(() => null);
  if (!over) {
    const there = await page.evaluate(
      ([x, y]) =>
        `${document.elementFromPoint(x!, y!)?.outerHTML.slice(0, 120) ?? "nothing"}; open: ${[...document.querySelectorAll("[role=menu], [role=dialog], [data-open]")].map((e) => (e.textContent ?? "").slice(0, 120)).join(" | ")}`,
      [x, y],
    );
    throw new Error(
      `(${Math.round(x)}, ${Math.round(y)}) never the canvas: ${there}`,
    );
  }
}
/** The pointer moved to `at`, two frames (WebKit presses only what's
 *  hovered), then pressed; past the double press's 400 ms. */
async function press(
  page: Page,
  where: { x: number; y: number },
  shift = false,
): Promise<void> {
  await overCanvas(page, where.x, where.y);
  await page.mouse.move(where.x, where.y);
  await frames(page);
  if (shift) await page.keyboard.down("Shift");
  await page.mouse.click(where.x, where.y);
  if (shift) await page.keyboard.up("Shift");
  // wait: fixed, past the double press's 400 ms
  await page.waitForTimeout(450);
}
/** `file` dropped on the canvas, as a visitor drops one over an open file. */
async function dropFile(page: Page, file: string): Promise<void> {
  const input = await page.evaluateHandle(() => {
    const input = document.createElement("input");
    input.type = "file";
    input.hidden = true;
    document.body.append(input);
    return input;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    for (const type of ["dragenter", "dragover", "drop"]) {
      document
        .querySelector("canvas")!
        .dispatchEvent(
          new DragEvent(type, {
            dataTransfer: transfer,
            bubbles: true,
            cancelable: true,
            clientX: 720,
            clientY: 450,
          }),
        );
    }
    (input as HTMLInputElement).remove();
  }, input);
}
/** Column `name` selected whole by its header, pressed again (up to
 *  three times) until the table says so: a press WebKit drops otherwise
 *  leaves the last range, read as if it were the column. */
async function selectColumn(page: Page, name: string): Promise<void> {
  for (let tries = 0; tries < 3; tries++) {
    await press(page, await at(page, name, "header"));
    const place = (await layout(page)).columns.findIndex(
      (c) => c.name === name,
    );
    const t = await until(
      page,
      table,
      (t) =>
        t?.selection?.kind === "columns" &&
        t.selection.anchor[1] === place &&
        t.selection.head[1] === place,
      1500,
    );
    if (t?.selection?.kind === "columns" && t.selection.anchor[1] === place)
      return;
  }
  throw new Error(
    `${name}'s header pressed three times, and the table's selection is ${JSON.stringify((await table(page))?.selection)}`,
  );
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page
      .waitForSelector("#command-bar [role=combobox]", { timeout: 2000 })
      .catch(() => null);
    if (bar) break;
    if (tries === 5)
      throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(200);
  if (await page.$("#command-bar [role=combobox]"))
    await page.keyboard.press("Escape");
}
const busy = () => {
  const g = globalThis as CheckGlobal;
  if (g.__tychoViews!.views.find((view) => view.current)?.error) return false;
  const count = document.querySelector("[data-count]")?.textContent ?? "";
  return (
    g.__tychoViews!.tasks.length > 0 ||
    /Counting|Filtering|Reading/.test(count) ||
    /Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? "")
  );
};
async function idle(page: Page): Promise<void> {
  // wait: to convert (the step's work begun: a task queued or a status)
  await page.waitForTimeout(500);
  await page.waitForFunction(new Function(`return !(${busy.toString()})()`) as () => boolean, null, {
    timeout: TIMEOUT,
    polling: 100,
  });
  // wait: to convert (the table drawn with the settled view)
  await page.waitForTimeout(1000);
}

/** The readout as drawn: the head's whole text (its tooltip), each figure,
 *  the ring, and what the live region says. */
const drawn = (page: Page): Promise<Drawn | null> =>
  page.evaluate(() => {
    const said =
      document.querySelector("[data-readout-said]")?.textContent ?? "";
    const readout = document.querySelector(
      "[data-readout]",
    ) as HTMLElement | null;
    if (!readout) return null;
    return {
      lead:
        readout.querySelector("[data-readout-head]")?.getAttribute("title") ??
        "",
      figures: [...readout.querySelectorAll<HTMLElement>("[data-figure]")].map(
        (figure) => ({
          name: figure.dataset.figure!,
          text: figure.lastElementChild?.textContent ?? "",
          exact: figure.getAttribute("title"),
        }),
      ),
      ring: !!readout.querySelector("svg.animate-spin"),
      said,
      shown: readout.getClientRects().length > 0,
    };
  });
/** The readout once it has held still for 700 ms (past the settle's 150 ms
 *  and the ring's 0.4 s) and `test` holds of it; fails in its own words. */
async function settled(
  page: Page,
  what: string,
  test: (d: Drawn) => boolean = () => true,
): Promise<Drawn> {
  const end = Date.now() + TIMEOUT;
  let last = "";
  let since = Date.now();
  for (;;) {
    const d = await drawn(page);
    const text = JSON.stringify(d);
    if (text !== last) {
      last = text;
      since = Date.now();
    } else if (
      d &&
      !/reading…/.test(d.lead) &&
      Date.now() - since >= 700 &&
      test(d)
    )
      return d;
    if (Date.now() > end) {
      const bar = await page.evaluate(
        () =>
          `${document.querySelector("footer")?.textContent ?? "no footer"}; the workbench says ${JSON.stringify((globalThis as CheckGlobal).__tychoWorkbench?.status ?? null)}`,
      );
      throw new Error(
        `${what}: the readout never settled (${text}; the bar: ${bar})`,
      );
    }
    // wait: poll
    await page.waitForTimeout(100);
  }
}

// ------------------------------------------------------------ by hand

let nextId = 980_000;
/** The one value `sql` selects, as text (NULL as ''), read out of an
 *  `error()` DuckDB raises with it (nothing here decodes Arrow). */
async function read(page: Page, sql: string): Promise<string> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal)
        .__tychoBridge!.query(sql as string, id as number, { background: true })
        .then(
          () => "it answered",
          (error: unknown) =>
            error instanceof Error ? error.message : String(error),
        ),
    [
      `SELECT error('hand-read:' || coalesce((${sql})::VARCHAR, '') || ':hand-end')`,
      nextId++,
    ] as const,
  );
  const value = message.match(/hand-read:([\s\S]*?):hand-end/)?.[1];
  if (value === undefined)
    throw new Error(`couldn't read by hand: ${message.slice(0, 300)}`);
  return value;
}
/** Several values in one read: `exprs` over `from`, each as text. */
async function values(
  page: Page,
  exprs: string[],
  from: string,
): Promise<(string | null)[]> {
  const joined = exprs
    .map((expr) => `coalesce(CAST((${expr}) AS VARCHAR), chr(29))`)
    .join(` || chr(31) || `);
  const text = await read(page, `SELECT ${joined} FROM ${from}`);
  return text
    .split("\u001f")
    .map((value) => (value === "\u001d" ? null : value));
}

const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;
const isExact = (type: string) =>
  /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|DECIMAL)/.test(
    type,
  );
const isNumber = (type: string) =>
  isExact(type) || /^(DOUBLE|FLOAT|UHUGEINT)$/.test(type);
const isTime = (type: string) => /^(DATE|TIMESTAMP)/.test(type);
const scaleOf = (type: string) =>
  Number(type.match(/^DECIMAL\(\d+,\s*(\d+)\)/)?.[1] ?? 0);

interface Column {
  name: string;
  type: string;
}
async function described(page: Page, sql: string): Promise<Column[]> {
  const text = await read(
    page,
    `SELECT string_agg(column_name || chr(31) || column_type, chr(30)) FROM (DESCRIBE ${sql})`,
  );
  return text.split("\u001e").map((pair) => {
    const [name, type] = pair.split("\u001f");
    return { name: name!, type: type! };
  });
}

interface Hand {
  rows: number;
  cells: number;
  nulls: number;
  nonfinite: number;
  numbers: number;
  /** A column in the range isn't a number's. */
  mixed: boolean;
  kind: "numbers" | "times" | "count";
  exact?: boolean;
  sum?: string | null;
  avg?: number;
  min?: number;
  max?: number;
  earliest?: string;
  latest?: string;
}
/** An exact sum's text at `scale` decimals, as a scaled integer. */
const scaled = (text: string, scale: number): bigint => {
  const [whole, fraction = ""] = text.split(".");
  return BigInt(
    `${whole}${fraction.padEnd(scale, "0").slice(0, scale)}`.replace(
      /^(-?)0+(?=\d)/,
      "$1",
    ),
  );
};
const unscaled = (value: bigint, scale: number): string => {
  if (!scale) return String(value);
  const sign = value < 0n ? "-" : "";
  const digits = String(value < 0n ? -value : value).padStart(scale + 1, "0");
  return `${sign}${digits.slice(0, -scale)}.${digits.slice(-scale)}`;
};

/** The figures over a range (the union of `ranges`, each a relation of
 *  the range's rows) of `columns`, as `summary-check`'s `byHand` writes
 *  them, read part by part and added up here. A CSV's range is one part:
 *  the app's own union of its chunk tables. */
async function byHand(
  page: Page,
  ranges: string[],
  columns: Column[],
): Promise<Hand> {
  const exprs = ["count(*)"];
  for (const { name, type } of columns) {
    const c = quote(name);
    exprs.push(`count(${c})`);
    if (isNumber(type) || isTime(type))
      exprs.push(
        `count(${c}) FILTER (isfinite(CAST(${c} AS ${isTime(type) ? "TIMESTAMP" : "DOUBLE"})))`,
      );
  }
  const totals = exprs.map(() => 0);
  for (const range of ranges)
    (await values(page, exprs, `(${range})`)).forEach(
      (value, i) => (totals[i]! += Number(value)),
    );
  const counts = [...totals];
  const n = counts.shift()!;
  let nulls = 0;
  let nonfinite = 0;
  let numbers = 0;
  let times = 0;
  const numeric: Column[] = [];
  for (const column of columns) {
    const present = counts.shift()!;
    nulls += n - present;
    if (isNumber(column.type) || isTime(column.type)) {
      const finite = counts.shift()!;
      nonfinite += present - finite;
      if (isNumber(column.type)) {
        numbers += finite;
        if (finite > 0) numeric.push(column);
      } else times += finite;
    }
  }
  const hand: Hand = {
    rows: n,
    cells: n * columns.length,
    nulls,
    nonfinite,
    numbers,
    mixed: columns.some((c) => !isNumber(c.type)),
    kind: numbers ? "numbers" : times ? "times" : "count",
  };
  if (hand.kind === "numbers") {
    const exact = numeric.every((column) => isExact(column.type));
    const scale = Math.max(0, ...numeric.map((column) => scaleOf(column.type)));
    const as = exact ? `DECIMAL(38, ${scale})` : "DOUBLE";
    let exactSum = 0n;
    let doubleSum = 0;
    let finite = 0;
    let min = Infinity;
    let max = -Infinity;
    for (const range of ranges) {
      const union = numeric
        .map(
          ({ name }) =>
            `SELECT CAST(${quote(name)} AS ${as}) AS v, CAST(${quote(name)} AS DOUBLE) AS d FROM (${range}) WHERE isfinite(CAST(${quote(name)} AS DOUBLE))`,
        )
        .join(" UNION ALL ");
      const [sum, count, min_, max_] = await values(
        page,
        ["sum(v)", "count(d)", "min(d)", "max(d)"],
        `(${union})`,
      );
      if (!Number(count)) continue;
      if (exact) exactSum += scaled(sum!, scale);
      else doubleSum += Number(sum);
      finite += Number(count);
      min = Math.min(min, Number(min_));
      max = Math.max(max, Number(max_));
    }
    const sum = exact ? unscaled(exactSum, scale) : String(doubleSum);
    Object.assign(hand, { exact, sum, avg: Number(sum) / finite, min, max });
  } else if (hand.kind === "times") {
    const found: string[] = [];
    for (const range of ranges) {
      const union = columns
        .filter((column) => isTime(column.type))
        .map(
          ({ name }) =>
            `SELECT CAST(${quote(name)} AS TIMESTAMP) AS t FROM (${range}) WHERE isfinite(CAST(${quote(name)} AS TIMESTAMP))`,
        )
        .join(" UNION ALL ");
      found.push(
        ...((
          await values(
            page,
            ["strftime(min(t), '%Y-%m-%d')", "strftime(max(t), '%Y-%m-%d')"],
            `(${union})`,
          )
        ).filter(Boolean) as string[]),
      );
    }
    found.sort();
    Object.assign(hand, { earliest: found[0], latest: found.at(-1) });
  }
  return hand;
}

/** The file's rows, every one numbered `ROW` in the file's order, read
 *  from the relation the app's own grouping reads (`group`, then `undo`). */
async function fileRows(page: Page, key: string): Promise<string> {
  const before = await page.evaluate(
    () => (globalThis as CheckGlobal).__selectionLog!.length,
  );
  await command(page, `group ${key}`);
  await idle(page);
  const grouping = (
    await page.evaluate(() => (globalThis as CheckGlobal).__selectionLog!)
  )
    .slice(before)
    .findLast((sql) => /GROUP BY/.test(sql));
  const from = grouping?.match(
    /, true AS k FROM ([\s\S]+?)\)\) GROUP BY ALL/,
  )?.[1];
  if (!from)
    throw new Error(
      `couldn't read the grouping's relation from the app's CREATE: ${grouping?.slice(0, 300)}`,
    );
  await command(page, "undo");
  await idle(page);
  const parquet = from.match(/^read_parquet\(('[^']+')\)$/);
  if (parquet)
    return `SELECT file_row_number AS ${ROW}, * EXCLUDE (file_row_number) FROM read_parquet(${parquet[1]}, file_row_number = true)`;
  // A CSV's chunk tables, each part already numbered `ROW`.
  return from.replace(/^\(([\s\S]*)\)$/, "$1");
}

/** A view of the file's rows as the hand numbers them: `where` its filter,
 *  `order` its sort (then the file's order). */
const viewOf = (whole: string, where: string | null, order: string | null) =>
  `SELECT * FROM (SELECT *, row_number() OVER (ORDER BY ${order ? `${order}, ` : ""}${ROW}) - 1 AS __hand_at FROM (${whole})${where ? ` WHERE ${where}` : ""})`;

// ------------------------------------------------------------ the readout against the hand

const said = (n: number) => n.toLocaleString("en-US");
const plain = (text: string) =>
  text.includes(".") ? text.replace(/0+$/, "").replace(/\.$/, "") : text;
/** `text` (or its exact tooltip) is `want`, within what its text rounds. */
function near(figure: Figure, want: number): boolean {
  if (figure.exact)
    return (
      Math.abs(Number(figure.exact) - want) <=
      1e-9 * Math.max(1, Math.abs(want))
    );
  const text = figure.text.replaceAll("−", "-").replace(/[^0-9eE.+-]/g, "");
  const [mantissa, exponent] = text.split(/[eE]/);
  const decimals = mantissa!.split(".")[1]?.length ?? 0;
  const unit = 10 ** (Number(exponent ?? 0) - decimals);
  return (
    Math.abs(Number(text) - want) <=
    unit / 2 + 1e-9 * Math.max(1, Math.abs(want))
  );
}

/** What's wrong between the readout and the hand's figures for the range
 *  whose head should read `head`. */
function compare(d: Drawn, head: string, hand: Hand): string[] {
  const wrong: string[] = [];
  const parts = d.lead.split(" · ");
  if (!d.lead.startsWith(head))
    wrong.push(`head "${d.lead}", by hand "${head}"`);
  const counted = (word: RegExp) => {
    const part = parts.find((part) => word.test(part));
    return part ? Number(part.replace(/[^0-9]/g, "")) : 0;
  };
  const numbersWant = hand.mixed && hand.kind === "numbers" ? hand.numbers : 0;
  if (counted(/^[\d,]+ numbers?$/) !== numbersWant)
    wrong.push(`numbers: "${d.lead}", by hand ${numbersWant}`);
  if (counted(/^[\d,]+ nulls?$/) !== hand.nulls)
    wrong.push(`nulls: "${d.lead}", by hand ${hand.nulls}`);
  if (counted(/^[\d,]+ infinite or NaN$/) !== hand.nonfinite)
    wrong.push(`infinite or NaN: "${d.lead}", by hand ${hand.nonfinite}`);
  const names = d.figures.map((f) => f.name).join(",");
  const figure = (name: string) => d.figures.find((f) => f.name === name)!;
  if (hand.kind === "numbers") {
    if (names !== "Sum,Avg,Min,Max")
      wrong.push(`figures ${names}, by hand Sum,Avg,Min,Max`);
    else {
      const sum = figure("Sum");
      if (
        hand.exact
          ? plain(sum.text.replaceAll("−", "-").replace(/[^0-9.-]/g, "")) !==
            plain(hand.sum ?? "")
          : !near(sum, Number(hand.sum))
      )
        wrong.push(
          `Sum ${sum.text} (${sum.exact ?? "no tooltip"}), by hand ${hand.sum}`,
        );
      for (const [name, want] of [
        ["Avg", hand.avg],
        ["Min", hand.min],
        ["Max", hand.max],
      ] as const) {
        if (!near(figure(name), want!))
          wrong.push(
            `${name} ${figure(name).text} (${figure(name).exact ?? "no tooltip"}), by hand ${want}`,
          );
      }
    }
  } else if (hand.kind === "times") {
    if (names !== "Earliest,Latest")
      wrong.push(`figures ${names}, by hand Earliest,Latest`);
    else {
      if (!figure("Earliest").text.startsWith(hand.earliest!))
        wrong.push(
          `Earliest ${figure("Earliest").text}, by hand ${hand.earliest}`,
        );
      if (!figure("Latest").text.startsWith(hand.latest!))
        wrong.push(`Latest ${figure("Latest").text}, by hand ${hand.latest}`);
    }
  } else if (names) wrong.push(`figures ${names} for a range of text`);
  return wrong;
}

/** The head a selection's range should read. */
function headOf(
  selection: Selection,
  l: Layout,
  rows: number,
  shown: string[],
): string {
  const cells = said(rows * shown.length);
  if (selection.kind === "rows") return `${said(rows)} rows · ${cells} cells`;
  if (selection.kind === "columns") {
    if (
      shown.length === l.columns.filter((c) => !c.hidden).length &&
      shown.length > 1
    )
      return `Every cell · ${cells} cells`;
    return shown.length === 1
      ? `${shown[0]!.replace(/^(sum|avg|min|max|median|distinct|nulls)\(/, "$1 (")} · ${cells} cells` // a summary's column is drawn `sum (mass_kg)`
      : `${said(shown.length)} columns · ${cells} cells`;
  }
  return `${cells} cells`;
}

// ------------------------------------------------------------ the run

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

async function run(type: BrowserType, name: string): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  const check = (what: string, ok: boolean, detail: string) =>
    outcomes.push({ what, ok, detail });
  const browser = await type.launch();
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
  });
  await context.addInitScript(logCreates);
  const page = await context.newPage();
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(error.message));

  /** A step that throws fails as itself; the run goes on. */
  const step = async (what: string, body: () => Promise<void>) => {
    try {
      await body();
    } catch (error) {
      check(
        what,
        false,
        (error as Error).message.split("\n")[0]!.slice(0, 400),
      );
    }
  };

  let whole = "";
  let columns: Column[] = [];
  /** The settled readout of the table's selection now, against the hand's
   *  figures over `view` (a relation numbered `__hand_at`, or, for a
   *  grouped view, its rows in any order: `whole` true). */
  const against = async (
    what: string,
    view: string | string[],
    wholeColumns = false,
    test?: (d: Drawn) => boolean,
  ) => {
    // The readout settled first, then the selection it reads: a probe can
    // lag the drawn readout by a press (WebKit), so both are read again
    // until the selection holds across the hand's reads.
    for (let tries = 0; ; tries++) {
      await settled(page, what);
      const t = await until(page, table, (t) => !!t?.selection);
      const selection = t!.selection!;
      const l = await layout(page);
      const places =
        selection.kind === "rows"
          ? [0, l.columns.length - 1]
          : [
              Math.min(selection.anchor[1], selection.head[1]),
              Math.max(selection.anchor[1], selection.head[1]),
            ];
      const shown = l.columns
        .slice(places[0], places[1]! + 1)
        .filter((c) => !c.hidden)
        .map((c) => c.name);
      const [lo, hi] =
        selection.kind === "columns"
          ? [0, t!.rows]
          : [
              Math.min(selection.anchor[0], selection.head[0]),
              Math.max(selection.anchor[0], selection.head[0]) + 1,
            ];
      const types = await described(
        page,
        typeof view === "string" ? view : view[0]!,
      );
      const picked = shown.map(
        (name) => types.find((c) => c.name === name) ?? { name, type: "?" },
      );
      // A CSV's rows as the app reads them (its chunk tables' union, the
      // 1 GB file's 131 nested so WebKit's stack holds), by their numbers
      // (`ROW`, the view's place with no sort or filter).
      const ranges =
        typeof view !== "string"
          ? view.map(
              (part) =>
                `SELECT * FROM (${part}) WHERE ${ROW} >= ${lo} AND ${ROW} < ${hi}`,
            )
          : [
              wholeColumns
                ? view
                : `SELECT * FROM (${view}) WHERE __hand_at >= ${lo} AND __hand_at < ${hi}`,
            ];
      const hand = await byHand(page, ranges, picked);
      const head = headOf(selection, l, hi! - lo!, shown);
      const d = await settled(
        page,
        what,
        (d) =>
          d.figures.length > 0 ||
          hand.kind === "count" ||
          /couldn't be read/.test(d.lead),
      );
      if (
        JSON.stringify((await table(page))?.selection) !==
          JSON.stringify(selection) &&
        tries < 3
      )
        continue;
      const wrong = compare(d, head, hand);
      if (hand.rows !== hi! - lo!)
        wrong.push(`by hand the range has ${hand.rows} rows, not ${hi! - lo!}`);
      if (!d.said.startsWith(head))
        wrong.push(`the live region says "${d.said}"`);
      if (test && !test(d)) wrong.push("its own test");
      check(
        what,
        wrong.length === 0,
        wrong.length
          ? wrong.join("; ")
          : `${d.lead} | ${d.figures.map((f) => `${f.name} ${f.text}`).join(" ")}`,
      );
      return;
    }
  };

  /** `body`'s summaries were sent, every one read by the view's index
   *  (`index`) or by its condition. */
  const readBy = async (
    what: string,
    index: boolean,
    body: () => Promise<void>,
  ) => {
    await page.evaluate(() => {
      (globalThis as CheckGlobal).__summaries = [];
    });
    await body();
    const sent = await page.evaluate(
      () => (globalThis as CheckGlobal).__summaries!,
    );
    const byIndex = sent.filter(
      (sql) =>
        /\b__seiza_row IN \(SELECT __seiza_row FROM tycho_view\./.test(sql) &&
        !/\bEXISTS\b/.test(sql),
    ).length;
    const byCondition = sent.filter(
      (sql) =>
        /\bEXISTS\b/.test(sql) &&
        !/__seiza_row IN \(SELECT __seiza_row FROM tycho_view\./.test(sql),
    ).length;
    check(
      `${what}: read by ${index ? "its index" : "its condition"}`,
      sent.length > 0 && (index ? byIndex : byCondition) === sent.length,
      `${sent.length} sent, ${byIndex} by the index, ${byCondition} by the condition${sent.length > byIndex + byCondition ? `: ${sent[0]!.slice(0, 300)}` : ""}`,
    );
  };

  try {
    await page.goto(url.href);
    await waitMark(page, "tycho:engine-locked", 0, TIMEOUT);
    await page.click("#first [data-action=sample]");
    await page.waitForFunction(
      () => (globalThis as CheckGlobal).__tychoTableLayout?.columns?.length,
      undefined,
      { timeout: TIMEOUT },
    );
    await idle(page);
    whole = await fileRows(page, "owner");
    columns = await described(page, whole);
    if (!columns.some((c) => c.name === "mass_kg"))
      throw new Error(
        `the sample's columns: ${columns.map((c) => c.name).join(", ")}`,
      );
    // The views list (the left panel), for the view switches below.
    await panel(page, 'columns', true);
    // The log closed, as a first visit opens it: the table wide enough for
    // the three pins below.
    await panel(page, 'log', false);
    await page.waitForSelector("#views", { state: "visible", timeout: STEP });
    for (const name of ["days_in_orbit", "launch_date", "mass_kg"])
      await command(page, `pin ${name}`);
    await idle(page);
    const pinned = (await layout(page)).columns.slice(0, 3).map((c) => c.name);
    if (
      !["days_in_orbit", "launch_date", "mass_kg"].every((name) =>
        pinned.includes(name),
      )
    )
      throw new Error(`pinned: the first columns are ${pinned.join(", ")}`);
    const source = viewOf(whole, null, null);

    // 1. One cell.
    await step("one cell", async () => {
      await press(page, await at(page, "satcat_no", 2));
      const d = await settled(page, "one cell");
      const ok =
        d.lead === "Selected: row 3, satcat_no" && d.figures.length === 0;
      check("one cell: named, no figures", ok, JSON.stringify(d));
    });
    // 2. Ranges in the file's order.
    await step("numbers", async () => {
      await press(page, await at(page, "mass_kg", 0));
      await press(page, await at(page, "mass_kg", 19), true);
      await against("a range of numbers with nulls", source);
    });
    await step("text", async () => {
      await press(page, await at(page, "cospar", 0));
      await press(page, await at(page, "cospar", 9), true);
      await against("a range of text", source);
    });
    await step("dates", async () => {
      await press(page, await at(page, "launch_date", 0));
      await press(page, await at(page, "launch_date", 9), true);
      await against("a range of dates", source);
    });
    await step("across", async () => {
      await press(page, await at(page, "mass_kg", 0));
      await press(page, await at(page, "cospar", 11), true);
      await against("a range across unlike columns", source);
    });
    await step("column", async () => {
      await selectColumn(page, "mass_kg");
      await against("a whole column", source);
    });
    await step("every cell", async () => {
      await press(page, await at(page, "satcat_no", 1));
      await page.keyboard.press(`${MOD}+A`);
      await against("every cell", source);
    });
    // 3. A drag down and back.
    await step("drag", async () => {
      const from = await at(page, "satcat_no", 0);
      const far = await at(page, "satcat_no", 15);
      const back = await at(page, "satcat_no", 6);
      await overCanvas(page, from.x, from.y);
      await page.mouse.move(from.x, from.y);
      await frames(page);
      await page.mouse.down();
      await page.mouse.move(far.x, far.y, { steps: DRAG_MOVES });
      // wait: fixed, a drag's pause before it turns back
      await page.waitForTimeout(60);
      await page.mouse.move(back.x, back.y, { steps: DRAG_MOVES });
      await page.mouse.up();
      await against("a drag: the last range's figures", source, false, (d) =>
        d.lead.startsWith("7 cells"),
      );
    });

    // 4. Under a sort and a filter.
    await step("sort", async () => {
      await command(page, "clear all");
      await idle(page);
      await command(page, "sort mass_kg asc");
      await idle(page);
      await press(page, await at(page, "mass_kg", 0));
      await press(page, await at(page, "days_in_orbit", 14), true);
      await against(
        "under a sort",
        viewOf(whole, null, `${quote("mass_kg")} ASC NULLS LAST`),
      );
    });
    await step("filter", async () => {
      await command(page, "clear all");
      await idle(page);
      await command(page, "filter object_type = Payload");
      await idle(page);
      const filtered = viewOf(whole, `object_type = 'Payload'`, null);
      await press(page, await at(page, "mass_kg", 0));
      await press(page, await at(page, "mass_kg", 19), true);
      await against("under a filter", filtered);
      await selectColumn(page, "mass_kg");
      await against("under a filter, a whole column", filtered);
      await command(page, "clear all");
      await idle(page);
    });

    await step("all rows", async () => {
      await command(page, "duplicates end_date");
      await idle(page);
      await command(page, "rows all");
      await idle(page);
      // A new view has no pins of its own.
      for (const name of ["days_in_orbit", "launch_date", "mass_kg"])
        await command(page, `pin ${name}`);
      await idle(page);
      const repeated = `SELECT * EXCLUDE (__n) FROM (SELECT *, count(*) OVER (PARTITION BY end_date) AS __n FROM (${whole})) WHERE __n > 1`;
      await readBy('"Show all rows", a block and a column', true, async () => {
        await press(page, await at(page, "mass_kg", 0));
        await press(page, await at(page, "days_in_orbit", 19), true);
        await against('"Show all rows", a block', viewOf(repeated, null, null));
        await selectColumn(page, "mass_kg");
        await against(
          '"Show all rows", a whole column',
          viewOf(repeated, null, null),
        );
      });
      await command(page, "filter object_type = Payload");
      await idle(page);
      await readBy('"Show all rows" filtered', true, async () => {
        await press(page, await at(page, "mass_kg", 0));
        await press(page, await at(page, "mass_kg", 19), true);
        await against(
          '"Show all rows" filtered, a block',
          viewOf(repeated, `object_type = 'Payload'`, null),
        );
      });
      await page.click('#views li[data-view="0"] button');
      await idle(page);
    });

    // 5. A grouped view and a pivot.
    await step("grouped", async () => {
      await command(page, "clear all");
      await idle(page);
      await command(page, "group owner sum(mass_kg)");
      await idle(page);
      await selectColumn(page, "sum(mass_kg)");
      await against(
        "a grouped view, a whole column",
        `SELECT owner, sum(mass_kg) AS ${quote("sum(mass_kg)")} FROM (${whole}) GROUP BY owner`,
        true,
      );
    });
    await step("pivot", async () => {
      await page.click('#views li[data-view="0"] button');
      await idle(page);
      await command(page, "group orbit across object_type sum(mass_kg)");
      await idle(page);
      const l = await layout(page);
      const kinds = (
        await read(
          page,
          `SELECT string_agg(DISTINCT object_type, chr(30)) FROM (${whole})`,
        )
      ).split("\u001e");
      const spread = l.columns.find(
        (c) => kinds.includes(c.name) && c.name !== "orbit",
      );
      if (!spread)
        throw new Error(
          `no spread column among ${l.columns.map((c) => c.name).join(", ")}`,
        );
      await selectColumn(page, spread.name);
      const literal = `'${spread.name.replaceAll("'", "''")}'`;
      await against(
        `a pivot, the spread column ${spread.name}`,
        `SELECT orbit, sum(mass_kg) FILTER (object_type = ${literal}) AS ${quote(spread.name)} FROM (${whole}) GROUP BY orbit`,
        true,
      );
    });

    // 6. Compact from the menu.
    await step("density", async () => {
      await page.click('#views li[data-view="0"] button');
      await idle(page);
      const before = await layout(page);
      const zero = (l: Layout) => {
        const advances = l.advances as unknown;
        if (Array.isArray(advances))
          return (
            (advances as [string, number][]).find(([c]) => c === "0")?.[1] ??
            NaN
          );
        return (advances as Record<string, number> | undefined)?.["0"] ?? NaN;
      };
      await page.mouse.move(before.left + 200, before.top + 200);
      await page.mouse.wheel(0, 3000);
      // wait: to convert (the table's top at rest)
      await page.waitForTimeout(800);
      const scrolled = await table(page);
      const top = Math.floor(scrolled!.top);
      await press(page, await at(page, "satcat_no", top + 3));
      await press(page, await at(page, "satcat_no", top + 5), true);
      const kept = (await table(page))!.selection;
      check(
        "Comfortable at first",
        before.rowHeight === COMFORTABLE &&
          (await page.locator("[data-density]").textContent())?.trim() ===
            "Comfortable rows",
        `${before.rowHeight} px; ${await page.locator("[data-density]").textContent()}`,
      );
      await page.click("[data-density]");
      await page.click("[data-density-item=compact]");
      const after = await until(page, layout, (l) => l.rowHeight === COMPACT);
      const t = await table(page);
      const ratio = zero(after) / zero(before);
      const focused = await until(
        page,
        (p) =>
          p.evaluate(
            () => document.activeElement?.matches("body > textarea") ?? false,
          ),
        (f) => f,
        3000,
      );
      check(
        "Compact: 22 px rows, 12 px text, the top row and the selection kept, focus on the table",
        after.rowHeight === COMPACT &&
          Math.abs(ratio - 12 / 14) < 0.02 &&
          Math.floor(t!.top) === top &&
          JSON.stringify(t!.selection) === JSON.stringify(kept) &&
          focused,
        `rows ${after.rowHeight} px; text ${(ratio * 14).toFixed(2)} px; top ${Math.floor(t!.top)} (was ${top}); selection ${JSON.stringify(t!.selection)} (was ${JSON.stringify(kept)}); focus on the table ${focused}`,
      );
      const ids = await page.$$eval("#views li[data-view]", (items) =>
        items.map((item) => (item as HTMLElement).dataset.view!),
      );
      const heights: string[] = [];
      for (const id of ids) {
        await page.click(`#views li[data-view="${id}"] button`);
        // wait: to convert (the view shown: current in __tychoViews)
        await page.waitForTimeout(600);
        heights.push(
          `${id}: ${(await until(page, layout, (l) => l.rowHeight === COMPACT, 5000)).rowHeight}`,
        );
      }
      check(
        "Compact in every open view",
        ids.length >= 3 && heights.every((h) => h.endsWith(`: ${COMPACT}`)),
        heights.join(", "),
      );
      await page.click('#views li[data-view="0"] button');
      await idle(page);
    });

    // 7. A phone's width and back.
    await step("phone", async () => {
      await page.setViewportSize({ width: 500, height: 900 });
      const narrow = await until(
        page,
        layout,
        (l) => l.rowHeight === COMFORTABLE,
        5000,
      );
      const readout = await drawn(page);
      check(
        "at a phone: Comfortable rows, no readout",
        narrow.rowHeight === COMFORTABLE &&
          !readout?.shown &&
          !(await page.locator("[data-density]").isVisible()),
        `${narrow.rowHeight} px; readout shown ${readout?.shown ?? false}`,
      );
      await page.setViewportSize({ width: 1440, height: 900 });
      const wide = await until(
        page,
        layout,
        (l) => l.rowHeight === COMPACT,
        5000,
      );
      check(
        "wide again: Compact",
        wide.rowHeight === COMPACT,
        `${wide.rowHeight} px`,
      );
    });

    // 8. A CSV, while it loads and after.
    if (!existsSync(CSV))
      check(
        "the CSV",
        false,
        `${CSV} isn't there: just tycho drop-files x6.csv`,
      );
    else
      await step("csv", async () => {
        await dropFile(page, CSV);
        await page.waitForFunction(
          (name) =>
            (globalThis as CheckGlobal).__tychoView?.source.name === name,
          basename(CSV),
          { timeout: TIMEOUT },
        );
        const l = await until(
          page,
          layout,
          (l) => l.columns.length > 0 && l.columns.some((c) => c.name === "H"),
          STEP,
        );
        const ingest = await page.evaluate(
          () => (globalThis as CheckGlobal).__tychoWorkbench?.ingest,
        );
        check(
          "the next file opened: Compact",
          l.rowHeight === COMPACT,
          `${l.rowHeight} px`,
        );
        if (ingest !== "loading")
          throw new Error(
            `the CSV loaded before the check could read it while loading (${ingest})`,
          );
        await until(page, table, (t) => (t?.rows ?? 0) > 100, STEP);
        // A column widened by a later chunk clears the selection (the
        // table's `set_columns`, as decided), so each reading is taken
        // while the selection holds, pressed again if a widening cleared it.
        const loading = () =>
          page.evaluate(
            () =>
              (globalThis as CheckGlobal).__tychoWorkbench?.ingest ===
              "loading",
          );
        const readWhile = async (
          select: () => Promise<void>,
          read: () => Promise<boolean>,
        ): Promise<boolean | null> => {
          for (let tries = 0; tries < 4 && (await loading()); tries++) {
            await select();
            const before = (await table(page))?.selection;
            const ok = await read();
            if (
              JSON.stringify((await table(page))?.selection) ===
                JSON.stringify(before) &&
              before &&
              (await loading())
            )
              return ok;
          }
          return null;
        };
        let growing = "";
        const columnOk = await readWhile(
          () => selectColumn(page, "H"),
          async () => {
            const count = (d: Drawn | null) =>
              Number(
                d?.lead
                  .match(/^H · ([\d,]+) cells/)?.[1]
                  ?.replaceAll(",", "") ?? NaN,
              );
            const first = await until(page, drawn, (d) => count(d) > 0, 2000);
            // wait: fixed, a span the live region must hold through
            await page.waitForTimeout(250);
            const said = first?.said;
            const later = await until(
              page,
              drawn,
              (d) => count(d) > count(first),
              1500,
            );
            growing = `${first?.lead} → ${later?.lead}; said "${said}" → "${later?.said}"`;
            return (
              count(later) > count(first) &&
              /the figures wait/.test(later?.lead ?? "") &&
              later?.said === said
            );
          },
        );
        check(
          "a whole column while loading: its count growing, the live region not",
          columnOk === true,
          columnOk === null
            ? `the file loaded before a reading held (${growing})`
            : growing,
        );
        let block: Drawn | null = null;
        const blockOk = await readWhile(
          async () => {
            await press(page, await at(page, "H", 0));
            await press(page, await at(page, "H", 7), true);
          },
          async () => {
            block = await until(
              page,
              drawn,
              (d) => !!d?.lead.startsWith("8 cells"),
              2000,
            );
            return (
              block?.lead ===
                "8 cells · the figures wait for the file to finish loading" &&
              block.figures.length === 0
            );
          },
        );
        check(
          "a block while loading: its count and the wait",
          blockOk === true,
          blockOk === null
            ? "the file loaded before a reading held"
            : String((block as Drawn | null)?.lead),
        );
        await page.waitForFunction(
          () =>
            (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== "loading",
          null,
          { timeout: TIMEOUT, polling: 250 },
        );
        await idle(page);
        const csvWhole = await fileRows(page, "class");
        await selectColumn(page, "H");
        await against("the CSV once loaded, a whole column", [csvWhole]);
        await press(page, await at(page, "H", 0));
        const shownColumns = (await layout(page)).columns.filter(
          (c) => !c.hidden,
        );
        // Back from H to the column before it: the block across two kinds of column, on screen.
        const before =
          shownColumns[shownColumns.findIndex((c) => c.name === "H") - 1]!.name;
        await press(page, await at(page, before, 7), true);
        await against("the CSV once loaded, a block", [csvWhole]);
        // Every `pdes` is there six times, so the view is every row again.
        await command(page, "duplicates pdes");
        await idle(page);
        await command(page, "rows all");
        await idle(page);
        await readBy("the CSV's every group, a block", true, async () => {
          await press(page, await at(page, "H", 0));
          await press(page, await at(page, before, 7), true);
          await against("the CSV's every group's rows, a block", [csvWhole]);
        });
        await readBy("the CSV's every group, a column", false, async () => {
          await selectColumn(page, "H");
          await against("the CSV's every group's rows, a column", [csvWhole]);
        });
      });

    // 9. A reload.
    await step("reload", async () => {
      await page.reload();
      await waitMark(page, "tycho:engine-locked", 0, TIMEOUT);
      await page.click("#first [data-action=sample]");
      await page.waitForFunction(
        () => (globalThis as CheckGlobal).__tychoTableLayout?.columns?.length,
        undefined,
        { timeout: TIMEOUT },
      );
      const l = await layout(page);
      check(
        "after a reload: Compact, kept",
        l?.rowHeight === COMPACT &&
          (await page.locator("[data-density]").textContent())?.trim() ===
            "Compact rows",
        `${l?.rowHeight} px`,
      );
    });
  } catch (error) {
    check(
      `${name} ran`,
      false,
      (error as Error).message.split("\n")[0]!.slice(0, 400),
    );
  }
  check(
    "no console errors",
    errors.length === 0,
    errors.slice(0, 3).join(" | ") || "none",
  );
  await browser.close();
  return outcomes;
}

const browsers: Record<string, BrowserType> = { chromium, firefox, webkit };
const only = flag("only")?.split(",") ?? Object.keys(browsers);
let failed = 0;
for (const name of only) {
  const type = browsers[name];
  if (!type) throw new Error(`no browser ${name}`);
  console.log(`\n${name}`);
  for (const outcome of await run(type, name)) {
    if (!outcome.ok) failed++;
    console.log(
      `${outcome.ok ? "ok  " : "FAIL"}  ${outcome.what}: ${outcome.detail}`,
    );
  }
}
console.log(failed ? `\n${failed} failed` : "\nevery check passed");
process.exit(failed ? 1 : 0);
