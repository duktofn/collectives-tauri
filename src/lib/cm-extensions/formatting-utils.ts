import { EditorState, TransactionSpec } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

export type LinePrefixKind = "ordered" | "unordered" | "blockquote";
export type HeadingLevel = 0 | 1 | 2 | 3 | 4 | 5 | 6;

const LIST_LINE = /^(\s*)([-*+]|\d+\.)\s/;
const TASK_LIST_LINE = /^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?=[ \t]|$)/;
const ORDERED_PREFIX = /^(\s*)(\d+\.\s)/;
const UNORDERED_PREFIX = /^(\s*)([-*+]\s)/;
const BLOCKQUOTE_PREFIX = /^(\s*)(>\s?)/;
const HEADING_PREFIX = /^#{1,6}(?:[ \t]+|$)/;

export function isListLine(text: string): boolean {
  return LIST_LINE.test(text);
}

export function isTaskListLine(text: string): boolean {
  return TASK_LIST_LINE.test(text);
}

export function isHttpUrl(text: string): boolean {
  if (!/^https?:\/\/\S+$/i.test(text)) return false;
  try {
    const parsed = new URL(text);
    return (parsed.protocol === "http:" || parsed.protocol === "https:") && parsed.hostname.length > 0;
  } catch {
    return false;
  }
}

function prefixRegex(kind: LinePrefixKind): RegExp {
  switch (kind) {
    case "ordered":
      return ORDERED_PREFIX;
    case "unordered":
      return UNORDERED_PREFIX;
    case "blockquote":
      return BLOCKQUOTE_PREFIX;
  }
}

function prefixInsert(kind: LinePrefixKind, index = 1): string {
  switch (kind) {
    case "ordered":
      return `${index}. `;
    case "unordered":
      return "- ";
    case "blockquote":
      return "> ";
  }
}

export interface WrapOptions {
  /** For single-char markers like italic * — avoid matching ** bold. */
  singleChar?: boolean;
}

function countMarkerRunBackward(doc: EditorState["doc"], pos: number, marker: string): number {
  let count = 0;
  let cursor = pos;
  while (cursor >= marker.length && doc.sliceString(cursor - marker.length, cursor) === marker) {
    count += 1;
    cursor -= marker.length;
  }
  return count;
}

function countMarkerRunForward(doc: EditorState["doc"], pos: number, marker: string): number {
  let count = 0;
  let cursor = pos;
  while (cursor + marker.length <= doc.length && doc.sliceString(cursor, cursor + marker.length) === marker) {
    count += 1;
    cursor += marker.length;
  }
  return count;
}

function countStringLeading(text: string, marker: string): number {
  let count = 0;
  let index = 0;
  while (index + marker.length <= text.length && text.slice(index, index + marker.length) === marker) {
    count += 1;
    index += marker.length;
  }
  return count;
}

function countStringTrailing(text: string, marker: string): number {
  let count = 0;
  let index = text.length;
  while (index - marker.length >= 0 && text.slice(index - marker.length, index) === marker) {
    count += 1;
    index -= marker.length;
  }
  return count;
}

export function isWrappedBy(
  doc: EditorState["doc"],
  from: number,
  to: number,
  open: string,
  close: string,
  options?: WrapOptions
): boolean {
  if (from < open.length || to + close.length > doc.length) return false;
  if (doc.sliceString(from - open.length, from) !== open) return false;
  if (doc.sliceString(to, to + close.length) !== close) return false;

  if (options?.singleChar) {
    const openRun = countMarkerRunBackward(doc, from, open);
    const closeRun = countMarkerRunForward(doc, to, close);
    if (openRun % 2 === 0 || closeRun % 2 === 0) {
      return false;
    }
  }

  return true;
}

export function isEmptyPairAt(
  doc: EditorState["doc"],
  pos: number,
  open: string,
  close: string
): boolean {
  return (
    pos >= open.length &&
    pos + close.length <= doc.length &&
    doc.sliceString(pos - open.length, pos) === open &&
    doc.sliceString(pos, pos + close.length) === close
  );
}

function isSelectionSelfWrapped(
  selected: string,
  open: string,
  close: string,
  options?: WrapOptions
): boolean {
  if (selected.length <= open.length + close.length) return false;
  if (!selected.startsWith(open) || !selected.endsWith(close)) return false;
  if (options?.singleChar) {
    const leading = countStringLeading(selected, open);
    const trailing = countStringTrailing(selected, close);
    if (leading % 2 === 0 || trailing % 2 === 0) return false;
  }
  return true;
}

export function buildToggleWrapSpec(
  state: EditorState,
  open: string,
  close: string,
  options?: WrapOptions
): TransactionSpec | null {
  const { from, to } = state.selection.main;

  if (from === to) {
    if (isEmptyPairAt(state.doc, from, open, close)) {
      return {
        changes: [
          { from: from - open.length, to: from, insert: "" },
          { from: from, to: from + close.length, insert: "" },
        ],
        selection: { anchor: from - open.length },
      };
    }

    return {
      changes: { from, to, insert: open + close },
      selection: { anchor: from + open.length },
    };
  }

  if (isWrappedBy(state.doc, from, to, open, close, options)) {
    return {
      changes: [
        { from: from - open.length, to: from, insert: "" },
        { from: to, to: to + close.length, insert: "" },
      ],
      selection: { anchor: from - open.length, head: to - open.length },
    };
  }

  const rawSelected = state.doc.sliceString(from, to);
  if (isSelectionSelfWrapped(rawSelected, open, close, options)) {
    return {
      changes: [
        { from, to: from + open.length, insert: "" },
        { from: to - close.length, to, insert: "" },
      ],
      selection: { anchor: from, head: to - open.length - close.length },
    };
  }

  // Keep leading/trailing horizontal spaces outside the formatting markers so Markdown stays valid.
  const hasNonSpace = rawSelected.trim().length > 0;
  const leadingWs = hasNonSpace ? (rawSelected.match(/^[ \t]*/)?.[0] ?? "") : "";
  const trailingWs = hasNonSpace ? (rawSelected.match(/[ \t]*$/)?.[0] ?? "") : "";
  const innerFrom = from + leadingWs.length;
  const innerTo = to - trailingWs.length;
  const inner = state.doc.sliceString(innerFrom, innerTo);

  if (innerFrom !== from || innerTo !== to) {
    if (isWrappedBy(state.doc, innerFrom, innerTo, open, close, options)) {
      return {
        changes: [
          { from: innerFrom - open.length, to: innerFrom, insert: "" },
          { from: innerTo, to: innerTo + close.length, insert: "" },
        ],
        selection: { anchor: innerFrom - open.length, head: innerTo - open.length },
      };
    }
    if (isSelectionSelfWrapped(inner, open, close, options)) {
      return {
        changes: [
          { from: innerFrom, to: innerFrom + open.length, insert: "" },
          { from: innerTo - close.length, to: innerTo, insert: "" },
        ],
        selection: { anchor: innerFrom, head: innerTo - open.length - close.length },
      };
    }
  }

  return {
    changes: { from: innerFrom, to: innerTo, insert: open + inner + close },
    selection: { anchor: innerFrom + open.length, head: innerFrom + open.length + inner.length },
  };
}

export function toggleWrap(
  view: EditorView,
  open: string,
  close: string,
  options?: WrapOptions
): boolean {
  const spec = buildToggleWrapSpec(view.state, open, close, options);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

export function buildInsertLinkSpec(state: EditorState): TransactionSpec {
  const { from, to } = state.selection.main;
  if (from === to) {
    return {
      changes: { from, to, insert: "[]()" },
      selection: { anchor: from + 1 },
    };
  }

  const rawSelected = state.doc.sliceString(from, to);
  const hasNonSpace = rawSelected.trim().length > 0;
  const leadingWs = hasNonSpace ? (rawSelected.match(/^[ \t]*/)?.[0] ?? "") : "";
  const trailingWs = hasNonSpace ? (rawSelected.match(/[ \t]*$/)?.[0] ?? "") : "";
  const innerFrom = from + leadingWs.length;
  const innerTo = to - trailingWs.length;
  const inner = state.doc.sliceString(innerFrom, innerTo);

  if (isHttpUrl(inner)) {
    return {
      changes: { from: innerFrom, to: innerTo, insert: `[](${inner})` },
      selection: { anchor: innerFrom + 1 },
    };
  }

  return {
    changes: { from: innerFrom, to: innerTo, insert: `[${inner}]()` },
    selection: { anchor: innerFrom + 1 + inner.length + 2 },
  };
}

export function insertMarkdownLink(view: EditorView): boolean {
  if (!canRunFormatting(view)) return false;
  view.dispatch(view.state.update(buildInsertLinkSpec(view.state)));
  return true;
}

function lineNumbersInSelection(state: EditorState): { fromLine: number; toLine: number } {
  const sel = state.selection.main;
  const fromLine = state.doc.lineAt(sel.from).number;
  let toLine = state.doc.lineAt(sel.to).number;
  if (sel.to > sel.from && toLine > fromLine && sel.to === state.doc.line(toLine).from) {
    toLine -= 1;
  }
  return { fromLine, toLine: Math.max(fromLine, toLine) };
}

export function buildToggleHeadingSpec(
  state: EditorState,
  level: HeadingLevel
): TransactionSpec | null {
  const { fromLine, toLine } = lineNumbersInSelection(state);
  const lines: { from: number; text: string }[] = [];
  for (let n = fromLine; n <= toLine; n++) {
    const line = state.doc.line(n);
    lines.push({ from: line.from, text: line.text });
  }
  if (lines.length === 0) return null;

  const targetPrefix = level > 0 ? `${"#".repeat(level)} ` : "";
  const allMatchTarget =
    level > 0 &&
    lines.every(({ text }) => {
      const match = text.match(/^(#{1,6})(?:[ \t]+|$)/);
      return match?.[1].length === level;
    });

  const changes: { from: number; to: number; insert: string }[] = [];
  for (const { from, text } of lines) {
    const existing = text.match(HEADING_PREFIX)?.[0] ?? "";
    if (level === 0 || allMatchTarget) {
      if (existing) {
        changes.push({ from, to: from + existing.length, insert: "" });
      }
    } else if (existing !== targetPrefix) {
      changes.push({ from, to: from + existing.length, insert: targetPrefix });
    }
  }

  if (changes.length === 0) return null;
  const changeSet = state.changes(changes);
  const sel = state.selection.main;
  return {
    changes: changeSet,
    selection: {
      anchor: changeSet.mapPos(sel.anchor, 1),
      head: changeSet.mapPos(sel.head, 1),
    },
  };
}

export function toggleHeadingLevel(view: EditorView, level: HeadingLevel): boolean {
  const spec = buildToggleHeadingSpec(view.state, level);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

export function buildToggleTaskListSpec(state: EditorState): TransactionSpec | null {
  const { fromLine, toLine } = lineNumbersInSelection(state);
  const lines: { from: number; text: string }[] = [];
  for (let n = fromLine; n <= toLine; n++) {
    const line = state.doc.line(n);
    lines.push({ from: line.from, text: line.text });
  }
  if (lines.length === 0) return null;

  const singleLine = lines.length === 1;
  const activeLines = singleLine ? lines : lines.filter(({ text }) => text.trim().length > 0);
  if (activeLines.length === 0) return null;

  const parsed = activeLines.map((line) => ({
    ...line,
    task: line.text.match(TASK_LIST_LINE),
  }));
  const allTasks = parsed.every((item) => item.task !== null);
  const allChecked = allTasks && parsed.every((item) => item.task![4].toLowerCase() === "x");

  const changes: { from: number; to: number; insert: string }[] = [];
  for (const { from, text, task } of parsed) {
    if (allTasks && task) {
      const bracketIndex = task[1].length + task[2].length + task[3].length + 1;
      const nextMark = allChecked ? " " : "x";
      if (task[4] !== nextMark) {
        changes.push({
          from: from + bracketIndex,
          to: from + bracketIndex + 1,
          insert: nextMark,
        });
      }
      continue;
    }

    if (task) continue;
    const unordered = text.match(UNORDERED_PREFIX);
    if (unordered) {
      const insertAt = from + unordered[1].length + unordered[2].length;
      changes.push({ from: insertAt, to: insertAt, insert: "[ ] " });
      continue;
    }
    const ordered = text.match(ORDERED_PREFIX);
    if (ordered) {
      changes.push({
        from: from + ordered[1].length,
        to: from + ordered[1].length + ordered[2].length,
        insert: "- [ ] ",
      });
      continue;
    }
    const indent = text.match(/^[ \t]*/)?.[0] ?? "";
    changes.push({
      from: from + indent.length,
      to: from + indent.length,
      insert: "- [ ] ",
    });
  }

  if (changes.length === 0) return null;
  const changeSet = state.changes(changes);
  const sel = state.selection.main;
  return {
    changes: changeSet,
    selection: {
      anchor: changeSet.mapPos(sel.anchor, 1),
      head: changeSet.mapPos(sel.head, 1),
    },
  };
}

export function toggleTaskList(view: EditorView): boolean {
  const spec = buildToggleTaskListSpec(view.state);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

export function buildLinePrefixSpec(state: EditorState, kind: LinePrefixKind): TransactionSpec | null {
  const { fromLine, toLine } = lineNumbersInSelection(state);
  const regex = prefixRegex(kind);
  const lines: { line: number; text: string; from: number }[] = [];

  for (let n = fromLine; n <= toLine; n++) {
    const line = state.doc.line(n);
    lines.push({ line: n, text: line.text, from: line.from });
  }

  if (lines.length === 0) return null;

  const allHavePrefix = lines.every(({ text }) => regex.test(text));
  const changes: { from: number; to: number; insert: string }[] = [];
  let orderedNumber = 1;

  for (const { text, from } of lines) {
    const match = text.match(regex);
    if (allHavePrefix && match) {
      changes.push({
        from: from + match[1].length,
        to: from + match[1].length + match[2].length,
        insert: "",
      });
      continue;
    }

    if (allHavePrefix) continue;

    if (kind === "ordered") {
      const nextPrefix = prefixInsert("ordered", orderedNumber++);
      if (match) {
        if (match[2] !== nextPrefix) {
          changes.push({
            from: from + match[1].length,
            to: from + match[1].length + match[2].length,
            insert: nextPrefix,
          });
        }
      } else {
        const unordered = text.match(UNORDERED_PREFIX);
        if (unordered) {
          changes.push({
            from: from + unordered[1].length,
            to: from + unordered[1].length + unordered[2].length,
            insert: nextPrefix,
          });
        } else {
          const indent = text.match(/^[ \t]*/)?.[0] ?? "";
          changes.push({
            from: from + indent.length,
            to: from + indent.length,
            insert: nextPrefix,
          });
        }
      }
      continue;
    }

    if (kind === "unordered") {
      if (!match) {
        const ordered = text.match(ORDERED_PREFIX);
        if (ordered) {
          changes.push({
            from: from + ordered[1].length,
            to: from + ordered[1].length + ordered[2].length,
            insert: prefixInsert("unordered"),
          });
        } else {
          const indent = text.match(/^[ \t]*/)?.[0] ?? "";
          changes.push({
            from: from + indent.length,
            to: from + indent.length,
            insert: prefixInsert("unordered"),
          });
        }
      }
      continue;
    }

    if (!match) {
      changes.push({
        from,
        to: from,
        insert: prefixInsert(kind),
      });
    }
  }

  if (changes.length === 0) return null;
  return { changes };
}

export function toggleLinePrefix(view: EditorView, kind: LinePrefixKind): boolean {
  const spec = buildLinePrefixSpec(view.state, kind);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

function outdentLength(lineText: string): number {
  if (lineText.startsWith("  ")) return 2;
  if (lineText.startsWith("\t") || lineText.startsWith(" ")) return 1;
  return 0;
}

export function buildListIndentSpec(state: EditorState, delta: 2 | -2): TransactionSpec | null {
  const sel = state.selection.main;
  const { fromLine, toLine } = lineNumbersInSelection(state);

  if (fromLine === toLine) {
    const line = state.doc.line(fromLine);
    if (!isListLine(line.text)) return null;

    if (delta > 0) {
      return {
        changes: { from: line.from, to: line.from, insert: "  " },
        selection: sel.empty
          ? { anchor: sel.head + 2 }
          : { anchor: sel.anchor + 2, head: sel.head + 2 },
      };
    }

    const removeLen = outdentLength(line.text);
    if (removeLen === 0) return null;
    return {
      changes: { from: line.from, to: line.from + removeLen, insert: "" },
      selection: sel.empty
        ? { anchor: Math.max(line.from, sel.head - removeLen) }
        : {
            anchor: Math.max(line.from, sel.anchor - removeLen),
            head: Math.max(line.from, sel.head - removeLen),
          },
    };
  }

  const listLines: { from: number; text: string }[] = [];
  for (let n = fromLine; n <= toLine; n++) {
    const line = state.doc.line(n);
    if (line.text.trim().length === 0) continue;
    if (!isListLine(line.text)) return null;
    listLines.push({ from: line.from, text: line.text });
  }
  if (listLines.length === 0) return null;

  const changes: { from: number; to: number; insert: string }[] = [];
  for (const { from, text } of listLines) {
    if (delta > 0) {
      changes.push({ from, to: from, insert: "  " });
    } else {
      const removeLen = outdentLength(text);
      if (removeLen > 0) {
        changes.push({ from, to: from + removeLen, insert: "" });
      }
    }
  }
  if (changes.length === 0) return null;
  const changeSet = state.changes(changes);
  return {
    changes: changeSet,
    selection: {
      anchor: changeSet.mapPos(sel.anchor, 1),
      head: changeSet.mapPos(sel.head, 1),
    },
  };
}

export function indentListItem(view: EditorView, delta: 2 | -2): boolean {
  const spec = buildListIndentSpec(view.state, delta);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

export function buildCodeIndentSpec(state: EditorState, delta: 2 | -2): TransactionSpec | null {
  if (state.readOnly || state.selection.ranges.length !== 1) return null;
  const sel = state.selection.main;

  if (delta > 0 && sel.empty) {
    return {
      changes: { from: sel.head, to: sel.head, insert: "  " },
      selection: { anchor: sel.head + 2 },
    };
  }

  const { fromLine, toLine } = lineNumbersInSelection(state);
  const changes: { from: number; to: number; insert: string }[] = [];
  for (let n = fromLine; n <= toLine; n++) {
    const line = state.doc.line(n);
    if (delta > 0) {
      changes.push({ from: line.from, to: line.from, insert: "  " });
    } else {
      const removeLen = outdentLength(line.text);
      if (removeLen > 0) {
        changes.push({ from: line.from, to: line.from + removeLen, insert: "" });
      }
    }
  }
  if (changes.length === 0) return null;
  const changeSet = state.changes(changes);
  return {
    changes: changeSet,
    selection: {
      anchor: changeSet.mapPos(sel.anchor, 1),
      head: changeSet.mapPos(sel.head, 1),
    },
  };
}

export function indentCodeSelection(view: EditorView, delta: 2 | -2): boolean {
  if (!canRunFormatting(view)) return false;
  const spec = buildCodeIndentSpec(view.state, delta);
  if (!spec) return false;
  view.dispatch(view.state.update(spec));
  return true;
}

export function canRunFormatting(view: EditorView): boolean {
  if (view.state.readOnly) return false;
  return true;
}

function isFenceLine(text: string): boolean {
  return text.trimStart().startsWith("```");
}

export interface FencedBlockRange {
  openLine: { from: number; to: number; number: number };
  closeLine: { from: number; to: number; number: number };
}

export function findEnclosingFencedBlock(
  state: EditorState,
  from: number,
  to: number
): FencedBlockRange | null {
  const fenceLines: number[] = [];
  for (let n = 1; n <= state.doc.lines; n++) {
    if (isFenceLine(state.doc.line(n).text)) {
      fenceLines.push(n);
    }
  }

  if (fenceLines.length < 2) return null;

  const selStartLine = state.doc.lineAt(from).number;
  const selEndLine = state.doc.lineAt(to > from ? to - 1 : to).number;

  let best: FencedBlockRange | null = null;

  for (let i = 0; i < fenceLines.length - 1; i++) {
    const openNum = fenceLines[i];
    const closeNum = fenceLines[i + 1];
    if (closeNum <= openNum) continue;
    if (selStartLine < openNum || selEndLine > closeNum) continue;

    const openLine = state.doc.line(openNum);
    const closeLine = state.doc.line(closeNum);
    const candidate: FencedBlockRange = {
      openLine: { from: openLine.from, to: openLine.to, number: openNum },
      closeLine: { from: closeLine.from, to: closeLine.to, number: closeNum },
    };

    if (
      !best ||
      closeNum - openNum < best.closeLine.number - best.openLine.number
    ) {
      best = candidate;
    }
  }

  return best;
}

function extractFencedInnerContent(state: EditorState, block: FencedBlockRange): string {
  let innerFrom = block.openLine.to + 1;
  let innerTo = block.closeLine.from;

  while (innerFrom < innerTo && state.doc.sliceString(innerFrom, innerFrom + 1) === "\n") {
    innerFrom += 1;
  }
  while (innerTo > innerFrom && state.doc.sliceString(innerTo - 1, innerTo) === "\n") {
    innerTo -= 1;
  }

  return state.doc.sliceString(innerFrom, innerTo);
}

export function buildToggleCodeBlockSpec(state: EditorState): TransactionSpec {
  const { from, to } = state.selection.main;
  const block = findEnclosingFencedBlock(state, from, to);

  if (block) {
    const inner = extractFencedInnerContent(state, block);
    const blockFrom = block.openLine.from;
    const blockTo = block.closeLine.to;
    return {
      changes: { from: blockFrom, to: blockTo, insert: inner },
      selection: { anchor: blockFrom, head: blockFrom + inner.length },
    };
  }

  if (from === to) {
    const insert = "```\n\n```";
    return {
      changes: { from, to, insert },
      selection: { anchor: from + 4 },
    };
  }

  const selected = state.doc.sliceString(from, to);
  const insert = "```\n" + selected + "\n```";
  return {
    changes: { from, to, insert },
    selection: { anchor: from + 4, head: from + 4 + selected.length },
  };
}

export function toggleCodeBlock(view: EditorView): boolean {
  if (!canRunFormatting(view)) return false;
  view.dispatch(view.state.update(buildToggleCodeBlockSpec(view.state)));
  return true;
}
