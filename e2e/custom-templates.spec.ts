import { expect, test, type Page } from '@playwright/test';
import { installWorkspaceMock } from './helpers/workspaceMock';

async function mount(page: Page, content = '**literal**\n\n```js\nalert("${unchanged}")\n```', filename?: string, theme: 'dark' | 'light' = 'dark') {
  await installWorkspaceMock(page, theme, false, false, content, undefined, filename ? { [filename]: content } : undefined);
  await page.addInitScript(() => {
    type Template = { id: string; name: string; content: string; revision: number };
    type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
    const native = (window as unknown as { __TAURI_INTERNALS__: { invoke: Invoke } }).__TAURI_INTERNALS__;
    const original = native.invoke;
    const read = (): Template[] => JSON.parse(sessionStorage.getItem('template-fixture') ?? '[]');
    const write = (items: Template[]) => sessionStorage.setItem('template-fixture', JSON.stringify(items));
    native.invoke = async (command, args = {}) => {
      const items = read();
      if (command === 'list_custom_templates') return items;
      if (command === 'create_custom_template') {
        const existing = items.find(item => item.name.toLowerCase() === String(args.name).toLowerCase());
        if (existing) return { kind: 'conflict', existing };
        const template = { id: crypto.randomUUID(), name: String(args.name), content: String(args.content), revision: 1 };
        write([...items, template]); return { kind: 'created', template };
      }
      if (command === 'overwrite_custom_template' || command === 'update_custom_template') {
        const item = items.find(item => item.id === (args.targetId ?? args.id));
        if (!item) return { kind: 'notFound', id: args.targetId ?? args.id };
        if (item.revision !== args.expectedRevision) return { kind: 'stale', current: item };
        item.content = String(args.content); item.revision++; write(items); return { kind: 'updated', template: item };
      }
      if (command === 'rename_custom_template') {
        const item = items.find(item => item.id === args.id)!;
        if (item.revision !== args.expectedRevision) return { kind: 'stale', current: item };
        const target = items.find(other => other.id !== item.id && other.name.toLowerCase() === String(args.newName).toLowerCase());
        if (target) return { kind: 'conflict', source: item, target };
        item.name = String(args.newName); item.revision++; write(items); return { kind: 'renamed', template: item };
      }
      if (command === 'replace_custom_template_from_rename') {
        const source = items.find(item => item.id === args.sourceId)!;
        const target = items.find(item => item.id === args.targetId)!;
        if (source.revision !== args.expectedSourceRevision) return { kind: 'staleSource', current: source };
        if (target.revision !== args.expectedTargetRevision) return { kind: 'staleTarget', current: target };
        target.content = source.content; target.revision++; write(items.filter(item => item.id !== source.id));
        return { kind: 'replaced', template: target };
      }
      if (command === 'delete_custom_template') {
        const item = items.find(item => item.id === args.id)!;
        if (item.revision !== args.expectedRevision) return { kind: 'stale', current: item };
        write(items.filter(other => other.id !== item.id)); return { kind: 'deleted', id: item.id };
      }
      return original(command, args);
    };
  });
  await page.goto('/e2e/workspace.html');
  await expect(page.locator('.cm-content')).toBeVisible();
  await page.getByRole('button', { name: 'Source', exact: true }).click();
}
async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('tab', { name: 'Templates', exact: true }).click();
  await expect(page.getByLabel('Template name')).toBeEnabled();
}
async function create(page: Page, name: string, content: string) {
  await page.getByRole('button', { name: 'New template', exact: true }).click();
  await page.getByLabel('Template name').fill(name);
  await page.getByLabel('Template source', { exact: true }).fill(content);
  await page.getByRole('button', { name: 'Save template', exact: true }).click();
  await expect(page.locator('.template-list').getByRole('button', { name, exact: true })).toBeVisible();
}

test('real Markdown selection is saved verbatim without document or selection edits; cancel and empty selection are safe', async ({ page }) => {
  const source = '**literal**\n\n```js\nalert("${unchanged}")\n```';
  await mount(page, source);
  const editor = page.locator('.cm-content');
  await editor.click(); await page.keyboard.press('Control+Home');
  await editor.click({ button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Save selection as new template' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await editor.focus(); await page.keyboard.press('Control+a');
  const selection = await editor.evaluate(element => {
    const view = (element as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view;
    return { anchor: view.state.selection.main.anchor, head: view.state.selection.main.head };
  });
  await editor.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Save selection as new template' }).click();
  await expect(page.getByRole('dialog', { name: 'Save selection as new template', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  expect(await editor.evaluate(element => {
    const view = (element as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view;
    return { anchor: view.state.selection.main.anchor, head: view.state.selection.main.head };
  })).toEqual(selection);
  await expect.poll(() => editor.locator('.cm-line').allTextContents().then(lines => lines.join('\n'))).toBe(source);
  await editor.click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Save selection as new template' }).click();
  await page.getByLabel('Template name').fill('Literal');
  await page.getByRole('button', { name: 'Save template', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Save selection as new template', exact: true })).toHaveCount(0);
  expect(await page.evaluate(() => JSON.parse(sessionStorage.getItem('template-fixture')!)[0].content)).toBe(source);
  await expect.poll(() => editor.locator('.cm-line').allTextContents().then(lines => lines.join('\n'))).toBe(source);
});

test('global library CRUD, collision cancel/confirm and revision stale rejection', async ({ page }) => {
  await mount(page); await openSettings(page);
  await create(page, 'Meeting', 'old'); await create(page, 'Draft', '**source**');
  await page.getByRole('button', { name: 'Draft', exact: true }).click();
  await page.getByLabel('Template name').fill('MEETING');
  await page.getByRole('button', { name: 'Rename template' }).click();
  let dialog = page.getByRole('dialog', { name: 'Replace existing template?' });
  await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(page.locator('.template-list button')).toHaveCount(2);
  await page.getByRole('button', { name: 'Rename template' }).click();
  await dialog.getByRole('button', { name: 'Confirm replacement' }).click();
  await expect(page.locator('.template-list button')).toHaveCount(1);
  await page.getByRole('button', { name: 'Meeting', exact: true }).click();
  await expect(page.getByLabel('Template source', { exact: true })).toHaveValue('**source**');
  await page.getByRole('button', { name: 'New template' }).click();
  await page.getByLabel('Template name').fill('meeting'); await page.getByLabel('Template source', { exact: true }).fill('replacement');
  await page.getByRole('button', { name: 'Save template', exact: true }).click();
  await expect(dialog).toBeVisible();
  await page.evaluate(() => { const items = JSON.parse(sessionStorage.getItem('template-fixture')!); items[0].revision++; items[0].content = 'external'; sessionStorage.setItem('template-fixture', JSON.stringify(items)); });
  await dialog.getByRole('button', { name: 'Confirm replacement' }).click();
  await expect(page.locator('.template-manager [role=alert]')).toContainText('changed or was deleted');
  await page.getByRole('button', { name: 'Save template', exact: true }).click();
  await dialog.getByRole('button', { name: 'Confirm replacement' }).click();
  await expect(page.locator('.template-list button')).toHaveCount(1);
  await page.getByRole('button', { name: 'Close settings' }).click();
  await page.reload(); await openSettings(page);
  await page.getByRole('button', { name: 'Meeting', exact: true }).click();
  await expect(page.getByLabel('Template source', { exact: true })).toHaveValue('replacement');
  await page.getByRole('button', { name: 'Delete template' }).click();
  dialog = page.getByRole('dialog', { name: 'Delete template permanently?' });
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('.template-list button')).toHaveCount(1);
  await page.getByRole('button', { name: 'Delete template' }).click();
  await dialog.getByRole('button', { name: 'Delete permanently' }).click();
  await expect(page.locator('.template-list button')).toHaveCount(0);
});

test('slash suggestions insert literal multiline content with one Undo/Redo and preserve builtins', async ({ page }) => {
  await mount(page, ''); await openSettings(page);
  const literal = '# Meeting\n\n**owner** ${literal}\n```js\nx()\n```';
  await create(page, 'Meeting Notes', literal);
  await page.getByRole('button', { name: 'Close settings' }).click();
  const editor = page.locator('.cm-content'); await editor.click();
  await page.keyboard.type('/template:MEET');
  await expect(page.getByRole('option', { name: /Meeting Notes/ })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect.poll(() => editor.locator('.cm-line').allTextContents().then(lines => lines.join('\n'))).toBe(literal);
  await page.keyboard.press('Control+z'); await expect(editor).toHaveText('/template:MEET');
  await page.keyboard.press('Control+y'); await expect.poll(() => editor.locator('.cm-line').allTextContents().then(lines => lines.join('\n'))).toBe(literal);
  await page.keyboard.press('Control+a'); await page.keyboard.type('/heading');
  await expect(page.getByRole('option', { name: /heading/ })).toBeVisible();
  await page.keyboard.press('Enter'); await expect(editor).toHaveText('## ');
  await page.screenshot({ path: 'test-results/custom-templates-editor.png' });
});


test('code files save literal selections and offer template names beside builtin slash commands', async ({ page }) => {
  const code = 'public void Start() {\n    Log("hello");\n}';
  await mount(page, code, 'Sample.cs');
  const editor = page.locator('.cm-content');
  const source = () => editor.evaluate(element => (element as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view.state.doc.toString());
  await editor.focus(); await page.keyboard.press('Control+a'); await page.keyboard.press('Shift+F10');
  await page.getByRole('menuitem', { name: 'Save selection as new template' }).click();
  await page.getByLabel('Template name').fill('Start Method');
  await page.getByRole('button', { name: 'Save template', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Save selection as new template', exact: true })).toHaveCount(0);
  await expect.poll(source).toBe(code);
  for (const trigger of ['/', '/sta', '/t', '/TEM', '/templ', '/template', '/template:STA', '/template STA']) {
    await editor.focus(); await page.keyboard.press('Control+a'); await page.keyboard.type(trigger);
    await expect(page.getByRole('option', { name: /Start Method/ })).toBeVisible();
    if (trigger === '/') await expect(page.locator('.cm-completionLabel').filter({ hasText: /^\/chart$/ })).toBeVisible();
    await page.getByRole('option', { name: /Start Method/ }).click();
    await expect.poll(source).toBe(code);
    await page.keyboard.press('Control+z'); await expect.poll(source).toBe(trigger);
    await page.keyboard.press('Control+y'); await expect.poll(source).toBe(code);
  }
  await editor.focus(); await page.keyboard.press('Control+a'); await page.keyboard.type('/chart-pie');
  await expect(page.locator('.cm-completionLabel').filter({ hasText: /^\/chart-pie$/ })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect.poll(source).toContain('type: pie');
  await expect(page.locator('.cm-source-editor')).toBeVisible();
});

for (const theme of ['dark', 'light'] as const) for (const filename of ['Note.md', 'Sample.cs']) {
  test(`slash popup follows ${theme} theme and discovers partial templates in ${filename}`, async ({ page }) => {
    await mount(page, '', filename, theme);
    await openSettings(page); await create(page, 'Meeting Notes', 'Template body');
    await page.getByRole('button', { name: 'Close settings' }).click();
    const editor = page.locator('.editor-workspace .cm-content');
    for (const trigger of ['/', '/t', '/tem', '/TEMPL', '/template', '/mee', '/template mee']) {
      await editor.click(); await expect(editor).toBeFocused();
      await page.keyboard.press('Control+a'); await page.keyboard.type(trigger, { delay: 25 });
      await expect(page.getByRole('option', { name: /Meeting Notes/ })).toBeVisible();
      if (trigger === '/') await expect(page.locator('.cm-completionLabel').filter({ hasText: /^\/chart$/ })).toBeVisible();
    }
    const popup = page.locator('.cm-tooltip-autocomplete');
    const appearance = await popup.evaluate(element => {
      const style = getComputedStyle(element);
      const probe = document.createElement('span'); element.append(probe);
      probe.style.color = 'var(--color-text-primary)'; probe.style.backgroundColor = 'var(--bg-secondary)';
      const themed = getComputedStyle(probe);
      const result = { background: style.backgroundColor, expectedBackground: themed.backgroundColor,
        color: style.color, expectedColor: themed.color,
        detailStyle: getComputedStyle(element.querySelector('.cm-completionDetail')!).fontStyle,
        listFont: getComputedStyle(element.querySelector('ul')!).fontFamily, popupFont: style.fontFamily,
        rowPadding: getComputedStyle(element.querySelector('li')!).paddingTop };
      probe.remove(); return result;
    });
    expect(appearance.background).toBe(appearance.expectedBackground);
    expect(appearance.color).toBe(appearance.expectedColor);
    expect(appearance.detailStyle).toBe('normal');
    expect(appearance.listFont).toBe(appearance.popupFont);
    expect(parseFloat(appearance.rowPadding)).toBeGreaterThanOrEqual(8);
    await page.keyboard.press('Escape'); await expect(popup).toHaveCount(0);
    await page.keyboard.press('Control+a'); await page.keyboard.type('/chart');
    await expect(page.getByRole('option', { name: /\/chart-bar/ })).toBeVisible();
    await page.screenshot({ path: `artifacts/task126/slash-${theme}-${filename}.png` });
    await page.keyboard.press('ArrowDown'); await page.keyboard.press('Enter');
    await expect.poll(() => editor.evaluate(e => (e as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view.state.doc.toString())).toContain('```chart');
  });
}
