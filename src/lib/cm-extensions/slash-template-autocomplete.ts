import { EditorView } from '@codemirror/view';
import { listCustomTemplates } from '../../features/templates/application';
import { editorSessionKeyFacet } from './editor-session';
import { insertCustomTemplate } from '../editorCommands';
import type { Completion, CompletionContext } from '@codemirror/autocomplete';
import { ensureSyntaxTree, syntaxTree } from '@codemirror/language';
import type { SyntaxNode } from '@lezer/common';
import { buildMarkdownTemplateTransaction, type MarkdownTemplate } from '../editorCommands';

const templates: Array<{ label: string; detail: string; template: MarkdownTemplate }> = [
  { label: 'heading', detail: 'Insert a level 2 heading', template: 'heading' },
  { label: 'checklist', detail: 'Insert an unchecked task', template: 'checklist' },
  { label: 'table', detail: 'Insert a two-column table', template: 'table' },
  { label: 'code', detail: 'Insert a fenced code block', template: 'code' },
  { label: 'chart', detail: 'Insert a chart block', template: 'chart' },
];

export function slashTemplateCompletionSource(context: CompletionContext) {
  const line = context.state.doc.lineAt(context.pos);
  const beforeCursor = line.text.slice(0, context.pos - line.from);
  const match = beforeCursor.match(/(?:^|\s)\/[a-z-]*$/i);
  if (!match) return null;
  const slashOffset = (match.index ?? 0) + match[0].lastIndexOf('/');
  const from = line.from + slashOffset;
  let current: SyntaxNode | null = syntaxTree(context.state).resolveInner(from, -1);
  while (current) {
    if (['FencedCode', 'IndentedCode', 'InlineCode'].includes(current.name)) return null;
    current = current.parent;
  }

  const query = beforeCursor.slice(slashOffset + 1).toLowerCase();
  const options: Completion[] = templates
    .filter(({ label }) => label.startsWith(query))
    .map(({ label, detail, template }) => ({
      label,
      detail,
      type: 'keyword',
      apply(view, _completion, completionFrom, to) {
        const transaction = buildMarkdownTemplateTransaction(view, template, {
          from: completionFrom,
          to,
        });
        if (transaction) view.dispatch(transaction);
      },
    }));
  return { from, options, filter: false };
}

export async function customTemplateCompletionSource(context: CompletionContext) {
  if (context.state.readOnly || !context.state.facet(EditorView.editable)) return null;
  const line = context.state.doc.lineAt(context.pos);
  const match = /(?:^|\s)\/template:(.*)$/i.exec(line.text.slice(0, context.pos - line.from));
  if (!match) return null;
  const from = line.from + match.index + match[0].indexOf('/');
  const tree = ensureSyntaxTree(context.state, context.pos, 30);
  if (!tree) return null;
  let node: SyntaxNode | null = tree.resolveInner(from, 1);
  while (node) {
    if (['FencedCode', 'IndentedCode', 'InlineCode'].includes(node.name)) return null;
    node = node.parent;
  }
  const session = context.state.facet(editorSessionKeyFacet);
  try {
    const entries = await listCustomTemplates();
    if (context.aborted) return null;
    const query = match[1].toLowerCase();
    return { from, filter: false, options: entries.filter(item => item.name.toLowerCase().startsWith(query)).map(item => ({
      label: `template:${item.name}`, displayLabel: item.name, detail: 'Custom Markdown template', type: 'text',
      apply(view: EditorView, _completion: Completion, completionFrom: number, to: number) {
        const state = view.state;
        if (state.facet(editorSessionKeyFacet) !== session) return;
        void listCustomTemplates().then(current => {
          if (!view.dom.isConnected || view.state.doc !== state.doc || !view.state.selection.eq(state.selection)
            || view.state.facet(editorSessionKeyFacet) !== session) return;
          const live = current.find(candidate => candidate.id === item.id);
          if (!live || live.revision !== item.revision || live.name !== item.name) {
            view.dispatch({ effects: EditorView.announce.of('Template changed or was deleted. Open suggestions again.') });
            return;
          }
          insertCustomTemplate(view, live.content, completionFrom, to);
        }).catch(() => {
          if (view.dom.isConnected) view.dispatch({ effects: EditorView.announce.of('Could not load template. Try again.') });
        });
      },
    })) };
  } catch { return null; }
}
