import { EditorView } from '@codemirror/view';
import { listCustomTemplates } from '../../features/templates/application';
import { editorSessionKeyFacet } from './editor-session';
import { insertCustomTemplate } from '../editorCommands';
import type { Completion, CompletionContext } from '@codemirror/autocomplete';
import { canInsertTemplateAt } from './editor-template-context';
import { buildMarkdownTemplateTransaction, type MarkdownTemplate } from '../editorCommands';

const templates: Array<{ label: string; detail: string; template: MarkdownTemplate }> = [
  { label: 'heading', detail: 'Insert a level 2 heading', template: 'heading' },
  { label: 'checklist', detail: 'Insert an unchecked task', template: 'checklist' },
  { label: 'table', detail: 'Insert a two-column table', template: 'table' },
  { label: 'code', detail: 'Insert a fenced code block', template: 'code' },
  { label: 'chart', detail: 'Insert a Markdown chart block', template: 'chart' },
  ...(['bar', 'line', 'area', 'pie', 'doughnut'] as const).map(kind => ({
    label: `chart-${kind}`, detail: `Insert a ${kind} chart`, template: `chart-${kind}` as MarkdownTemplate,
  })),
];

function slashQuery(context: CompletionContext) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  // A URL/path or // code comment is not a slash-command trigger.
  const match = /(?:^|\s)\/(?!\/)([^\r\n]*)$/u.exec(before);
  if (!match) return null;
  const from = line.from + match.index + match[0].indexOf('/');
  if (!canInsertTemplateAt(context.state, from, context.pos)) return null;
  return { from, query: match[1].toLowerCase() };
}

export function slashTemplateCompletionSource(context: CompletionContext) {
  const request = slashQuery(context);
  if (!request) return null;
  const { from, query } = request;
  const options: Completion[] = templates
    .filter(({ label }) => label.startsWith(query))
    .map(({ label, detail, template }, index) => ({
      label, displayLabel: `/${label}`, boost: 50 - index,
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
  const request = slashQuery(context);
  if (!request) return null;
  const { from } = request;
  const namespace = /^template(?:[:\s]+(.*)|$)/i.exec(request.query);
  // A partially typed namespace discovers saved names as well as direct prefixes.
  const namespacePrefix = 'template'.startsWith(request.query);
  const query = namespace ? namespace[1] ?? '' : namespacePrefix ? '' : request.query;
  const session = context.state.facet(editorSessionKeyFacet);
  try {
    const entries = await listCustomTemplates();
    if (context.aborted) return null;
    return { from, filter: false, options: entries.filter(item => item.name.toLowerCase().startsWith(query)).map(item => ({
      label: `template:${item.name}`, displayLabel: item.name, detail: 'Saved template', type: 'text',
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
