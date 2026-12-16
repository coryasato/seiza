// Copies the context from the release build's page as a visitor does, for
// the trials once more (../tycho-instructions.md, "The trials by hand"): the
// file opened, a sentence typed in the bar, its Copy context pressed, and the
// clipboard's text printed. The crate writes the text; nothing here shapes it.
// Usage: node copy.mjs <repo> <url> <sample|file.csv> > out.txt
const [repo, base, file] = process.argv.slice(2);
const { chromium } = await import(`${repo}/node_modules/@playwright/test/index.mjs`);
const MOD = 'ControlOrMeta';

const browser = await chromium.launch();
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ['clipboard-read', 'clipboard-write'] });
const page = await context.newPage();
const url = new URL(base);
url.searchParams.set('bench', '');
await page.goto(url.href);
await page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: 60_000 });
if (file === 'sample') {
  await page.click('#first [data-action=sample]');
} else {
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
}
await page.waitForFunction(() => !!globalThis.__tychoView, null, { timeout: 60_000 });
await page.waitForTimeout(1500);
await page.keyboard.press(`${MOD}+K`);
await page.waitForFunction(() => !!document.activeElement?.closest('#command-bar'), null, { timeout: 10_000 });
await page.keyboard.type('what is in this file?');
await page.waitForSelector('#command-bar [data-copy-context]');
await page.click('#command-bar [data-copy-context]');
await page.waitForTimeout(500);
const said = await page.evaluate(() => document.querySelector('#command-bar [data-context-said]')?.textContent ?? null);
const text = await page.evaluate(() => navigator.clipboard.readText());
console.error(said);
process.stdout.write(text);
await browser.close();
