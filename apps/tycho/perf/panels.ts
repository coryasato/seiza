// A panel put in a state, whatever it was: the top bar's button pressed
// only where the panel isn't already so, then waited on until the page's
// root says it is (`data-log`, `data-columns`). Both panels open with a
// file on a first visit at a wide page, the stored settings' default
// (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The page's settings are kept
// without the switch…"), and every check's context is a first visit, so a
// press is never a toggle here: each says the state it wants. At a phone
// the log's button opens the panels' sheet, under the same attribute.

import type { Page } from '@playwright/test';

export type Side = 'log' | 'columns';

export async function panel(page: Page, side: Side, open: boolean): Promise<void> {
  const attribute = `data-${side}`;
  const now = await page.evaluate((name) => document.documentElement.hasAttribute(name), attribute);
  if (now === open) return;
  await page.click(`header [data-action=${side}]`);
  await page.waitForFunction(([name, want]) => document.documentElement.hasAttribute(name) === want, [attribute, open] as const, { timeout: 10_000 });
}
