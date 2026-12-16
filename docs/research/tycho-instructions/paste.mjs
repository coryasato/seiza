// Puts each case's text in the release build's bar, as a real paste or as
// keys, and prints what Tycho said: the bar's preview before Enter, and
// after it the bar's answer (a refusal stays there) or the log's new entry.
// The clipboard trial's replies are read with it (../tycho-instructions.md).
// Usage: [CHAIN=1] [COPY=1] node paste.mjs <repo> <url> <sample|file.csv> <cases.json> [skip]
//   cases.json: [{ id, text, how?: 'paste' | 'type', before?: [typed lines] }]
const [repo, base, file, casesPath] = process.argv.slice(2);
const { chromium } = await import(`${repo}/node_modules/@playwright/test/index.mjs`);
const { readFileSync } = await import('node:fs');
const cases = JSON.parse(readFileSync(casesPath, 'utf8'));
const url = new URL(base);
url.searchParams.set('bench', '');
const MOD = 'ControlOrMeta';

const log = (page) =>
  page.$$eval('#log li[data-entry]', (items) =>
    items.map((el) => ({
      command: el.querySelector('[data-command]')?.textContent ?? null,
      words: el.querySelector('[data-words]')?.textContent ?? null,
      reply: el.children[1]?.textContent ?? '',
      kind: el.dataset.reply ?? '',
      origin: el.dataset.origin ?? '',
    })),
  );
const bar = (page) => page.evaluate(() => document.querySelector('#command-bar')?.textContent ?? null);
const barOpen = (page) => page.evaluate(() => !!document.activeElement?.closest('#command-bar'));

async function send(page, text, how) {
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForFunction(() => !!document.activeElement?.closest('#command-bar'), null, { timeout: 10_000 });
  if (how === 'type') {
    await page.keyboard.type(text);
  } else {
    await page.evaluate((text) => navigator.clipboard.writeText(text), text);
    await page.keyboard.press(`${MOD}+V`);
  }
  await page.waitForTimeout(250);
  const value = await page.evaluate(() => document.activeElement?.value ?? null);
  const preview = await bar(page);
  const before = (await log(page)).length;
  await page.keyboard.press('Enter');
  const until = Date.now() + 6000;
  let entries = await log(page);
  let after = await bar(page);
  while (Date.now() < until && entries.length === before && after === preview) {
    await page.waitForTimeout(100);
    entries = await log(page);
    after = await bar(page);
  }
  await page.waitForTimeout(400);
  entries = await log(page);
  const open = await barOpen(page);
  const out = { value, preview, bar: open ? await bar(page) : null, entry: entries.length > before ? entries[entries.length - 1] : null };
  if (open) await page.keyboard.press('Escape');
  return out;
}

const browser = await chromium.launch();
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ['clipboard-read', 'clipboard-write'] });
const page = await context.newPage();
const skip = Number(process.argv[6] ?? 0);
for (const one of cases.slice(skip)) {
  const started = Date.now();
  try {
    // CHAIN=1: one page for every case, as a chat's replies are pasted one after another.
    if (process.env.CHAIN && one !== cases[skip]) {
      const result = await send(page, one.text, one.how ?? 'paste');
      console.log(JSON.stringify({ id: one.id, ms: Date.now() - started, ...result, view: await page.evaluate(() => document.querySelector('[role=tab][aria-selected=true]')?.textContent ?? null) }));
      continue;
    }
    await page.goto(url.href);
    await page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: 60_000 });
    if (file === 'sample') {
      await page.click('#first [data-action=sample]');
    } else {
      const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
      await chooser.setFiles(file);
    }
    await page.waitForFunction(() => !!globalThis.__tychoView, null, { timeout: 60_000 });
    if (!(await page.$('#log li[data-entry]'))) await page.click('header [data-action=log]');
    await page.waitForSelector('#log li[data-entry]');
    await page.waitForTimeout(600);
    // COPY=1: the context copied on this page first, as a visitor has done before
    // any reply comes back: a column written as its number is refused without it.
    if (process.env.COPY) {
      await page.keyboard.press(`${MOD}+K`);
      await page.waitForFunction(() => !!document.activeElement?.closest('#command-bar'), null, { timeout: 10_000 });
      await page.keyboard.type('what is in this file?');
      await page.click('#command-bar [data-copy-context]');
      await page.waitForFunction(() => !!document.querySelector('#command-bar [data-context-said]')?.textContent?.startsWith('Context copied'), null, { timeout: 10_000 });
      await page.fill('#command-bar input', '');
      await page.keyboard.press('Escape');
      await page.waitForTimeout(300);
    }
    for (const step of one.before ?? []) await send(page, step, 'type');
    const result = await send(page, one.text, one.how ?? 'paste');
    console.log(JSON.stringify({ id: one.id, ms: Date.now() - started, ...result }));
  } catch (error) {
    console.log(JSON.stringify({ id: one.id, error: String(error).slice(0, 300) }));
  }
}
await browser.close();
