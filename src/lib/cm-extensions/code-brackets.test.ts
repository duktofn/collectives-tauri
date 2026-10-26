import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorState } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { undo, redo } from '@codemirror/commands';
import { getBaseExtensionsForFile, getExtensionsForMode } from './markdown-mode';
const views: EditorView[] = [];
function codeView(doc = '', readOnly = false) {
  const view = new EditorView({ parent: document.body, state: EditorState.create({ doc,
    selection: { anchor: doc.length }, extensions: [getBaseExtensionsForFile('text-source', 'Example.txt'), getExtensionsForMode(readOnly ? 'view' : 'edit-source', 'text-source')] }) });
  views.push(view); return view;
}
function input(view: EditorView, text: string) {
  const { from, to } = view.state.selection.main;
  const transaction = () => view.state.update(view.state.replaceSelection(text), { userEvent: 'input.type' });
  const handled = view.state.facet(EditorView.inputHandler).some(handler => handler(view, from, to, text, transaction));
  if (!handled && !view.state.readOnly) view.dispatch(transaction());
  return handled;
}
afterEach(() => { views.splice(0).forEach(view => view.destroy()); vi.restoreAllMocks(); });
describe('code-mode bracket input', () => {
  it.each([['(', ')'], ['[', ']'], ['{', '}'], ['"', '"'], ["'", "'"]])('pairs %s and overtypes %s', (open, close) => {
    const view = codeView(); expect(input(view, open)).toBe(true);
    expect(view.state.doc.toString()).toBe(open + close); expect(view.state.selection.main.head).toBe(1);
    expect(input(view, close)).toBe(true); expect(view.state.doc.toString()).toBe(open + close);
    expect(view.state.selection.main.head).toBe(2);
  });
  it('wraps selected code and preserves Undo/Redo', () => {
    const view = codeView('selected'); view.dispatch({ selection: { anchor: 0, head: 8 } });
    input(view, '('); expect(view.state.doc.toString()).toBe('(selected)');
    expect(view.state.selection.main.from).toBe(1); expect(view.state.selection.main.to).toBe(9);
    expect(undo(view)).toBe(true); expect(view.state.doc.toString()).toBe('selected');
    expect(redo(view)).toBe(true); expect(view.state.doc.toString()).toBe('(selected)');
  });
  it('deletes an empty pair with Backspace', () => {
    const view = codeView(); input(view, '{');
    const backspace = view.state.facet(keymap).flat().find(binding => binding.key === 'Backspace')!.run!;
    expect(backspace(view)).toBe(true); expect(view.state.doc.toString()).toBe('');
  });
  it('does not treat code operators as Markdown formatting markers', () => {
    const view = codeView(); for (const text of ['*', '_', '~']) expect(input(view, text)).toBe(false);
    expect(view.state.doc.toString()).toBe('*_~');
  });
  it('leaves read-only views unchanged', () => {
    const view = codeView('code', true);
    expect(input(view, '(')).toBe(false); expect(view.state.doc.toString()).toBe('code');
  });
  it('does not pair intermediate composition input', () => {
    const view = codeView(); vi.spyOn(view, 'compositionStarted', 'get').mockReturnValue(true);
    expect(input(view, '(')).toBe(false); expect(view.state.doc.toString()).toBe('(');
  });
});
