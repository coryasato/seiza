// The switch between the page's two states (`worker/src/switch.ts`), turned
// on as a visitor turns it: by its form's `POST`, from a page of the same
// origin (the endpoint's own refusal of a GET, so the app doesn't start and
// get cut off). For a check that reads a file from a host of its own, which
// the strict page's policy refuses (`connect-src 'self'`): it turns the
// switch on before it opens the page, whose policy is then the remote
// state's (`worker/src/policy.ts`). The cookie stays in the page's context,
// so every page of it opened after is the remote one.

import type { Page } from '@playwright/test';
import { SWITCH_ON } from '../worker/src/switch.ts';

export async function turnSwitchOn(page: Page, origin: string): Promise<void> {
  const target = new URL(SWITCH_ON, origin).href;
  const refused = await page.goto(target);
  if (refused?.status() !== 405) throw new Error(`a GET of ${SWITCH_ON} answered ${refused?.status()}, not the switch's 405`);
  const [turned] = await Promise.all([
    page.waitForNavigation(),
    page.evaluate((action) => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = action;
      document.body.append(form);
      form.submit();
    }, SWITCH_ON),
  ]);
  if (!turned?.ok()) throw new Error(`the switch's form answered ${turned?.status()}`);
  if (!(await page.evaluate(() => document.documentElement.hasAttribute('data-remote')))) {
    throw new Error('the switch turned on, and the page came back strict (a Secure cookie over http?)');
  }
}
