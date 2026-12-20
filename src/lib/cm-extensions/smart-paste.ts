import { syntaxTree } from "@codemirror/language";
import { isolateHistory } from "@codemirror/commands";
import { EditorState, Extension, Transaction, type TransactionSpec } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { isCursorInFencedCode } from "./code-block-widget";
import { isHttpUrl } from "./formatting-utils";

const EXCLUDED_PASTE_NODES = new Set([
  "FencedCode",
  "CodeBlock",
  "InlineCode",
  "LinkResource",
  "URL",
  "HTMLTag",
  "HTMLBlock",
]);

function isInsideExcludedNode(state: EditorState, from: number, to: number): boolean {
  if (isCursorInFencedCode(state, from) || isCursorInFencedCode(state, to)) return true;
  const tree = syntaxTree(state);
  for (const pos of [from, to]) {
    for (const side of [-1, 1] as const) {
      let node: SyntaxNode | null = tree.resolveInner(pos, side);
      while (node) {
        if (EXCLUDED_PASTE_NODES.has(node.name)) return true;
        node = node.parent;
      }
    }
  }
  return false;
}

/**
 * When pasting an http(s) URL over a single-line non-URL selection in Markdown,
 * wrap the selected text as `[selection](url)` while keeping outer spaces outside.
 */
export function buildSmartUrlPasteSpec(
  state: EditorState,
  rawClipboardText: string
): TransactionSpec | null {
  if (state.readOnly || state.selection.ranges.length !== 1) return null;
  const { from, to } = state.selection.main;
  if (from === to) return null;

  const url = rawClipboardText.trim();
  if (!isHttpUrl(url)) return null;

  const selected = state.doc.sliceString(from, to);
  if (/[\r\n]/.test(selected)) return null;

  const leadingWs = selected.match(/^[ \t]*/)?.[0] ?? "";
  const trailingWs = selected.match(/[ \t]*$/)?.[0] ?? "";
  const inner = selected.slice(leadingWs.length, selected.length - trailingWs.length);
  if (!inner || isHttpUrl(inner) || /[[\]]/.test(inner)) return null;

  const innerFrom = from + leadingWs.length;
  const innerTo = to - trailingWs.length;
  if (isInsideExcludedNode(state, innerFrom, innerTo)) return null;

  const insert = `[${inner}](${url})`;
  return {
    changes: { from: innerFrom, to: innerTo, insert },
    selection: { anchor: innerFrom + insert.length },
    annotations: [Transaction.userEvent.of("input.paste"), isolateHistory.of("full")],
    scrollIntoView: true,
  };
}

export const smartPasteExtension: Extension = EditorView.domEventHandlers({
  paste(event, view) {
    if (view.state.readOnly || !view.state.facet(EditorView.editable)) return false;
    const text = event.clipboardData?.getData("text/plain") ?? "";
    const spec = buildSmartUrlPasteSpec(view.state, text);
    if (!spec) return false;
    event.preventDefault();
    view.dispatch(spec);
    return true;
  },
});
