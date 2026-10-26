import { expect, test } from '@playwright/test';
import { installWorkspaceMock } from './helpers/workspaceMock';
const documents = { 'Notes.md': '# Notes', 'Player.cs': 'class Player {}', 'app.js': 'const value = 1;', 'types.ts': 'const value: number = 1;', 'config.json': '{"enabled":true}', 'main.py': 'print("hello")' };
for (const theme of ['dark', 'light']) test(`file types remain visible in navigation and the active editor in ${theme}`, async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await installWorkspaceMock(page, theme, false, false, undefined, undefined, documents);
  await page.goto('/e2e/workspace.html');
  const editor = page.locator('.cm-content'); await expect(editor).toBeVisible();
  for (const [name, mark] of [['Notes', 'markdown'], ['Player.cs', 'c-sharp'], ['app.js', 'javascript'], ['types.ts', 'typescript'], ['config.json', 'json'], ['main.py', 'python']]) {
    const row = page.getByRole('treeitem', { name, exact: true });
    await expect(row.locator('.file-type-icon')).toHaveAttribute('data-file-icon', mark);
    await row.click();
    await expect(page.locator('.editor-file-name .file-type-icon')).toHaveAttribute('data-file-icon', mark);
  }
  await page.getByRole('button', { name: 'Quick Open', exact: true }).click();
  await page.evaluate(() => document.fonts.ready);
  expect(await page.evaluate(() => document.fonts.check('16px "Collectives VSCode Seti"'))).toBe(true);
  await expect(page.locator('.tree-node .file-type-icon').first()).toHaveCSS('width', '16px');
  await expect(page.locator('.editor-file-name .file-type-icon')).toHaveCSS('width', '18px');
  await expect(page.getByRole('option').filter({ hasText: 'Player.cs' }).locator('.file-type-icon')).toHaveAttribute('data-file-icon', 'c-sharp');
  await page.screenshot({ path: `test-results/file-type-icons-${theme}.png` });
  await page.keyboard.press('Escape');
});
test('the workspace overview uses the same type marks', async ({ page }) => {
  await installWorkspaceMock(page, 'dark', false, true, undefined, undefined, documents);
  await page.goto('/e2e/workspace.html');
  await expect(page.locator('.workspace-home-note').filter({ hasText: 'Notes' }).locator('.file-type-icon')).toHaveAttribute('data-file-icon', 'markdown');
});

test('FolderRef children show code type marks while directories keep folder icons', async ({ page }) => {
  await installWorkspaceMock(page);
  await page.addInitScript(() => {
    type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
    const native = (window as unknown as { __TAURI_INTERNALS__: { invoke: Invoke } }).__TAURI_INTERNALS__;
    const original = native.invoke;
    native.invoke = async (command, args = {}) => {
      if (command === 'get_collections') {
        const collections = await original(command, args) as Array<{ entries: unknown[] }>;
        collections[0].entries.push({ id: 'code-folder', type: 'folder-ref', path: 'D:/Sample/Code' });
        return collections;
      }
      if (command === 'read_folder_children') return [
        { name: 'Source.cs', path: 'D:/Sample/Code/Source.cs', isDir: false, isText: true },
        { name: 'Nested', path: 'D:/Sample/Code/Nested', isDir: true },
      ];
      return original(command, args);
    };
  });
  await page.goto('/e2e/workspace.html');
  await page.getByRole('treeitem', { name: 'Code', exact: true }).click();
  await expect(page.getByRole('treeitem', { name: 'Source.cs', exact: true }).locator('.file-type-icon')).toHaveAttribute('data-file-icon', 'c-sharp');
  const directory = page.getByRole('treeitem', { name: 'Nested', exact: true });
  await expect(directory.locator('.file-type-icon')).toHaveCount(0);
  await expect(directory.locator('.tree-node-icon svg')).toHaveAttribute('name', 'folder');
});
