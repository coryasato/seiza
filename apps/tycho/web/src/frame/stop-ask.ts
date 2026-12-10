import { useSyncExternalStore } from 'react';
import { getState, INITIAL, subscribe } from './state.ts';

/**
 * The question every way to close a view an export is being written of,
 * or to open another file, asks first (`docs/DECISIONS.md`, "Scope",
 * 2026-12-09): inline where it was pressed (the views list's row menu and
 * Close all, the Engine tab's Close and Close all, the bar's "Choose a
 * file" and the sample); an `undo` and a dropped file are held in the
 * crate and asked in the notice (`notice.tsx`).
 */

/** The views an export is being written of (the frame's `export.writing`). */
export const useWritingViews = (): number[] => useSyncExternalStore(subscribe, () => getState().export.writing, () => INITIAL.export.writing);

export const STOP_IT = 'An export is being written. Stop it?';

/** Within Close all's own question. */
export const CLOSING_STOPS = 'An export is being written: closing stops it.';
