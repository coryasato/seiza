/**
 * A file's address in the page's own, after its `#`, and the tab's note
 * beside it (its session storage): one place that reads, writes, and spends
 * both, and holds the one pending allow (`.claude/rules/tycho/remote.md`,
 * "The switch and the page's two states"). Nothing here touches the page as
 * the module loads; `core.ts` makes one over the page's `location`,
 * `history`, and `sessionStorage`, and its test (`address.test.ts`) over
 * fakes of them.
 *
 * Its states, `phase()`:
 * - `none`: no address of a file is the page's.
 * - `asked`: an address arrived after the `#` (a link, the reload Allow led
 *   to, the tab's own reload) and is asked about or opening; the page's
 *   address is left as it came until it opens or is let go.
 * - `allowing`: Allow was pressed with an export being written: the
 *   switch's form waits for the exports to end (one pending, never two).
 * - `open`: a file from a URL is open, its address the page's and the
 *   note's, so the tab's reload opens it at once.
 * `allowing` and `asked` may stand over an open file (a link to another).
 *
 * A view's link rides after a file's address and a second `#`, or alone
 * (`#view=…`; `crate/src/written/address.rs`): every comparison of an
 * address reads the address's part (`addressOf`), the view after it is
 * kept in the page's address while the app holds the link (`linked`), and
 * taken out once the app applied or let it go, so a reload never applies a
 * link twice. A view alone is no address asked about.
 */

/** Whether the box's text is an address for the app to read, as
 *  `crate/src/remote.rs`'s `answer` tells one (a scheme and `://`, or
 *  `http:` alone), with what a paste leaves around it: the URL row is the
 *  one Enter acts on then. */
export const isAddress = (text: string): boolean => /^[\s"'`<\u201c\u2018\u200b-\u200d\u2060\ufeff]*(\[[^\]]*\]\(\s*)?(https?:|[a-z][a-z\d+.-]*:\/\/)/i.test(text);

/** The page's own address after its `#` (`location.hash`) and a write of
 *  it with no history entry (`history.replaceState`); `''` takes it off. */
export interface Place {
  hash(): string;
  replace(hash: string): void;
}

/** The tab's note: `sessionStorage`, which may refuse any call. */
export type Note = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

/** A repeating timer, and the clock its wait is read by. */
export interface Clock {
  every(ms: number, run: () => void): () => void;
  now(): number;
}

/** The address this tab opened, so its reload opens it at once. */
export const OPENS_NOTE = 'tycho-opens';
/** The footer's bytes allowed for the address in `OPENS_NOTE`, past the
 *  line (`crate/src/frame.rs`, `RemoteView::footer`). */
export const FOOTER_NOTE = 'tycho-opens-footer';

/** ms a pending allow polls at, and how long it waits for the exports to
 *  end before it gives up, allowing nothing. */
export const POLL_MS = 100;
export const ALLOW_WAIT_MS = 15_000;

/** What a pending allow's check answers: post the form; wait on a stop
 *  (`ALLOW_WAIT_MS` at most); wait on a save past DuckDB, which no stop
 *  ends and which may take as long as the visitor's disk does (no limit:
 *  "Not now" takes it back, and its wait starts again after); or give up
 *  (DuckDB stopped meanwhile: the exports failed, and nothing is
 *  allowed). */
export type Ready = 'go' | 'wait' | 'saving' | 'stopped';

/** Why a pending allow ended without allowing, for the ask's line: DuckDB
 *  stopped, or the exports didn't end in time. Null after a press that let
 *  it go, or once read. */
export type GaveUp = 'stopped' | 'wait';

/** An address that arrived, for `App.open_url`. */
export interface Arrival {
  fragment: string;
  noted: boolean;
  footer?: number;
}

/** A fragment as a browser writes it in `location.hash` (an address written
 *  one way may be read back another: a space as `%20`), so two spellings of
 *  one address compare equal. */
export function canonical(fragment: string): string {
  if (fragment === '' || fragment === '#') return '';
  try {
    return new URL(fragment.startsWith('#') ? fragment : `#${fragment}`, 'https://tycho.invalid/').hash;
  } catch {
    return fragment;
  }
}

/** A fragment's file address, as `canonical` writes it: what comes before
 *  a view's `#view=…`, the whole of one with none; `''` for a view alone,
 *  or nothing. */
export function addressOf(fragment: string): string {
  const hash = canonical(fragment);
  if (hash.startsWith(`#${VIEW}`)) return '';
  const at = hash.indexOf('#', 1);
  return at < 0 ? hash : hash.slice(0, at);
}

/** A fragment's view, `#view=…`, or `''` where it has none. */
export function viewOf(fragment: string): string {
  const hash = canonical(fragment);
  const view = hash.slice(addressOf(hash).length);
  return view.startsWith(`#${VIEW}`) ? view : '';
}

/** What a view follows after a `#` (`crate/src/written/address.rs`,
 *  `MARK`). */
const VIEW = 'view=';

export class Address {
  private open: { fragment: string; footer: number | null } | null = null;
  private asked: string | null = null;
  private pending: { fragment: string; stop: () => void; since: number } | null = null;
  private gaveUp: { why: GaveUp; fragment: string } | null = null;
  /** The link the app holds (the frame's `link`), as it came. */
  private link: string | null = null;
  private readonly listeners = new Set<() => void>();

  private readonly place: Place;
  private readonly note: () => Note | null;
  private readonly remote: () => boolean;
  private readonly post: (action: string) => void;
  private readonly clock: Clock;

  /** `note`: the tab's storage, or null where there's none; `remote`: the
   *  page is served in its remote state; `post`: the switch's form sent to
   *  `action`. */
  constructor(page: { place: Place; note: () => Note | null; remote: () => boolean; post: (action: string) => void; clock: Clock }) {
    this.place = page.place;
    this.note = page.note;
    this.remote = page.remote;
    this.post = page.post;
    this.clock = page.clock;
  }

  phase(): 'none' | 'asked' | 'allowing' | 'open' {
    if (this.pending) return 'allowing';
    if (this.asked !== null) return 'asked';
    return this.open ? 'open' : 'none';
  }

  /** The address whose allow is pending, or null. */
  allowing(): string | null {
    return this.pending?.fragment ?? null;
  }

  /** Why the last pending allow ended without allowing (cleared by a new
   *  press or a dismiss). */
  givenUp(): GaveUp | null {
    return this.gaveUp?.why ?? null;
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** The page's address after its `#`, on load (`changed` false) or on a
   *  `hashchange` (true, where the address the page wrote itself is no
   *  arrival). The note is spent: written again once the file is open, so
   *  a reload after a refusal asks rather than fetching again by itself.
   *  On a load it's spent whatever it names, so a note outlives no load of
   *  another address; on a `hashchange` only if it names this one, since
   *  it may be the open file's. */
  arrived(changed: boolean): Arrival | null {
    const raw = this.place.hash();
    const hash = canonical(raw);
    if (hash.length < 2) return null;
    if (changed && this.open && canonical(this.open.fragment) === hash) return null;
    const at = addressOf(hash);
    // A view's link over the open file's own address, or a view alone: the
    // app offers the view over the file, and the note and the address
    // asked stay the file's, its address before the view in the page's.
    if (changed && this.open && (at === '' || canonical(this.open.fragment) === at)) {
      if (at === '') this.place.replace(`${this.open.fragment}${hash}`);
      return { fragment: raw, noted: false };
    }
    let noted = false;
    let footer: number | undefined;
    try {
      const note = this.note();
      // The note names an address alone: a view after it is the link's.
      const ours = !!note && at !== '' && canonical(note.getItem(OPENS_NOTE) ?? '') === at;
      if (note && ours) {
        noted = this.remote();
        const allowed = Number(note.getItem(FOOTER_NOTE));
        if (noted && Number.isFinite(allowed) && allowed > 0) footer = allowed;
      }
      if (note && (ours || !changed)) {
        note.removeItem(OPENS_NOTE);
        note.removeItem(FOOTER_NOTE);
      }
    } catch {
      // No storage: asked with one press.
    }
    // A view alone asks nothing of a host: no address is asked about.
    if (at !== '') this.asked = hash;
    this.changed();
    return { fragment: raw, noted, footer };
  }

  /** The open file's address (null with none, or one from the device),
   *  once nothing is opening: the note says it, and the page's address
   *  does unless another is being asked about. */
  keep(fragment: string | null, footer: number | null = null): void {
    const was = this.open;
    const next = fragment ? { fragment, footer: footer ?? null } : null;
    const same = was?.fragment === next?.fragment && was?.footer === next?.footer;
    if (same) {
      // Nothing changed, but the address asked about may have opened.
      if (next && this.asked !== null && canonical(next.fragment) === addressOf(this.asked)) this.asked = null;
      else return;
    } else {
      this.open = next;
      // A file opened in its place: what was asked is answered.
      if (next) this.asked = null;
      this.writeNote();
    }
    if (this.asked === null) {
      const hash = canonical(this.place.hash());
      // A link's view the app still holds stays after the address.
      const view = this.link !== null && viewOf(hash) === viewOf(this.link) ? viewOf(hash) : '';
      if (next && addressOf(hash) !== canonical(next.fragment)) this.place.replace(`${next.fragment}${view}`);
      else if (!next && was && addressOf(hash) === canonical(was.fragment)) this.place.replace(view);
    }
    this.changed();
  }

  /** The link the app holds now (the frame's `link.fragment`), or null:
   *  once it's gone (applied, dismissed, or a file opened past a line that
   *  couldn't be read), its view comes out of the page's address, the
   *  address before it left. */
  linked(fragment: string | null): void {
    const was = this.link;
    this.link = fragment;
    if (was === null || fragment !== null) return;
    const view = viewOf(was);
    const hash = canonical(this.place.hash());
    if (view !== '' && viewOf(hash) === view) this.place.replace(addressOf(hash));
  }

  /** "Allow, and open the file": the note names the address (and no
   *  footer: the allowance was for another file), then the switch's form,
   *  the address after the `#`. */
  allow(fragment: string): void {
    this.cancel(null);
    try {
      const note = this.note();
      note?.setItem(OPENS_NOTE, fragment);
      note?.removeItem(FOOTER_NOTE);
    } catch {
      // No storage: the remote page asks once more, with one press.
    }
    // The fragment carries its `#` (`crate/src/remote.rs`, `Address::fragment`),
    // and a link's view after it rides through the reload.
    const hash = canonical(this.place.hash());
    const view = addressOf(hash) === canonical(fragment) ? viewOf(hash) : '';
    this.post(`/remote/on${fragment}${view}`);
  }

  /** Allow with an export being written, once its question was answered:
   *  the form waits until `ready` says go, then posts. One pending at a
   *  time (a press while one waits changes nothing); it ends by a dismiss,
   *  by `watch`, by `ready`'s `stopped`, or after `ALLOW_WAIT_MS`. */
  allowWhen(fragment: string, ready: () => Ready): void {
    if (this.pending) return;
    this.gaveUp = null;
    const check = () => {
      const now = ready();
      if (now === 'go') {
        const { fragment } = this.pending!;
        this.cancel(null);
        this.allow(fragment);
      } else if (now === 'stopped') this.cancel('stopped');
      else if (now === 'saving') this.pending!.since = this.clock.now();
      else if (this.clock.now() - this.pending!.since >= ALLOW_WAIT_MS) this.cancel('wait');
    };
    this.pending = { fragment, stop: () => {}, since: this.clock.now() };
    this.changed();
    const stop = this.clock.every(POLL_MS, check);
    if (this.pending) this.pending.stop = stop;
    check();
  }

  /** What the frame shows now: a pending allow ends quietly once its ask
   *  leaves or asks about another address, and what was said of one given
   *  up goes with its ask. */
  watch(ask: string | null): void {
    const other = (fragment: string) => ask === null || canonical(ask) !== canonical(fragment);
    if (this.pending && other(this.pending.fragment)) this.cancel(null);
    if (this.gaveUp && other(this.gaveUp.fragment)) {
      this.gaveUp = null;
      this.changed();
    }
  }

  /** The ask's "Not now", or Escape in it: the pending allow taken back,
   *  and a link's address (`fragment`) let go: the page's address goes
   *  back to the open file's, or none, so the tab's reload opens what's
   *  open and asks nothing. */
  dismiss(fragment?: string): void {
    this.cancel(null);
    this.gaveUp = null;
    if (fragment === undefined) return this.changed();
    // A link's view goes with its address.
    const hash = addressOf(fragment);
    if (this.asked !== null && addressOf(this.asked) === hash) this.asked = null;
    if (addressOf(this.place.hash()) === hash) this.place.replace(this.open?.fragment ?? '');
    // The note says the open file's address, or nothing: none other is left.
    this.writeNote();
    this.changed();
  }

  /** "Turn off": every address comes off the page's own and the note, so
   *  the strict page doesn't open on an ask for it, then the switch's other
   *  form. */
  turnOff(): void {
    this.cancel(null);
    this.open = null;
    this.asked = null;
    this.writeNote();
    this.place.replace('');
    this.changed();
    this.post('/remote/off');
  }

  private cancel(why: GaveUp | null): void {
    if (!this.pending) return;
    this.pending.stop();
    if (why) this.gaveUp = { why, fragment: this.pending.fragment };
    this.pending = null;
    this.changed();
  }

  private writeNote(): void {
    try {
      const note = this.note();
      if (!note) return;
      if (this.open) note.setItem(OPENS_NOTE, this.open.fragment);
      else note.removeItem(OPENS_NOTE);
      // The footer's allowance beside it, so the reload asks nothing again
      // for it.
      if (this.open && this.open.footer !== null) note.setItem(FOOTER_NOTE, String(this.open.footer));
      else note.removeItem(FOOTER_NOTE);
    } catch {
      // No storage: the tab's reload asks with one press.
    }
  }

  private changed(): void {
    for (const listener of this.listeners) listener();
  }
}
