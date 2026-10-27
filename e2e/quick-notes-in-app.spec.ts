import { expect, test, type Page } from '@playwright/test';
import { installWorkspaceMock } from './helpers/workspaceMock';
const storeKey = 'collectives-e2e-quick-notes';
const mainText = '# Main document\n\nKeep this draft and its history.';
async function mount(page: Page, theme = 'dark', empty = false) {
  await installWorkspaceMock(page, theme, empty, false, mainText, undefined, undefined, true);
  await page.addInitScript(key => {
    type Note = { id: string; title: string | null; content: string; revision: number; updatedAt: number; writeId: string };
    type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
    const context = window as unknown as { __TAURI_INTERNALS__: { invoke: Invoke }; __qnFailure?: string; __qnCommands: string[] };
    const original = context.__TAURI_INTERNALS__.invoke;
    context.__qnCommands = [];
    const read = (): Note[] => JSON.parse(sessionStorage.getItem(key) ?? '[]');
    const write = (notes: Note[]) => sessionStorage.setItem(key, JSON.stringify(notes));
    const title = (note: Note) => note.title?.trim() ? note.title : note.content.match(/\S[^\r\n]*/u)?.[0].trim() || 'Untitled';
    context.__TAURI_INTERNALS__.invoke = async (command, args = {}) => {
      if (command === 'plugin:window|outer_position') return { x: 120, y: 160 };
      if (command === 'plugin:window|scale_factor') return 1;
      if (command === 'plugin:window|destroy') { document.getElementById('root')!.replaceChildren(); return; }
      if (command === 'plugin:window|set_always_on_top') {
        if (context.__qnFailure === command) throw new Error('Injected window failure');
        sessionStorage.setItem('qn-topmost', String(args.value)); return;
      }
      if (!command.includes('quick_note')) return original(command, args);
      context.__qnCommands.push(command);
      const notes = read();
      if (command === 'list_quick_notes') return notes.sort((a,b) => b.updatedAt - a.updatedAt || a.id.localeCompare(b.id))
        .map(note => ({ id: note.id, title: note.title, revision: note.revision, updatedAt: note.updatedAt, displayTitle: title(note) }));
      if (command === 'read_quick_note') return notes.find(note => note.id === args.id) ?? null;
      if (context.__qnFailure === command) throw new Error('Injected storage failure');
      if (command === 'create_quick_note') {
        const note = { id: crypto.randomUUID(), title: args.title === null ? null : String(args.title), content: String(args.content), revision: 1, updatedAt: Date.now(), writeId: crypto.randomUUID() };
        write([...notes, note]); return note;
      }
      const note = notes.find(note => note.id === args.id);
      if (!note) return { kind: 'notFound', id: args.id };
      if (command === 'write_quick_note' && note.writeId === args.writeId) return { kind: 'saved', note };
      if (note.revision !== args.expectedRevision) return { kind: 'stale', current: note };
      if (command === 'delete_quick_note') {
        if (!args.confirmed) return { kind: 'confirmationRequired' };
        write(notes.filter(other => other.id !== note.id)); return { kind: 'deleted', id: note.id };
      }
      if (command === 'write_quick_note') {
        note.title = args.title === null ? null : String(args.title); note.content = String(args.content); note.revision++;
        note.updatedAt = Date.now(); note.writeId = String(args.writeId); write(notes); return { kind: 'saved', note };
      }
      throw new Error('Unknown Quick Notes command');
    };
  }, storeKey);
  await page.setViewportSize({ width: 1440, height: 950 });
  await page.goto('/e2e/workspace.html');
  await expect(page.getByRole('button', { name: 'Quick Notes', exact: true })).toBeVisible();
}
async function open(page: Page) {
  await page.goto('/e2e/workspace.html?surface=quick-notes');
  const dialog = page.getByRole('region', { name: 'Quick Notes', exact: true });
  const editor = dialog.getByRole('textbox', { name: 'Quick Note content' });
  await expect(editor).toBeFocused(); return { dialog, editor };
}
async function showLibrary(page: Page) {
  const toggle = page.getByRole('button', { name: 'Show Quick Notes library' });
  if (await toggle.getAttribute('aria-expanded') !== 'true') await toggle.click();
}
const nativeNotes = (page: Page) => page.evaluate(key => JSON.parse(sessionStorage.getItem(key) ?? '[]') as Array<{ id: string; title: string | null; content: string; revision: number }>, storeKey);
const source = (page: Page, selector = '.quick-note-cm .cm-content') => page.locator(selector).evaluate(element =>
  (element as unknown as { cmTile: { root: { view: import('@codemirror/view').EditorView } } }).cmTile.root.view.state.doc.toString());
for (const theme of ['dark', 'light']) test(`opening creates a focused blank Quick Note and title/rename persists in ${theme}`, async ({ page }) => {
  await mount(page, theme); const { dialog, editor } = await open(page);
  expect((await nativeNotes(page))).toHaveLength(1);
  await page.keyboard.insertText('\n\nÝ tưởng mới 🌱\nSecond line');
  await expect(dialog.getByRole('heading', { level: 3, name: 'Ý tưởng mới 🌱', exact: true })).toBeVisible();
  await dialog.getByRole('heading', { level: 3 }).getByRole('button').click();
  await dialog.getByRole('textbox', { name: 'Quick Note title' }).fill('Manual title');
  await page.getByRole('textbox', { name: 'Quick Note title' }).press('Enter');
  await expect(dialog.getByRole('heading', { level: 3, name: 'Manual title', exact: true })).toBeVisible();
  await editor.focus(); await page.keyboard.press('Control+a'); await page.keyboard.insertText('Changed body');
  await editor.focus(); await page.keyboard.press('Control+s');
  await expect.poll(async () => (await nativeNotes(page))[0].title).toBe('Manual title');
  await dialog.getByRole('heading', { level: 3 }).getByRole('button').click();
  await dialog.getByRole('textbox', { name: 'Quick Note title' }).fill('');
  await dialog.getByRole('textbox', { name: 'Quick Note title' }).press('Enter');
  await expect(dialog.getByRole('heading', { level: 3, name: 'Changed body', exact: true })).toBeVisible();
  await page.screenshot({ path: `artifacts/task133/quick-notes-${theme}.png` });
  await dialog.getByRole('button', { name: 'Close Quick Notes' }).click();
  await expect(dialog).toHaveCount(0);
  const first = (await nativeNotes(page))[0].id;
  await open(page); await expect.poll(() => source(page)).toBe(''); expect((await nativeNotes(page))).toHaveLength(2);
  await showLibrary(page); await page.locator(`.quick-notes-note[data-note-id="${first}"]`).click(); await expect.poll(() => source(page)).toBe('Changed body');
});
test('main launcher requests a native companion without replacing the main editor', async ({ page }) => {
  await mount(page);
  const main = page.locator('.editor-workspace .cm-content'); await main.focus(); await page.keyboard.press('Control+End'); await page.keyboard.type(' MAIN EDIT');
  const before = await source(page, '.editor-workspace .cm-content');
  await page.getByRole('button', { name: 'Quick Notes', exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { __workspaceCommands: string[] }).__workspaceCommands)).toContain('plugin:webview|create_webview_window');
  expect(await source(page, '.editor-workspace .cm-content')).toBe(before);
  await expect(page.getByRole('region', { name: 'Quick Notes', exact: true })).toHaveCount(0);
  await main.focus(); await page.keyboard.press('Control+z'); await expect.poll(() => source(page, '.editor-workspace .cm-content')).toBe(mainText);
});
test('opening without collections is ready to type immediately', async ({ page }) => {
  await mount(page, 'dark', true); await open(page); await page.keyboard.insertText('Collection-free');
  await page.getByRole('button', { name: 'Close Quick Notes' }).click();
  await expect.poll(async () => (await nativeNotes(page))[0].content).toBe('Collection-free');
});
test('delete cancel preserves the note and stale confirmation does not delete newer content', async ({ page }) => {
  await mount(page); const { dialog } = await open(page); await page.keyboard.insertText('Delete candidate');
  await dialog.getByRole('button', { name: 'Delete', exact: true }).click();
  const confirmation = page.getByRole('dialog', { name: 'Delete Quick Note permanently?' });
  await confirmation.getByRole('button', { name: 'Cancel', exact: true }).click(); expect(await nativeNotes(page)).toHaveLength(1);
  await dialog.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(confirmation).toBeVisible();
  await page.evaluate(key => { const notes = JSON.parse(sessionStorage.getItem(key)!); notes[0].content = 'Newer native'; notes[0].revision++; notes[0].writeId = crypto.randomUUID(); sessionStorage.setItem(key, JSON.stringify(notes)); }, storeKey);
  await confirmation.getByRole('button', { name: 'Delete permanently' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Review deletion again'); expect((await nativeNotes(page))[0].content).toBe('Newer native');
  await dialog.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(confirmation).toContainText('Newer native'); await confirmation.getByRole('button', { name: 'Delete permanently' }).click();
  await expect.poll(() => nativeNotes(page)).toEqual([]);
  expect(await page.evaluate(() => Object.keys(localStorage).filter(key => key.startsWith('collectives:quick-notes:recovery:')))).toEqual([]);
});
test('failed save keeps the editor open and recovery text survives a reload', async ({ page }) => {
  await mount(page); await open(page);
  await page.evaluate(() => { (window as unknown as { __qnFailure: string }).__qnFailure = 'write_quick_note'; });
  await page.keyboard.insertText('Unsaved recovery 🌱');
  await page.getByRole('button', { name: 'Close Quick Notes' }).click();
  await expect(page.getByRole('region', { name: 'Quick Notes', exact: true })).toBeVisible();
  await expect(page.locator('.quick-note-save-status')).toContainText('Save failed');
  await open(page);
  await showLibrary(page); await page.getByRole('region', { name: 'Recovered Quick Notes' }).getByRole('button').first().click();
  await expect.poll(() => source(page)).toBe('Unsaved recovery 🌱');
  await page.getByRole('textbox', { name: 'Quick Note content' }).focus(); await page.keyboard.press('Control+s');
  await expect.poll(async () => (await nativeNotes(page)).some(note => note.content === 'Unsaved recovery 🌱')).toBe(true);
});

test('keyboard dismissal, rapid switching and a compact panel remain usable', async ({ page }) => {
  await mount(page); await page.setViewportSize({ width: 820, height: 650 });
  const { dialog } = await open(page); await page.keyboard.insertText('First rapid note');
  const first = (await nativeNotes(page))[0].id;
  await dialog.getByRole('button', { name: 'New Quick Note', exact: true }).click();
  await expect(dialog.getByRole('textbox', { name: 'Quick Note content' })).toBeFocused();
  await page.keyboard.insertText('Second rapid note');
  await showLibrary(page); await page.locator(`.quick-notes-note[data-note-id="${first}"]`).click();
  await expect.poll(() => source(page)).toBe('First rapid note');
  expect((await nativeNotes(page)).some(note => note.content === 'Second rapid note')).toBe(true);
  const bounds = await dialog.boundingBox(); expect(bounds!.width).toBe(820); expect(bounds!.height).toBe(650);
  await expect(dialog.getByRole('textbox', { name: 'Quick Note content' })).toBeFocused();
  await page.keyboard.press('Tab'); await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape'); await expect(dialog).toHaveCount(0);

});

test('Escape closes a completion before dismissing the Quick Notes panel', async ({ page }) => {
  await mount(page); const { dialog } = await open(page);
  await page.keyboard.type('/chart', { delay: 40 });
  await expect(page.locator('.cm-tooltip-autocomplete')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.cm-tooltip-autocomplete')).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape'); await expect(dialog).toHaveCount(0);
});

for (const theme of ['dark', 'light']) test(`companion fills its own native surface and exposes movable/pin settings in ${theme}`, async ({ page }) => {
  await mount(page, theme); await page.setViewportSize({ width: 320, height: 400 });
  const { dialog, editor } = await open(page);
  const bounds = (await dialog.boundingBox())!;
  expect(bounds.width).toBeCloseTo(320, 0); expect(bounds.height).toBeCloseTo(400, 0);
  await expect(dialog.locator('.quick-notes-header img')).toHaveCount(0);
  await expect(dialog.getByRole('heading', { name: 'Quick Notes', exact: true })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Save now', exact: true })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Minimize Quick Notes' })).toHaveCount(0);
  await expect(dialog.locator('.quick-notes-header button')).toHaveCount(3);
  const deleteBounds = (await dialog.getByRole('button', { name: 'Delete', exact: true }).boundingBox())!;
  expect(deleteBounds.x).toBeLessThan(25); expect(deleteBounds.y).toBeGreaterThan(350);
  const surfaces = await dialog.evaluate(element => {
    const header = getComputedStyle(element.querySelector('.quick-notes-header')!);
    const footer = getComputedStyle(element.querySelector('.quick-notes-footer')!);
    return { background: header.backgroundColor, headerBorder: header.borderBottomWidth, footerBorder: footer.borderTopWidth };
  });
  expect(surfaces).toEqual({ background: 'rgba(0, 0, 0, 0)', headerBorder: '0px', footerBorder: '0px' });
  const plus = dialog.getByRole('button', { name: 'New Quick Note', exact: true });
  expect((await plus.boundingBox())!.x).toBeLessThan(20);
  expect(await plus.evaluate(element => getComputedStyle(element).cursor)).toBe('pointer');
  expect(await dialog.locator('.quick-notes-drag-title').evaluate(element => getComputedStyle(element).cursor)).toBe('grab');
  expect(await editor.evaluate(element => getComputedStyle(element).cursor)).toBe('text');
  await page.keyboard.insertText('Companion capture 🌱');
  const caret = dialog.locator('.cm-cursor').first(); await caret.waitFor({ state: 'attached' });
  const caretStyle = await caret.evaluate(element => {
    const probe = document.createElement('span'); probe.style.color = 'var(--color-text-primary)'; element.parentElement!.append(probe);
    const result = { color: getComputedStyle(element).borderLeftColor, expected: getComputedStyle(probe).color, width: parseFloat(getComputedStyle(element).borderLeftWidth) };
    probe.remove(); return result;
  });
  expect(caretStyle.color).toBe(caretStyle.expected); expect(caretStyle.width).toBeGreaterThan(0);
  await expect(dialog.locator('.quick-note-save-status')).toHaveText('Saved');
  await page.evaluate(key => {
    const notes = JSON.parse(sessionStorage.getItem(key)!);
    const earlier = Array.from({ length: 7 }, (_, index) => ({ id: crypto.randomUUID(), title: null, content: `Quick thought ${index + 1}`, revision: 1, updatedAt: Date.now() - 5000 - index, writeId: crypto.randomUUID() }));
    sessionStorage.setItem(key, JSON.stringify([...notes, ...earlier]));
  }, storeKey);
  await showLibrary(page);
  const library = page.getByRole('complementary', { name: 'Quick Notes library' });
  await expect(library.locator('.quick-notes-note')).toHaveCount(8);
  const libraryBounds = (await library.boundingBox())!;
  expect(libraryBounds.width).toBeGreaterThan(290); expect(libraryBounds.x).toBeLessThan(3);
  expect(await library.evaluate(element => getComputedStyle(element).boxShadow)).toBe('none');
  expect(await library.evaluate(element => getComputedStyle(element).backgroundColor)).toBe(await dialog.evaluate(element => getComputedStyle(element).backgroundColor));
  await expect(editor).not.toBeVisible();
  await page.screenshot({ path: `artifacts/task133/library-${theme}.png` });
  await library.locator('.quick-notes-note').first().click(); await expect(editor).toBeFocused();
  await dialog.locator('.quick-notes-drag-title').hover();
  await page.mouse.down(); await page.mouse.up();
  await expect.poll(() => page.evaluate(() => (window as unknown as { __workspaceCommands: string[] }).__workspaceCommands)).toContain('plugin:window|start_dragging');
  const pin = page.getByRole('checkbox', { name: 'Always on top' });
  await expect(pin).toBeInViewport();
  await expect(page.getByRole('button', { name: 'Quick Notes settings' })).toHaveCount(0);
  const pinBounds = (await pin.locator('..').boundingBox())!;
  expect(pinBounds.y).toBeGreaterThan(350); expect(pinBounds.x + pinBounds.width).toBeGreaterThan(290);
  await pin.check(); await expect.poll(() => page.evaluate(() => sessionStorage.getItem('qn-topmost'))).toBe('true');
  await page.screenshot({ path: `artifacts/task133/companion-${theme}.png` });
  await dialog.getByRole('button', { name: 'Close Quick Notes' }).click(); await expect(dialog).toHaveCount(0);
  await open(page);
  await expect(page.getByRole('checkbox', { name: 'Always on top' })).toBeChecked();
  await pin.uncheck(); await expect.poll(() => page.evaluate(() => sessionStorage.getItem('qn-topmost'))).toBe('false');
  await expect(editor).toBeVisible();
});

test('failed native pin change rolls the checkbox back without persisting a new preference', async ({ page }) => {
  await mount(page); const { dialog } = await open(page);
  await page.evaluate(() => { (window as unknown as { __qnFailure: string }).__qnFailure = 'plugin:window|set_always_on_top'; });
  await page.getByRole('checkbox', { name: 'Always on top' }).click();
  await expect(page.getByRole('checkbox', { name: 'Always on top' })).not.toBeChecked();
  await expect(dialog.getByRole('alert')).toContainText('Could not change Always on top');
  expect(await page.evaluate(() => localStorage.getItem('collectives:quick-notes:always-on-top:v1'))).toBe(null);
});

test('inline title Escape cancels, blur saves once and an empty name restores the derived title', async ({ page }) => {
  await mount(page); const { dialog, editor } = await open(page);
  await page.keyboard.insertText('Derived title');
  await expect(dialog.locator('.quick-note-save-status')).toContainText('Saved');
  const titleButton = () => dialog.getByRole('heading', { level: 3 }).getByRole('button');
  await titleButton().focus(); await page.keyboard.press('Enter');
  const input = dialog.getByRole('textbox', { name: 'Quick Note title' }); await expect(input).toBeFocused();
  await input.fill('Cancelled title');
  await input.dispatchEvent('keydown', { key: 'Escape', isComposing: true }); await expect(input).toBeVisible();
  await input.press('Escape');
  await expect(titleButton()).toHaveText('Derived title'); await expect(dialog).toBeVisible();
  expect((await nativeNotes(page))[0].title).toBe(null);
  const writes = () => page.evaluate(() => (window as unknown as { __qnCommands: string[] }).__qnCommands.filter(command => command === 'write_quick_note').length);
  const before = await writes();
  await titleButton().click(); await input.fill('Blur saved title'); await editor.focus();
  await expect(titleButton()).toHaveText('Blur saved title');
  expect((await nativeNotes(page))[0].title).toBe('Blur saved title'); expect(await writes()).toBe(before + 1);
  await titleButton().click(); await input.fill(''); await input.press('Enter');
  await expect(titleButton()).toHaveText('Derived title'); expect((await nativeNotes(page))[0].title).toBe(null);
});
