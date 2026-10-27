import { editorFileKindFacet } from '../../lib/cm-extensions/editor-template-context';
import { createComponent } from 'solid-js';
import { fireEvent, render, screen, waitFor, cleanup } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { CompletionContext, type Completion } from '@codemirror/autocomplete';
import { markdown } from '@codemirror/lang-markdown';
import { history, undo, redo } from '@codemirror/commands';
import { TemplateManager } from '../../components/theme/TemplateManager';
import { customTemplateCompletionSource, slashTemplateCompletionSource } from '../../lib/cm-extensions/slash-template-autocomplete';
import { insertCustomTemplate } from '../../lib/editorCommands';
import { editorSessionKeyFacet } from '../../lib/cm-extensions/editor-session';
import type { CustomTemplate } from './application';

const api = vi.hoisted(() => ({ listCustomTemplates: vi.fn(), createCustomTemplate: vi.fn(),
  updateCustomTemplate: vi.fn(), renameCustomTemplate: vi.fn(), overwriteCustomTemplate: vi.fn(),
  replaceCustomTemplateFromRename: vi.fn(), deleteCustomTemplate: vi.fn() }));
vi.mock('./application', () => api);
const target: CustomTemplate = { id: 'target', name: 'Meeting', content: '# Old', revision: 3 };
const source: CustomTemplate = { id: 'source', name: 'Draft', content: '**literal**\n```js\nx()\n```', revision: 2 };
const views: EditorView[] = [];
function view(doc: string, readOnly = false, kind: 'markdown' | 'text-source' = 'markdown') {
  const result = new EditorView({ parent: document.body, state: EditorState.create({ doc,
    selection: { anchor: doc.length }, extensions: [editorFileKindFacet.of(kind), markdown(), history(), editorSessionKeyFacet.of('a'), EditorState.readOnly.of(readOnly)] }) });
  views.push(result); return result;
}
function manager(selectionContent?: string) {
  render(() => createComponent(TemplateManager, { selectionContent }));
}
beforeEach(() => { vi.resetAllMocks(); api.listCustomTemplates.mockResolvedValue([source, target]); });
afterEach(() => { cleanup(); views.splice(0).forEach(item => item.destroy()); });

describe('template confirmation workflow', () => {
  it('captures exact source and cancels a duplicate without invoking replacement', async () => {
    manager(source.content);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save template' }).hasAttribute('disabled')).toBe(true));
    api.createCustomTemplate.mockResolvedValue({ kind: 'conflict', existing: target });
    await fireEvent.input(screen.getByLabelText('Template name'), { target: { value: 'mEETING' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save template' }));
    await screen.findByRole('dialog', { name: 'Replace existing template?' });
    expect(api.createCustomTemplate).toHaveBeenCalledWith('mEETING', source.content);
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(api.overwriteCustomTemplate).not.toHaveBeenCalled();
  });
  it('uses displayed target revision and rejects stale confirmation without retrying', async () => {
    manager(source.content);
    api.createCustomTemplate.mockResolvedValue({ kind: 'conflict', existing: target });
    api.overwriteCustomTemplate.mockResolvedValue({ kind: 'stale', current: { ...target, revision: 4 } });
    await waitFor(() => expect(api.listCustomTemplates).toHaveBeenCalledOnce());
    await fireEvent.input(screen.getByLabelText('Template name'), { target: { value: 'meeting' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save template' }));
    await screen.findByRole('dialog');
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm replacement' }));
    await screen.findByRole('alert');
    expect(api.overwriteCustomTemplate).toHaveBeenCalledExactlyOnceWith(target.id, 3, source.content, true);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect((screen.getByLabelText('Template name') as HTMLInputElement).value).toBe('meeting');
  });
  it('rename conflict cancellation keeps both, then confirmation checks both revisions', async () => {
    manager(); await fireEvent.click(await screen.findByRole('button', { name: 'Draft' }));
    api.renameCustomTemplate.mockResolvedValue({ kind: 'conflict', source, target });
    api.replaceCustomTemplateFromRename.mockResolvedValue({ kind: 'replaced', template: target });
    await fireEvent.input(screen.getByLabelText('Template name'), { target: { value: 'meeting' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Rename template' }));
    await screen.findByRole('dialog');
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(api.replaceCustomTemplateFromRename).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Rename template' }));
    await screen.findByRole('dialog');
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm replacement' }));
    await waitFor(() => expect(api.replaceCustomTemplateFromRename).toHaveBeenCalledExactlyOnceWith('source', 2, 'target', 3, 'Meeting', true));
  });
  it('only deletes after explicit permanent-delete confirmation', async () => {
    manager(); await fireEvent.click(await screen.findByRole('button', { name: 'Meeting' }));
    api.deleteCustomTemplate.mockResolvedValue({ kind: 'deleted', id: target.id });
    await fireEvent.click(screen.getByRole('button', { name: 'Delete template' }));
    await screen.findByRole('dialog', { name: 'Delete template permanently?' });
    expect(api.deleteCustomTemplate).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Delete permanently' }));
    await waitFor(() => expect(api.deleteCustomTemplate).toHaveBeenCalledExactlyOnceWith('target', 3, true));
  });
});

describe('literal slash insertion', () => {
  it('matches names regardless of case and isolates insertion from typing Undo/Redo', async () => {
    const editor = view('Before ');
    editor.dispatch({ changes: { from: 7, insert: '/template:MEET' }, selection: { anchor: 21 }, userEvent: 'input.type' });
    const result = await customTemplateCompletionSource(new CompletionContext(editor.state, 21, false));
    expect(result?.options.map(item => item.displayLabel)).toEqual(['Meeting']);
    api.listCustomTemplates.mockResolvedValue([{ ...target, content: source.content }]);
    const option = result!.options[0];
    option.apply(editor, option as Completion, result!.from, 21);
    await waitFor(() => expect(editor.state.doc.toString()).toBe('Before ' + source.content));
    expect(undo(editor)).toBe(true); expect(editor.state.doc.toString()).toBe('Before /template:MEET');
    expect(redo(editor)).toBe(true); expect(editor.state.doc.toString()).toBe('Before ' + source.content);
  });
  it.each(['deleted', 'renamed', 'edited'])('rejects %s suggestions before acceptance', async kind => {
    const editor = view('/template:meet');
    const result = await customTemplateCompletionSource(new CompletionContext(editor.state, 14, false));
    api.listCustomTemplates.mockResolvedValue(kind === 'deleted' ? [] : [{ ...target, revision: 4, name: kind === 'renamed' ? 'Renamed' : 'Meeting' }]);
    const option = result!.options[0]; option.apply(editor, option as Completion, 0, 14);
    await waitFor(() => expect(api.listCustomTemplates).toHaveBeenCalledTimes(2));
    expect(editor.state.doc.toString()).toBe('/template:meet');
  });
  it('refuses read-only and literal code contexts', async () => {
    const readonly = view('/template:meet', true);
    expect(await customTemplateCompletionSource(new CompletionContext(readonly.state, 14, false))).toBeNull();
    const editor = view('```md\n/template:meet\n```');
    expect(await customTemplateCompletionSource(new CompletionContext(editor.state, 20, false))).toBeNull();
    expect(insertCustomTemplate(readonly, 'x', 0, 14)).toBe(false);
    expect(insertCustomTemplate(editor, 'x', 6, 20)).toBe(false);
  });
  it('fails closed inside a late fenced block in a long document', async () => {
    const prefix = 'A paragraph.\n\n'.repeat(12000);
    const editor = view(prefix + '```md\n/template:meet\n```');
    const position = prefix.length + 20;
    expect(await customTemplateCompletionSource(new CompletionContext(editor.state, position, false))).toBeNull();
    expect(insertCustomTemplate(editor, 'unsafe', prefix.length + 6, position)).toBe(false);
  });
  it('rejects an acceptance whose document changes during revalidation', async () => {
    const editor = view('/template:meet');
    const result = await customTemplateCompletionSource(new CompletionContext(editor.state, 14, false));
    let resolve!: (value: CustomTemplate[]) => void;
    api.listCustomTemplates.mockReturnValue(new Promise<CustomTemplate[]>(done => { resolve = done; }));
    const option = result!.options[0]; option.apply(editor, option as Completion, 0, 14);
    editor.dispatch({ changes: { from: 0, insert: 'changed ' } }); resolve([target]);
    await Promise.resolve();
    expect(editor.state.doc.toString()).toBe('changed /template:meet');
  });
});


describe('shared named slash menu', () => {
  it.each(['/', '/t', '/te', '/TEM', '/templ', '/templa', '/templat', '/MEET', '/template', '/template:', '/template:MEET', '/template MEET'])('lists matching saved names for %s', async trigger => {
    const editor = view(trigger);
    const result = await customTemplateCompletionSource(new CompletionContext(editor.state, trigger.length, false));
    expect(result?.options.map(option => option.displayLabel)).toContain('Meeting');
    if (trigger === '/') expect(slashTemplateCompletionSource(new CompletionContext(editor.state, 1, false))?.options.map(option => option.label)).toContain('chart');
  });
  it('keeps builtin/custom name collisions explicit and supports chart kinds', async () => {
    api.listCustomTemplates.mockResolvedValue([{ ...target, name: 'chart' }]);
    const editor = view('/chart'); const context = new CompletionContext(editor.state, 6, false);
    const builtin = slashTemplateCompletionSource(context)!;
    expect(builtin.options.map(option => option.label)).toContain('chart-pie');
    expect(builtin.options[0].label).toBe('chart');
    expect((await customTemplateCompletionSource(context))!.options[0].label).toBe('template:chart');
  });
  it('inserts literal code-file templates even where a Markdown grammar would consider a fence', async () => {
    const editor = view('```text\n/MEET\n```', false, 'text-source');
    const result = await customTemplateCompletionSource(new CompletionContext(editor.state, 13, false));
    expect(result?.options[0].displayLabel).toBe('Meeting');
    expect(insertCustomTemplate(editor, 'Console.WriteLine("${literal}");', 8, 13)).toBe(true);
    expect(editor.state.doc.toString()).toBe('```text\nConsole.WriteLine("${literal}");\n```');
    expect(undo(editor)).toBe(true); expect(editor.state.doc.toString()).toBe('```text\n/MEET\n```');
  });
  it('ignores URLs and double-slash comments and keeps code files read-only', async () => {
    for (const text of ['https://MEET', '//MEET']) {
      const editor = view(text, false, 'text-source');
      expect(await customTemplateCompletionSource(new CompletionContext(editor.state, text.length, false))).toBeNull();
    }
    const editor = view('/MEET', true, 'text-source');
    expect(await customTemplateCompletionSource(new CompletionContext(editor.state, 5, false))).toBeNull();
    expect(insertCustomTemplate(editor, 'bad', 0, 5)).toBe(false);
  });
});
