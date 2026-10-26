import { describe, expect, it } from "vitest";
import { getBaseExtensionsForFile, getExtensionsForMode } from "./markdown-mode";
import { EditorView } from "@codemirror/view";
import { editorModeFacet } from "./facet";
import { editorFileKindFacet } from "./editor-template-context";
import { EditorState } from "@codemirror/state";

describe("text-source editor mode", () => {
  it("honors read-only view mode for text-source documents", () => {
    const state = EditorState.create({ extensions: getExtensionsForMode("view", "text-source") });
    expect(state.readOnly).toBe(true);
  });
  it("uses source-only extensions without markdown/render widgets", () => {
    const state = EditorState.create({ extensions: [getBaseExtensionsForFile("text-source"), getExtensionsForMode("edit-render", "text-source")] });
    expect(state.facet(editorFileKindFacet)).toBe("text-source");
    expect(state.facet(editorModeFacet)).toBe("edit-source");
    expect(state.facet(EditorView.editable)).toBe(true);
    expect(state.readOnly).toBe(false);
  });
});
