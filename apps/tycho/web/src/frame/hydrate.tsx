/**
 * React, after the first frame (`docs/DECISIONS.md`, "Scope", 2026-11-23,
 * the page's framework): hydrates the prerendered frame, which `core.ts`
 * has kept working until now. Loaded by `main.ts`, never before the first
 * frame, so first paint waits on none of it.
 */

import { hydrateRoot } from 'react-dom/client';
import policy from 'virtual:tycho-rule';
import { handOver, isRemote } from './core.ts';
import { Frame } from './view.tsx';

/** The page's connection policy as Tycho's build writes it, for the
 *  state it was served in: the Connections section quotes it
 *  (`docs/DECISIONS.md`, "Scope", 2026-12-16, "The section's words and
 *  figures…"). Here, in React's chunk, so its text waits for the first
 *  frame and asks for no file of its own (`vite.config.ts`, `ruleText`). */
export const rule = (): string => (isRemote() ? policy.remote : policy.strict);

export function hydrate(root: HTMLElement): void {
  // The first screen's box is Base UI's from here.
  handOver();
  hydrateRoot(root, <Frame />);
}
