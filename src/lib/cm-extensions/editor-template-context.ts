import { Facet, type EditorState } from '@codemirror/state';
import { ensureSyntaxTree } from '@codemirror/language';
import { EditorView } from '@codemirror/view';
import type { SyntaxNode } from '@lezer/common';
import type { FileKind } from '../../shared/fileCapabilities.generated';

export const editorFileKindFacet = Facet.define<FileKind, FileKind>({
  combine: values => values[0] ?? 'markdown',
});

export function canInsertTemplateAt(state: EditorState, from: number, to: number): boolean {
  if (state.readOnly || !state.facet(EditorView.editable) || from < 0 || to < from || to > state.doc.length) return false;
  if (state.facet(editorFileKindFacet) === 'text-source') return true;
  const tree = ensureSyntaxTree(state, to, 30);
  if (!tree) return false;
  let node: SyntaxNode | null = tree.resolveInner(from, 1);
  while (node) {
    if (['FencedCode', 'IndentedCode', 'InlineCode'].includes(node.name)) return false;
    node = node.parent;
  }
  return true;
}
