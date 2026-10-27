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
  await page.getByRole('button', { name: 'Quick Notes', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Quick Notes', exact: true });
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
  await dialog.getByRole('button', { name: 'Rename', exact: true }).click();
  await dialog.getByRole('textbox', { name: 'Quick Note title' }).fill('Manual title');
  await dialog.getByRole('button', { name: 'Save name', exact: true }).click();
  await expect(dialog.getByRole('heading', { level: 3, name: 'Manual title', exact: true })).toBeVisible();
  await editor.focus(); await page.keyboard.press('Control+a'); await page.keyboard.insertText('Changed body');
  await dialog.getByRole('button', { name: 'Save now', exact: true }).click();
  await expect.poll(async () => (await nativeNotes(page))[0].title).toBe('Manual title');
  await dialog.getByRole('button', { name: 'Use first line as title' }).click();
  await expect(dialog.getByRole('heading', { level: 3, name: 'Changed body', exact: true })).toBeVisible();
  await page.screenshot({ path: `artifacts/task125/quick-notes-${theme}.png` });
  await dialog.getByRole('button', { name: 'Close Quick Notes' }).click();
  await expect(dialog).toHaveCount(0); await expect(page.getByRole('button', { name: 'Quick Notes', exact: true })).toBeFocused();
  const first = (await nativeNotes(page))[0].id;
  await open(page); await expect.poll(() => source(page)).toBe(''); expect((await nativeNotes(page))).toHaveLength(2);
  await showLibrary(page); await page.locator(`.quick-notes-note[data-note-id="${first}"]`).click(); await expect.poll(() => source(page)).toBe('Changed body');
});
test('Quick Notes work with no collection and preserve the main editor draft/selection/history', async ({ page }) => {
  await mount(page);
  const main = page.locator('.editor-workspace .cm-content'); await main.focus(); await page.keyboard.press('Control+End'); await page.keyboard.type(' MAIN EDIT');
  const before = await source(page, '.editor-workspace .cm-content');
  await open(page); await page.keyboard.insertText('Quick content');
  await page.getByRole('button', { name: 'Close Quick Notes' }).click();
  expect(await source(page, '.editor-workspace .cm-content')).toBe(before);
  await main.focus(); await page.keyboard.press('Control+z'); await expect.poll(() => source(page, '.editor-workspace .cm-content')).toBe(mainText);
  await page.reload();
  await open(page); const first = (await nativeNotes(page)).find(note => note.content === 'Quick content')!;
  await showLibrary(page); await page.locator(`.quick-notes-note[data-note-id="${first.id}"]`).click(); await expect.poll(() => source(page)).toBe('Quick content');
  const commands = await page.evaluate(() => (window as unknown as { __workspaceCommands: string[] }).__workspaceCommands);
  expect(commands).not.toContain('add_entry'); expect(commands).not.toContain('apply_collection_mutation_v2');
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
  await expect(page.getByRole('dialog', { name: 'Quick Notes', exact: true })).toBeVisible();
  await expect(page.locator('.quick-note-save-status')).toContainText('Save failed');
  await page.reload(); await open(page);
  await showLibrary(page); await page.getByRole('region', { name: 'Recovered Quick Notes' }).getByRole('button').first().click();
  await expect.poll(() => source(page)).toBe('Unsaved recovery 🌱');
  await page.getByRole('button', { name: 'Save now', exact: true }).click();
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
  const bounds = await dialog.boundingBox(); expect(bounds!.width).toBeLessThan(820); expect(bounds!.height).toBeLessThan(650);
  await expect(dialog.getByRole('textbox', { name: 'Quick Note content' })).toBeFocused();
  await page.keyboard.press('Tab'); await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape'); await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Quick Notes', exact: true })).toBeFocused();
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

for (const theme of ['dark', 'light']) test(`compact default can grow and shrink by dragging in ${theme}`, async ({ page }) => {
  await mount(page, theme); await page.setViewportSize({ width: 1280, height: 800 });
  const { dialog, editor } = await open(page);
  const initial = (await dialog.boundingBox())!;
  expect(initial.width).toBeCloseTo(320, 0); expect(initial.height).toBeCloseTo(400, 0);
  await expect(page.getByRole('complementary', { name: 'Quick Notes library' })).toHaveCount(0);
  await page.keyboard.insertText('Small capture 🌱');
  await page.screenshot({ path: `artifacts/task127/default-${theme}.png` });
  const resize = async (dx: number, dy: number) => {
    const before = (await dialog.boundingBox())!;
    await page.mouse.move(before.x + before.width - 3, before.y + before.height - 3);
    await page.mouse.down(); await page.mouse.move(before.x + before.width - 3 + dx, before.y + before.height - 3 + dy, { steps: 12 }); await page.mouse.up();
    return (await dialog.boundingBox())!;
  };
  const large = await resize(200, 150);
  expect(large.width).toBeGreaterThan(initial.width + 100); expect(large.height).toBeGreaterThan(initial.height + 70);
  const small = await resize(-160, -100);
  expect(small.width).toBeLessThan(large.width - 70); expect(small.height).toBeLessThan(large.height - 40);
  expect(await source(page)).toBe('Small capture 🌱');
  await page.screenshot({ path: `artifacts/task127/compact-${theme}.png` });
  await showLibrary(page); await page.locator('.quick-notes-note').first().click(); await expect(editor).toBeFocused();
  await page.setViewportSize({ width: 360, height: 520 });
  const narrow = (await dialog.boundingBox())!;
  expect(narrow.width).toBeLessThanOrEqual(328); expect(narrow.x).toBeGreaterThanOrEqual(0);
  await expect(dialog.getByRole('button', { name: 'Close Quick Notes' })).toBeInViewport();
  await page.mouse.click(5, 100); await expect(dialog).toHaveCount(0);
  await page.setViewportSize({ width: 1280, height: 800 });
  await open(page); const reopened = (await dialog.boundingBox())!;
  expect(reopened.width).toBeCloseTo(320, 0); expect(reopened.height).toBeCloseTo(400, 0);
});
