/**
 * An ask drawn in another's place takes no press for a moment: a double
 * press, or a press as the place changes under the pointer, must not answer
 * the ask that came after the one the visitor read (the notice, the ask in
 * the table's place, the readout's, a column's profile, the footer's box).
 * Every press also names its ask and the bytes it showed, so a press the app
 * gets late on an ask that's gone does nothing; this is the page's half, as
 * `useShownTasks` holds a task's row (`tasks.tsx`).
 */

import { useEffect, useRef, useState } from 'react';

/** ms an ask drawn in another's place, or just after one left it, takes no
 *  press. */
export const HELD_FOR = 400;

/** Whether the ask `id` drawn in this place takes a press yet (null: none
 *  drawn; `heldFor`, how long it's held, `HELD_FOR` unless said). The first ask in an empty place takes one at once; one that
 *  replaced another, or came within `HELD_FOR` of one leaving, after
 *  `HELD_FOR`. `always`: every ask is held as it's drawn, for a place that
 *  takes what was there before (the footer's box takes the first screen's
 *  list, its press where the visitor's Enter or second click lands). A
 *  render is scheduled for then. */
export function usePressable(id: number | string | null, always = false, heldFor = HELD_FOR): boolean {
  const [, redraw] = useState(0);
  const place = useRef({ id: null as number | string | null, gone: -Infinity, since: -Infinity });
  const now = typeof performance === 'undefined' ? 0 : performance.now();
  const at = place.current;
  if (id !== at.id) {
    if (at.id !== null) at.gone = now;
    at.since = id !== null && (always || now - at.gone < HELD_FOR) ? now : -Infinity;
    at.id = id;
  }
  const left = at.since + heldFor - now;
  useEffect(() => {
    if (left <= 0) return;
    const timer = setTimeout(() => redraw((n) => n + 1), left + 1);
    return () => clearTimeout(timer);
  });
  return id !== null && left <= 0;
}
