// Whether the first screen's heading ever moves, for the checks that hold
// it still (`kept.ts`, `remote.ts`): its top read each frame from the first
// one with the page's styles, so a move between two readings is seen.

import type { Page } from '@playwright/test';

/** What the page's frames showed: each top the heading had, in order, and
 *  whether the phone's line was drawn in any of them. */
export type Heading = { tops: number[]; line: boolean };

type Watched = typeof globalThis & { __heading?: Heading };

/** Call before the page's `goto`. */
export const watchHeading = (page: Page): Promise<unknown> =>
  page.addInitScript(() => {
    const seen: Heading = { tops: [], line: false };
    (globalThis as Watched).__heading = seen;
    const read = () => {
      const heading = document.querySelector('#first h1');
      // The dev server's styles arrive with the script.
      if (heading && getComputedStyle(document.body).display === 'grid') {
        const top = Math.round(heading.getBoundingClientRect().top * 10) / 10;
        if (seen.tops.at(-1) !== top) seen.tops.push(top);
        if ((document.querySelector('.phone-line')?.getBoundingClientRect().height ?? 0) > 0) seen.line = true;
      }
      requestAnimationFrame(read);
    };
    requestAnimationFrame(read);
  });

export const headingSeen = (page: Page): Promise<Heading> => page.evaluate(() => (globalThis as Watched).__heading ?? { tops: [], line: false });
