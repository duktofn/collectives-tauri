import { expect, test, type Page } from '@playwright/test';
import { installWorkspaceMock } from './helpers/workspaceMock';
async function mount(page: Page, name = 'Code.cs', doc = '') {
  await installWorkspaceMock(page, 'dark', false, false, undefined, undefined, { [name]: doc });
  await page.goto('/e2e/workspace.html'); await expect(page.locator('.cm-content')).toBeVisible();
  await page.locator('.cm-content').focus(); await page.keyboard.press('Control+End');
}
const source = (page: Page) => page.locator('.cm-content').evaluate(element =>
  (element as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view.state.doc.toString());
test('code files pair nested brackets, overtype closers and delete empty pairs', async ({ page }) => {
  await mount(page); await page.keyboard.type('{([');
  await expect.poll(() => source(page)).toBe('{([])}');
  await page.keyboard.type('])}'); await expect.poll(() => source(page)).toBe('{([])}');
  await page.keyboard.press('Control+a'); await page.keyboard.press('Backspace');
  await page.keyboard.type('('); await expect.poll(() => source(page)).toBe('()');
  await page.keyboard.press('Backspace'); await expect.poll(() => source(page)).toBe('');
});
test('code selections wrap without Markdown operator pairing', async ({ page }) => {
  await mount(page, 'Example.cs', 'value'); await page.keyboard.press('Control+a'); await page.keyboard.type('[');
  await expect.poll(() => source(page)).toBe('[value]');
  await page.keyboard.press('Control+z'); await expect.poll(() => source(page)).toBe('value');
  await page.keyboard.press('Control+a'); await page.keyboard.type('a * b _ c ~ d');
  await expect.poll(() => source(page)).toBe('a * b _ c ~ d');
});
test('loaded JavaScript grammar pairs quotes and template-string delimiters', async ({ page }) => {
  await mount(page, 'Example.js', 'const value = '); await expect(page.locator('.cm-token-keyword')).toBeVisible();
  await page.keyboard.type('"'); await expect.poll(() => source(page)).toBe('const value = ""');
  await page.keyboard.type('text"'); await expect.poll(() => source(page)).toBe('const value = "text"');
  await page.keyboard.press('Control+a'); await page.keyboard.press('Backspace'); await page.keyboard.type('`'); await expect.poll(() => source(page)).toBe('``');
});
test('pasting a single opening bracket remains literal', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']); await mount(page);
  await page.evaluate(() => navigator.clipboard.writeText('(')); await page.keyboard.press('Control+v');
  await expect.poll(() => source(page)).toBe('(');
});

test('a new bracket pair is one undoable input operation', async ({ page }) => {
  await mount(page); await page.keyboard.type('('); await expect.poll(() => source(page)).toBe('()');
  await page.keyboard.press('Control+z'); await expect.poll(() => source(page)).toBe('');
  await page.keyboard.press('Control+y'); await expect.poll(() => source(page)).toBe('()');
});
