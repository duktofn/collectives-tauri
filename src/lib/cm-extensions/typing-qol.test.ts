import { afterEach, describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { redo, undo } from "@codemirror/commands";
import {
  baseEditorExtensions,
  getBaseExtensionsForFile,
  getExtensionsForMode,
} from "./markdown-mode";
import { buildSmartUrlPasteSpec } from "./smart-paste";
import {
  buildInsertLinkSpec,
  buildLinePrefixSpec,
  buildListIndentSpec,
  buildToggleHeadingSpec,
  buildToggleTaskListSpec,
  buildToggleWrapSpec,
} from "./formatting-utils";

const mounted: EditorView[] = [];
afterEach(() => {
  for (const view of mounted.splice(0)) {
    const parent = view.dom.parentElement;
    view.destroy();
    parent?.remove();
  }
});

function mountMarkdown(
  source: string,
  mode: "edit-render" | "edit-source" | "view" = "edit-render"
) {
  const markers: number[] = [];
  let doc = "";
  for (let i = 0; i < source.length; i++) {
    if (source[i] === "|") markers.push(doc.length);
    else doc += source[i];
  }
  const selection =
    markers.length >= 2
      ? { anchor: markers[0], head: markers[1] }
      : { anchor: markers[0] ?? doc.length };
  const parent = document.createElement("div");
  document.body.appendChild(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      selection,
      extensions: [...baseEditorExtensions, ...getExtensionsForMode(mode)],
    }),
  });
  mounted.push(view);
  return view;
}

function mountCode(source: string, path = "example.ts", mode: "edit-source" | "view" = "edit-source") {
  const markers: number[] = [];
  let doc = "";
  for (let i = 0; i < source.length; i++) {
    if (source[i] === "|") markers.push(doc.length);
    else doc += source[i];
  }
  const selection =
    markers.length >= 2
      ? { anchor: markers[0], head: markers[1] }
      : { anchor: markers[0] ?? doc.length };
  const parent = document.createElement("div");
  document.body.appendChild(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc,
      selection,
      extensions: [
        ...getBaseExtensionsForFile("text-source", path),
        ...getExtensionsForMode(mode, "text-source"),
      ],
    }),
  });
  mounted.push(view);
  return view;
}

function press(view: EditorView, init: KeyboardEventInit) {
  return runScopeHandlers(
    view,
    new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    "editor"
  );
}

describe("task list Enter continuation and Mod-Enter toggling", () => {
  it.each([
    ["- [ ] First task|", "- [ ] First task\n- [ ] "],
    ["- [x] Done task|", "- [x] Done task\n- [ ] "],
    ["  * [ ] Nested|", "  * [ ] Nested\n  * [ ] "],
    ["- [ ] First| second", "- [ ] First\n- [ ]  second"],
    ["- [ ] |", ""],
    ["  - [x] |", ""],
    ["- [ ] **bold |**", "- [ ] **bold**\n- [ ] "],
    ["- [ ] **|**", ""],
  ])("handles Enter on %j -> %j with single-step undo", (input, expected) => {
    const view = mountMarkdown(input, "edit-render");
    const before = view.state.doc.toString();
    expect(press(view, { key: "Enter" })).toBe(true);
    expect(view.state.doc.toString()).toBe(expected);
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(before);
    expect(redo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(expected);
  });

  it("also continues and exits task lists in Source mode and blocks Read mode", () => {
    const source = mountMarkdown("- [ ] Source item|", "edit-source");
    expect(press(source, { key: "Enter" })).toBe(true);
    expect(source.state.doc.toString()).toBe("- [ ] Source item\n- [ ] ");

    const read = mountMarkdown("- [ ] Read item|", "view");
    expect(press(read, { key: "Enter" })).toBe(true);
    expect(read.state.doc.toString()).toBe("- [ ] Read item");
  });

  it("toggles checkboxes and converts plain/bullet lines with Mod-Enter", () => {
    const view = mountMarkdown("Plain line|");
    expect(press(view, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("- [ ] Plain line");
    expect(press(view, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("- [x] Plain line");
    expect(press(view, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("- [ ] Plain line");

    const bullet = mountMarkdown("  - bullet|");
    expect(press(bullet, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(bullet.state.doc.toString()).toBe("  - [ ] bullet");

    const multi = mountMarkdown("|- [ ] a\n- [x] b|");
    expect(press(multi, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(multi.state.doc.toString()).toBe("- [x] a\n- [x] b");
    expect(press(multi, { key: "Enter", ctrlKey: true })).toBe(true);
    expect(multi.state.doc.toString()).toBe("- [ ] a\n- [ ] b");
  });

  it("skips Mod-Enter task toggling inside fenced code blocks and Read mode", () => {
    const fenced = mountMarkdown("```md\n- [ ] code|\n```");
    press(fenced, { key: "Enter", ctrlKey: true });
    expect(fenced.state.doc.toString()).not.toContain("- [x] code");

    const read = mountMarkdown("- [ ] item|", "view");
    expect(buildToggleTaskListSpec(read.state)).not.toBeNull();
    press(read, { key: "Enter", ctrlKey: true });
    expect(read.state.doc.toString()).toBe("- [ ] item");
  });
});

describe("fenced code block auto-closing on Enter", () => {
  it("auto-closes an unclosed backtick or tilde fence and places caret inside", () => {
    const tsView = mountMarkdown("```ts|");
    expect(press(tsView, { key: "Enter" })).toBe(true);
    expect(tsView.state.doc.toString()).toBe("```ts\n\n```");
    expect(tsView.state.selection.main.head).toBe(6);
    expect(undo(tsView)).toBe(true);
    expect(tsView.state.doc.toString()).toBe("```ts");

    const tildeView = mountMarkdown("  ~~~py|");
    expect(press(tildeView, { key: "Enter" })).toBe(true);
    expect(tildeView.state.doc.toString()).toBe("  ~~~py\n  \n  ~~~");
    expect(tildeView.state.selection.main.head).toBe(10);
  });

  it("does not duplicate an already-closed fence or trigger on a closing fence", () => {
    const alreadyClosed = mountMarkdown("```ts|\nconst x = 1;\n```");
    expect(press(alreadyClosed, { key: "Enter" })).toBe(true);
    expect(alreadyClosed.state.doc.toString()).toBe("```ts\n\nconst x = 1;\n```");

    const onClosingFence = mountMarkdown("```ts\nconst x = 1;\n```|");
    expect(press(onClosingFence, { key: "Enter" })).toBe(true);
    expect(onClosingFence.state.doc.toString()).toBe("```ts\nconst x = 1;\n```\n");
  });

  it("still auto-closes a new block placed above another language-tagged code block", () => {
    const view = mountMarkdown("```ts|\n\n```js\nconst a = 1;\n```");
    expect(press(view, { key: "Enter" })).toBe(true);
    expect(view.state.doc.toString()).toBe("```ts\n\n```\n\n```js\nconst a = 1;\n```");
  });
});

describe("Shift-Enter soft continuation inside lists and blockquotes", () => {
  it.each([
    ["- item|", "- item\n  "],
    ["  1. numbered|", "  1. numbered\n     "],
    ["- [ ] task|", "- [ ] task\n  "],
    ["> quote|", "> quote\n> "],
    ["> > nested|", "> > nested\n> > "],
  ])("indents soft newline for %j", (input, expected) => {
    const view = mountMarkdown(input);
    expect(press(view, { key: "Enter", shiftKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe(expected);
  });

  it("falls back to ordinary newline for Shift-Enter on plain paragraphs and inside fenced code", () => {
    const plain = mountMarkdown("plain|");
    press(plain, { key: "Enter", shiftKey: true });
    expect(plain.state.doc.toString()).toBe("plain\n");

    const fenced = mountMarkdown("```txt\n- item|\n```");
    press(fenced, { key: "Enter", shiftKey: true });
    expect(fenced.state.doc.toString()).toBe("```txt\n- item\n\n```");
  });
});

describe("smart URL paste over selected Markdown text", () => {
  it("wraps selected text in a Markdown link and keeps outer spaces outside", () => {
    const view = mountMarkdown("Read |the docs |here");
    const spec = buildSmartUrlPasteSpec(view.state, "https://example.com/guide");
    expect(spec).not.toBeNull();
    view.dispatch(spec!);
    expect(view.state.doc.toString()).toBe("Read [the docs](https://example.com/guide) here");
    expect(view.state.selection.main.head).toBe("Read [the docs](https://example.com/guide)".length);
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("Read the docs here");
  });

  it("skips non-URLs, empty selections, URL selections, multiline selections, and code contexts", () => {
    expect(buildSmartUrlPasteSpec(mountMarkdown("hello|").state, "https://example.com")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("|hello|").state, "not a url")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("|https://old.test|").state, "https://new.test")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("|line1\nline2|").state, "https://example.com")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("|[link]|").state, "https://example.com")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("`|code|`").state, "https://example.com")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("```ts\n|code|\n```").state, "https://example.com")).toBeNull();
    expect(buildSmartUrlPasteSpec(mountMarkdown("|hello|", "view").state, "https://example.com")).toBeNull();
  });
});

describe("smarter formatting, headings, links, prefixes, and indentation", () => {
  it("preserves inner selection on toggleWrap, trims outer spaces, and unwraps marker-inclusive selections", () => {
    const view = mountMarkdown("say |hello |now");
    expect(press(view, { key: "b", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("say **hello** now");
    expect(view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to)).toBe("hello");

    // Pressing Mod-i chains bold + italic cleanly, and Mod-i again removes only italic.
    expect(press(view, { key: "i", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("say ***hello*** now");
    expect(press(view, { key: "i", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("say **hello** now");

    // Pressing Mod-b again toggles bold back off cleanly.
    expect(press(view, { key: "b", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("say hello now");

    // Marker-inclusive selection unwraps cleanly without doubling.
    const inclusive = mountMarkdown("|**bold**|");
    const spec = buildToggleWrapSpec(inclusive.state, "**", "**");
    inclusive.dispatch(spec!);
    expect(inclusive.state.doc.toString()).toBe("bold");
  });

  it("supports Mod-e inline code and Mod-k smart Markdown link insertion", () => {
    const code = mountMarkdown("run |npm test|");
    expect(press(code, { key: "e", ctrlKey: true })).toBe(true);
    expect(code.state.doc.toString()).toBe("run `npm test`");
    expect(press(code, { key: "e", ctrlKey: true })).toBe(true);
    expect(code.state.doc.toString()).toBe("run npm test");

    const textLink = mountMarkdown("see |docs|");
    expect(press(textLink, { key: "k", ctrlKey: true })).toBe(true);
    expect(textLink.state.doc.toString()).toBe("see [docs]()");
    expect(textLink.state.selection.main.head).toBe("see [docs](".length);

    const urlLink = mountMarkdown("|https://example.com|");
    const urlSpec = buildInsertLinkSpec(urlLink.state);
    urlLink.dispatch(urlSpec);
    expect(urlLink.state.doc.toString()).toBe("[](https://example.com)");
    expect(urlLink.state.selection.main.head).toBe(1);

    const emptyLink = mountMarkdown("go |");
    expect(press(emptyLink, { key: "k", ctrlKey: true })).toBe(true);
    expect(emptyLink.state.doc.toString()).toBe("go []()");
    expect(emptyLink.state.selection.main.head).toBe(4);
  });

  it("toggles headings with Mod-1..Mod-6 and clears with Mod-0", () => {
    const view = mountMarkdown("Title|");
    expect(press(view, { key: "2", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("## Title");
    expect(press(view, { key: "3", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("### Title");
    expect(press(view, { key: "3", ctrlKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("Title");

    const cleared = mountMarkdown("# One\n## Two");
    cleared.dispatch({ selection: { anchor: 0, head: cleared.state.doc.length } });
    cleared.dispatch(buildToggleHeadingSpec(cleared.state, 0)!);
    expect(cleared.state.doc.toString()).toBe("One\nTwo");
  });

  it("numbers multi-line ordered lists sequentially and switches list prefixes cleanly", () => {
    const lines = mountMarkdown("|alpha\nbeta\ngamma|");
    lines.dispatch(buildLinePrefixSpec(lines.state, "ordered")!);
    expect(lines.state.doc.toString()).toBe("1. alpha\n2. beta\n3. gamma");

    // Switching ordered -> unordered replaces numbers instead of stacking.
    lines.dispatch({ selection: { anchor: 0, head: lines.state.doc.length } });
    lines.dispatch(buildLinePrefixSpec(lines.state, "unordered")!);
    expect(lines.state.doc.toString()).toBe("- alpha\n- beta\n- gamma");

    // Switching unordered -> ordered replaces bullets with sequential numbers.
    lines.dispatch({ selection: { anchor: 0, head: lines.state.doc.length } });
    lines.dispatch(buildLinePrefixSpec(lines.state, "ordered")!);
    expect(lines.state.doc.toString()).toBe("1. alpha\n2. beta\n3. gamma");
  });

  it("indents and outdents multi-line lists, single-space/tab list indents, fenced code, and code files", () => {
    const list = mountMarkdown("|- one\n- two|");
    list.dispatch(buildListIndentSpec(list.state, 2)!);
    expect(list.state.doc.toString()).toBe("  - one\n  - two");
    list.dispatch(buildListIndentSpec(list.state, -2)!);
    expect(list.state.doc.toString()).toBe("- one\n- two");

    const singleSpace = mountMarkdown(" - item|");
    singleSpace.dispatch(buildListIndentSpec(singleSpace.state, -2)!);
    expect(singleSpace.state.doc.toString()).toBe("- item");

    const fenced = mountMarkdown("```ts\n|const a = 1;\n```");
    expect(press(fenced, { key: "Tab" })).toBe(true);
    expect(fenced.state.doc.toString()).toBe("```ts\n  const a = 1;\n```");
    expect(press(fenced, { key: "Tab", shiftKey: true })).toBe(true);
    expect(fenced.state.doc.toString()).toBe("```ts\nconst a = 1;\n```");

    // Tab on the opening fence line itself should not indent the fence.
    const onFence = mountMarkdown("```ts|\nconst a = 1;\n```");
    expect(press(onFence, { key: "Tab" })).toBe(false);

    // Code files support Tab and Shift-Tab across cursors and multi-line selections.
    const codeFile = mountCode("|const a = 1;\nconst b = 2;|");
    expect(press(codeFile, { key: "Tab" })).toBe(true);
    expect(codeFile.state.doc.toString()).toBe("  const a = 1;\n  const b = 2;");
    expect(press(codeFile, { key: "Tab", shiftKey: true })).toBe(true);
    expect(codeFile.state.doc.toString()).toBe("const a = 1;\nconst b = 2;");
  });

  it("duplicates lines with Shift-Alt-ArrowDown", () => {
    const view = mountMarkdown("first|\nsecond");
    expect(press(view, { key: "ArrowDown", altKey: true, shiftKey: true })).toBe(true);
    expect(view.state.doc.toString()).toBe("first\nfirst\nsecond");
  });
});
