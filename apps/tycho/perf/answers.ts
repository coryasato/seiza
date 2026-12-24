// A command's answer, read as an agent reads it: from the last answer the
// page keeps (`[data-last-answer]`, `web/src/frame/bar.tsx`, `LastAnswer`),
// which holds the line it answers. A notice or the log's newest entry can be
// another step's: a refused press draws both a few frames after its own
// words.

import type { Page } from '@playwright/test';

/** The most of a command the kept answer shows (`KEPT_COMMAND_MOST`). */
const SHOWN_MOST = 300;

/** Sends `line` as typed in the bar (`__tychoCommand`, `?bench`'s, or by
 *  `send`), and waits, up to `timeout`, for the answer to it: its words once
 *  it's no longer busy (a count, a question, a grouping landed). */
export async function answerTo(page: Page, line: string, timeout: number, send?: (line: string) => Promise<void>): Promise<string> {
  // The answer there now, marked: the page draws each answer as an element
  // of its own, so the same line sent twice is told apart.
  await page.evaluate(() => document.querySelector('[data-last-answer] [data-reply] > span')?.setAttribute('data-before', ''));
  if (send) await send(line);
  else await page.evaluate((line) => void (globalThis as { __tychoCommand?: (text: string) => number }).__tychoCommand!(line), line);
  const shown = line.length > SHOWN_MOST ? `${line.slice(0, SHOWN_MOST)}…` : line;
  const kept = () =>
    page.evaluate(() => {
      const at = document.querySelector('[data-last-answer]');
      const reply = at?.querySelector('[data-reply]');
      return {
        line: at?.querySelector('[data-command]')?.textContent ?? null,
        busy: reply?.getAttribute('aria-busy') === 'true',
        words: reply?.querySelector(':scope > span:not([data-before])')?.textContent ?? null,
      };
    });
  const end = Date.now() + timeout;
  for (;;) {
    const at = await kept();
    if (at.line === shown && !at.busy && at.words !== null) return at.words;
    if (Date.now() > end) throw new Error(`"${shown}" wasn't answered in ${timeout / 1000} s: the page keeps ${JSON.stringify(at)}`);
    // wait: poll
    await page.waitForTimeout(50);
  }
}
