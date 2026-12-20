import { syntaxTree } from "@codemirror/language";
import { completionStatus } from "@codemirror/autocomplete";
import { Prec, Extension, EditorState, Transaction, type TransactionSpec } from "@codemirror/state";
import { EditorView, KeyBinding, keymap } from "@codemirror/view";
import {
  copyLineDown,
  copyLineUp,
  insertNewlineAndIndent,
  isolateHistory,
  moveLineDown,
  moveLineUp,
} from "@codemirror/commands";
import { insertNewlineContinueMarkup } from '@codemirror/lang-markdown';
import { isCursorInFencedCode } from "./code-block-widget";
import { inlineFormattingAt } from './inline-formatting';
import { editorModeFacet } from './facet';
import {
  canRunFormatting,
  indentCodeSelection,
  indentListItem,
  insertMarkdownLink,
  toggleCodeBlock,
  toggleHeadingLevel,
  toggleLinePrefix,
  toggleTaskList,
  toggleWrap,
  type HeadingLevel,
} from "./formatting-utils";

const TASK_LINE_ENTER = /^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?:([ \t]+)(.*)|([ \t]*))$/;
const FENCE_OPEN_LINE = /^([ \t]{0,3})(`{3,}|~{3,})([^\r\n]*)$/;
const FENCE_CLOSE_LINE = /^[ \t]{0,3}(`{3,}|~{3,})[ \t]*$/;

function inFencedCode(view: EditorView): boolean {
  return isCursorInFencedCode(view.state, view.state.selection.main.head);
}

function inFencedCodeBody(view: EditorView): boolean {
  const state = view.state;
  const sel = state.selection.main;
  const tree = syntaxTree(state);
  for (const side of [-1, 1] as const) {
    let node = tree.resolveInner(sel.from, side);
    while (node) {
      if (node.name === "FencedCode") {
        const openLine = state.doc.lineAt(node.from).number;
        const closeLine = state.doc.lineAt(node.to).number;
        const selStartLine = state.doc.lineAt(sel.from).number;
        const selEndLine = state.doc.lineAt(sel.to > sel.from ? sel.to - 1 : sel.to).number;
        return selStartLine > openLine && selEndLine < closeLine;
      }
      if (!node.parent) break;
      node = node.parent;
    }
  }
  return false;
}

function runWhenFormattingAllowed(
  view: EditorView,
  action: (view: EditorView) => boolean
): boolean {
  if (!canRunFormatting(view)) return false;
  if (inFencedCode(view)) return false;
  return action(view);
}

interface NewlineCommandTarget {
  state: EditorState;
  dispatch: (tr: Transaction) => void;
}

function autoCloseFencedCodeOnEnter(view: EditorView): boolean {
  const state = view.state;
  if (
    state.readOnly ||
    view.composing ||
    state.selection.ranges.length !== 1 ||
    !state.selection.main.empty
  ) {
    return false;
  }

  const head = state.selection.main.head;
  const line = state.doc.lineAt(head);
  if (head !== line.to) return false;

  const match = line.text.match(FENCE_OPEN_LINE);
  if (!match) return false;
  const [, indent, fence, info] = match;
  const fenceChar = fence[0];
  if (fenceChar === "`" && info.includes("`")) return false;

  // Verify no outer fenced block is already open before this line.
  let openFence: { char: string; len: number } | null = null;
  for (let n = 1; n < line.number; n++) {
    const text = state.doc.line(n).text;
    if (openFence) {
      const close = text.match(FENCE_CLOSE_LINE);
      if (close && close[1][0] === openFence.char && close[1].length >= openFence.len) {
        openFence = null;
      }
    } else {
      const open = text.match(FENCE_OPEN_LINE);
      if (open && !(open[2][0] === "`" && open[3].includes("`"))) {
        openFence = { char: open[2][0], len: open[2].length };
      }
    }
  }
  if (openFence) return false;

  // Verify this opening fence does not already have a matching closing fence below it.
  for (let n = line.number + 1; n <= state.doc.lines; n++) {
    const text = state.doc.line(n).text;
    const close = text.match(FENCE_CLOSE_LINE);
    if (close && close[1][0] === fenceChar && close[1].length >= fence.length) {
      return false;
    }
    const laterOpen = text.match(FENCE_OPEN_LINE);
    if (laterOpen && laterOpen[3].trim().length > 0 && !(laterOpen[2][0] === "`" && laterOpen[3].includes("`"))) {
      break;
    }
  }

  const insert = `\n${indent}\n${indent}${fence}`;
  view.dispatch(
    state.update({
      changes: { from: head, to: head, insert },
      selection: { anchor: head + 1 + indent.length },
      annotations: [Transaction.userEvent.of("input"), isolateHistory.of("full")],
      scrollIntoView: true,
    })
  );
  return true;
}

function continueTaskListOnEnter(target: NewlineCommandTarget): boolean {
  const state = target.state;
  if (
    state.readOnly ||
    state.selection.ranges.length !== 1 ||
    !state.selection.main.empty
  ) {
    return false;
  }

  const head = state.selection.main.head;
  if (isCursorInFencedCode(state, head)) return false;

  const line = state.doc.lineAt(head);
  const match = line.text.match(TASK_LINE_ENTER);
  if (!match) return false;

  const [, indent, bullet, spaceAfterBullet, , spaceAfterBox, rest] = match;
  const checkboxEnd = line.from + indent.length + bullet.length + spaceAfterBullet.length + 3;
  const contentStart = checkboxEnd + (spaceAfterBox?.length ?? 0);
  const content = rest ?? "";

  if (content.trim().length === 0) {
    if (head < checkboxEnd) return false;
    target.dispatch(
      state.update({
        changes: { from: line.from, to: line.to, insert: "" },
        selection: { anchor: line.from },
        annotations: [Transaction.userEvent.of("input"), isolateHistory.of("full")],
        scrollIntoView: true,
      })
    );
    return true;
  }

  if (head < contentStart) return false;

  let cutFrom = head;
  if (state.doc.sliceString(head, line.to).trim().length === 0) {
    const beforeCursor = state.doc.sliceString(contentStart, head);
    const trailingSpaces = beforeCursor.match(/[ \t]+$/)?.[0].length ?? 0;
    cutFrom = head - trailingSpaces;
  }

  const nextPrefix = `${indent}${bullet}${spaceAfterBullet}[ ] `;
  const insert = `\n${nextPrefix}`;
  target.dispatch(
    state.update({
      changes: { from: cutFrom, to: head, insert },
      selection: { anchor: cutFrom + insert.length },
      annotations: [Transaction.userEvent.of("input"), isolateHistory.of("full")],
      scrollIntoView: true,
    })
  );
  return true;
}

function insertSoftContinuationNewline(view: EditorView): boolean {
  const state = view.state;
  if (state.readOnly || view.composing || state.selection.ranges.length !== 1) {
    return false;
  }
  const sel = state.selection.main;
  if (isCursorInFencedCode(state, sel.from)) return false;

  const line = state.doc.lineAt(sel.from);
  let continuation: string | null = null;

  const blockquote = line.text.match(/^([ \t]*(?:>[ \t]?)+)/);
  if (blockquote) {
    const raw = blockquote[1];
    continuation = raw.endsWith(">") ? `${raw} ` : raw;
  } else {
    const task = line.text.match(/^([ \t]*)([-*+][ \t]+)\[[ xX]\](?:[ \t]+|$)/);
    if (task) {
      continuation = task[1] + " ".repeat(task[2].length);
    } else {
      const list = line.text.match(/^([ \t]*)((?:[-*+]|\d+\.)[ \t]+)/);
      if (list) {
        continuation = list[1] + " ".repeat(list[2].length);
      }
    }
  }

  if (continuation === null) return false;
  const insert = `\n${continuation}`;
  view.dispatch(
    state.update({
      changes: { from: sel.from, to: sel.to, insert },
      selection: { anchor: sel.from + insert.length },
      annotations: [Transaction.userEvent.of("input"), isolateHistory.of("full")],
      scrollIntoView: true,
    })
  );
  return true;
}

function finishInlineFormattingOnEnter(view: EditorView): boolean {
  const state = view.state;
  if (state.readOnly || view.composing || state.facet(editorModeFacet) !== 'edit-render'
    || state.selection.ranges.length !== 1 || !state.selection.main.empty) return false;
  const head = state.selection.main.head;
  const line = state.doc.lineAt(head);
  const spans = inlineFormattingAt(state, head);
  // Empty emphasis pairs have no inline syntax node (**** is a rule).
  if (!spans.length && !isCursorInFencedCode(state, head)) {
    const before = state.doc.sliceString(line.from, head);
    const after = state.doc.sliceString(head, line.to);
    const openTo = head - before.match(/[\t ]*$/)![0].length;
    const closeFrom = head + after.match(/^[\t ]*/)![0].length;
    for (const marker of ['***', '**', '__', '~~', '*', '_']) {
      const from = openTo - marker.length;
      const to = closeFrom + marker.length;
      if (from < line.from || to > line.to) continue;
      if (state.doc.sliceString(from, openTo) !== marker || state.doc.sliceString(closeFrom, to) !== marker
        || (from > line.from && state.doc.sliceString(from - 1, from) === marker[0])
        || state.doc.sliceString(to, to + 1) === marker[0]
        || (state.doc.sliceString(line.from, from).match(/\\+$/)?.[0].length ?? 0) % 2) continue;
      spans.push({ name: 'StrongEmphasis', from, to, openTo, closeFrom, draft: true });
      break;
    }
  }
  const span = spans
    .filter((span) => span.name !== 'InlineCode' && span.from >= line.from
      && span.to <= line.to && head >= span.openTo && head <= span.closeFrom
      && /^[\t ]*$/.test(state.doc.sliceString(span.to, line.to))
      && [...state.doc.sliceString(head, span.to)].every((char, index) => /[\t ]/.test(char)
        || spans.some((other) => head + index >= other.closeFrom && head + index < other.to)))
    .sort((a, b) => a.from - b.from)[0];
  if (!span) return false;

  const content = state.doc.sliceString(span.openTo, head);
  const whitespace = content.match(/[\t ]*$/)![0];
  const empty = content.trim().length === 0;
  const prepared: TransactionSpec = empty ? {
    changes: { from: span.from, to: span.to, insert: '' },
    selection: { anchor: span.from },
  } : {
    changes: { from: head - whitespace.length, to: span.to,
      insert: state.doc.sliceString(head, span.to).replace(/[\t ]/g, '') + whitespace
        + state.doc.sliceString(head, span.to).replace(/[^\t ]/g, '') },
    selection: { anchor: line.to },
  };
  const intermediate = state.update(prepared).state;
  const target: NewlineCommandTarget = {
    state: intermediate,
    dispatch: (newline: Transaction) => view.dispatch(state.update(prepared, {
      changes: newline.changes, selection: newline.selection, effects: newline.effects, sequential: true,
      annotations: [Transaction.userEvent.of('input'), isolateHistory.of('full')], scrollIntoView: true,
    })),
  };
  return (
    continueTaskListOnEnter(target) ||
    insertNewlineContinueMarkup(target) ||
    insertNewlineAndIndent(target)
  );
}

function handleSmartEnter(view: EditorView): boolean {
  if (view.state.readOnly) return true;
  if (view.composing || completionStatus(view.state) === "active") return false;
  return (
    autoCloseFencedCodeOnEnter(view) ||
    finishInlineFormattingOnEnter(view) ||
    continueTaskListOnEnter(view)
  );
}

const headingBindings: KeyBinding[] = ([0, 1, 2, 3, 4, 5, 6] as HeadingLevel[]).map((level) => ({
  key: `Mod-${level}`,
  run: (view) => runWhenFormattingAllowed(view, (v) => toggleHeadingLevel(v, level)),
}));

const formattingBindings: KeyBinding[] = [
  {
    key: "Mod-b",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleWrap(v, "**", "**")),
  },
  {
    key: "Mod-i",
    run: (view) =>
      runWhenFormattingAllowed(view, (v) => toggleWrap(v, "*", "*", { singleChar: true })),
  },
  {
    key: "Mod-e",
    run: (view) =>
      runWhenFormattingAllowed(view, (v) => toggleWrap(v, "`", "`", { singleChar: true })),
  },
  {
    key: "Mod-k",
    run: (view) => runWhenFormattingAllowed(view, (v) => insertMarkdownLink(v)),
  },
  {
    key: "Mod-Enter",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleTaskList(v)),
  },
  {
    key: "Mod-`",
    run: (view) => toggleCodeBlock(view),
  },
  {
    key: "Mod-Shift-s",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleWrap(v, "~~", "~~")),
  },
  {
    key: "Mod-Shift-7",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleLinePrefix(v, "ordered")),
  },
  {
    key: "Mod-Shift-8",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleLinePrefix(v, "unordered")),
  },
  {
    key: "Mod-Shift->",
    run: (view) => runWhenFormattingAllowed(view, (v) => toggleLinePrefix(v, "blockquote")),
  },
  ...headingBindings,
];

const listIndentKeymap: KeyBinding[] = [
  {
    key: "Tab",
    run: (view) => {
      if (!canRunFormatting(view) || completionStatus(view.state) === "active") return false;
      if (inFencedCodeBody(view)) return indentCodeSelection(view, 2);
      return indentListItem(view, 2);
    },
  },
  {
    key: "Shift-Tab",
    run: (view) => {
      if (!canRunFormatting(view) || completionStatus(view.state) === "active") return false;
      if (inFencedCodeBody(view)) {
        indentCodeSelection(view, -2);
        return true;
      }
      return indentListItem(view, -2);
    },
  },
];

export const codeIndentKeymap: KeyBinding[] = [
  {
    key: "Tab",
    run: (view) => {
      if (!canRunFormatting(view) || completionStatus(view.state) === "active") return false;
      return indentCodeSelection(view, 2);
    },
  },
  {
    key: "Shift-Tab",
    run: (view) => {
      if (!canRunFormatting(view) || completionStatus(view.state) === "active") return false;
      indentCodeSelection(view, -2);
      return true;
    },
  },
];

const lineMoveKeymap: KeyBinding[] = [
  {
    key: "Alt-ArrowUp",
    preventDefault: true,
    run: (view) => {
      const moved = moveLineUp(view);
      if (moved) view.requestMeasure();
      return moved;
    },
  },
  {
    key: "Alt-ArrowDown",
    preventDefault: true,
    run: (view) => {
      const moved = moveLineDown(view);
      if (moved) view.requestMeasure();
      return moved;
    },
  },
  {
    key: "Shift-Alt-ArrowUp",
    preventDefault: true,
    run: (view) => {
      if (view.state.readOnly) return false;
      const copied = copyLineUp(view);
      if (copied) view.requestMeasure();
      return copied;
    },
  },
  {
    key: "Shift-Alt-ArrowDown",
    preventDefault: true,
    run: (view) => {
      if (view.state.readOnly) return false;
      const copied = copyLineDown(view);
      if (copied) view.requestMeasure();
      return copied;
    },
  },
];

export const formattingKeymapExtension: Extension = [
  Prec.highest(
    keymap.of([
      { key: "Enter", run: handleSmartEnter },
      { key: "Shift-Enter", run: insertSoftContinuationNewline },
    ])
  ),
  Prec.highest(keymap.of(lineMoveKeymap)),
  keymap.of(formattingBindings),
  Prec.high(keymap.of(listIndentKeymap)),
];
