import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { EditorView } from "@codemirror/view";
import { undo } from "@codemirror/commands";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Editor } from "./Editor";
import { editorStore } from "../../stores/editor";

vi.mock("../../features/editor", () => ({
  readFile: vi.fn(async (path: string) => {
    if (path.endsWith(".html") || path.endsWith(".htm")) {
      return {
        content: "<!doctype html><html><body><h1>Hello HTML</h1></body></html>",
        versionToken: `v:${path}`,
        fileKind: "text-source" as const,
      };
    }
    if (path.endsWith(".ts")) {
      return {
        content: "export const n = 1;",
        versionToken: `v:${path}`,
        fileKind: "text-source" as const,
      };
    }
    return {
      content: "# Markdown\n\n<div id=\"md-raw\">raw html</div>",
      versionToken: `v:${path}`,
      fileKind: "markdown" as const,
    };
  }),
  writeFile: vi.fn(async () => undefined),
  asSafetyError: vi.fn(() => null),
}));

beforeEach(async () => {
  await editorStore.closeFile(true);
  vi.clearAllMocks();
});

afterEach(cleanup);

describe("standalone HTML View/Source modes", () => {
  it("opens .html files with only Read and Source modes (skipping Write) and renders a sandboxed preview", async () => {
    await editorStore.openFile("demo.html");
    render(() => <Editor />);

    expect(editorStore.state.mode).toBe("view");
    const modeButtons = Array.from(
      document.querySelectorAll<HTMLButtonElement>(".editor-mode-icon")
    ).map((button) => button.getAttribute("aria-label"));
    expect(modeButtons).toEqual(["Read", "Source"]);

    // Attempting to enter Write mode on an HTML file is ignored.
    editorStore.setMode("edit-render");
    expect(editorStore.state.mode).toBe("view");

    const iframe = document.querySelector<HTMLIFrameElement>(
      '[data-testid="html-preview"] iframe'
    );
    expect(iframe).not.toBeNull();
    expect(iframe?.getAttribute("sandbox")).toBe("");
    expect(iframe?.getAttribute("referrerpolicy")).toBe("no-referrer");
    expect(iframe?.getAttribute("srcdoc")).toContain("<h1>Hello HTML</h1>");
  });

  it("switches .html between Source and Read, reflects live edits, and preserves CodeMirror undo history", async () => {
    await editorStore.openFile("page.htm");
    render(() => <Editor />);

    const sourceButton = document.querySelector<HTMLButtonElement>(
      'button.editor-mode-icon[aria-label="Source"]'
    )!;
    const readButton = document.querySelector<HTMLButtonElement>(
      'button.editor-mode-icon[aria-label="Read"]'
    )!;

    fireEvent.click(sourceButton);
    await waitFor(() => expect(editorStore.state.mode).toBe("edit-source"));
    expect(document.querySelector('[data-testid="html-preview"]')).toBeNull();

    const view = EditorView.findFromDOM(document.querySelector(".cm-editor")!)!;
    view.dispatch({
      changes: {
        from: 0,
        to: view.state.doc.length,
        insert: "<h1>Updated Live</h1>",
      },
    });

    fireEvent.click(readButton);
    await waitFor(() => expect(editorStore.state.mode).toBe("view"));
    const iframe = document.querySelector<HTMLIFrameElement>(
      '[data-testid="html-preview"] iframe'
    );
    expect(iframe?.getAttribute("srcdoc")).toBe("<h1>Updated Live</h1>");

    // Switching back to Source retains the CodeMirror document and undo history.
    fireEvent.click(sourceButton);
    await waitFor(() => expect(editorStore.state.mode).toBe("edit-source"));
    expect(view.state.doc.toString()).toBe("<h1>Updated Live</h1>");
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toContain("<h1>Hello HTML</h1>");
  });

  it("never renders HTML previews for Markdown files and keeps non-HTML code files Source-only", async () => {
    await editorStore.openFile("note.md");
    render(() => <Editor />);

    expect(document.querySelector('[data-testid="html-preview"]')).toBeNull();
    expect(document.getElementById("md-raw")).toBeNull();
    expect(
      Array.from(document.querySelectorAll<HTMLButtonElement>(".editor-mode-icon")).map((b) =>
        b.getAttribute("aria-label")
      )
    ).toEqual(["Read", "Write", "Source"]);

    await editorStore.openFile("script.ts");
    await waitFor(() => expect(editorStore.state.openFilePath).toBe("script.ts"));
    expect(editorStore.state.mode).toBe("edit-source");
    expect(document.querySelector('[data-testid="html-preview"]')).toBeNull();
    expect(
      Array.from(document.querySelectorAll<HTMLButtonElement>(".editor-mode-icon")).map((b) =>
        b.getAttribute("aria-label")
      )
    ).toEqual(["Source"]);
  });

  it("keeps read-only HTML files locked to Read mode", async () => {
    await editorStore.openFile("readonly.html", true);
    render(() => <Editor />);

    expect(editorStore.state.mode).toBe("view");
    expect(
      Array.from(document.querySelectorAll<HTMLButtonElement>(".editor-mode-icon")).map((b) =>
        b.getAttribute("aria-label")
      )
    ).toEqual(["Read"]);
    editorStore.setMode("edit-source");
    expect(editorStore.state.mode).toBe("view");
  });

  it("renders standalone .html immediately when switching directly from an open Markdown file", async () => {
    await editorStore.openFile("note.md");
    render(() => <Editor />);
    expect(document.querySelector('[data-testid="html-preview"]')).toBeNull();

    // Switch directly to an HTML file while Editor stays mounted.
    await editorStore.openFile("demo.html");
    await waitFor(() => expect(editorStore.state.openFilePath).toBe("demo.html"));
    expect(editorStore.state.mode).toBe("view");

    const iframe = document.querySelector<HTMLIFrameElement>(
      '[data-testid="html-preview"] iframe'
    );
    expect(iframe).not.toBeNull();
    expect(iframe?.getAttribute("srcdoc")).toContain("<h1>Hello HTML</h1>");
    expect(iframe?.getAttribute("srcdoc")).not.toContain("# Markdown");
  });

  it("shows the Refresh render button in render modes, hides it in Source, and refreshes HTML preview", async () => {
    await editorStore.openFile("demo.html");
    render(() => <Editor />);

    const refreshButton = () =>
      document.querySelector<HTMLButtonElement>('button[aria-label="Refresh render"]');
    expect(refreshButton()).not.toBeNull();

    const initialIframe = document.querySelector<HTMLIFrameElement>(
      '[data-testid="html-preview"] iframe'
    );
    fireEvent.click(refreshButton()!);
    await waitFor(() => {
      const nextIframe = document.querySelector<HTMLIFrameElement>(
        '[data-testid="html-preview"] iframe'
      );
      expect(nextIframe).not.toBeNull();
      expect(nextIframe).not.toBe(initialIframe);
      expect(nextIframe?.getAttribute("srcdoc")).toContain("<h1>Hello HTML</h1>");
    });

    // Source mode hides the Refresh render button.
    editorStore.setMode("edit-source");
    await waitFor(() => expect(refreshButton()).toBeNull());

    // Markdown Write & Read modes both expose the Refresh render button, while Markdown Source hides it.
    await editorStore.openFile("note.md");
    await waitFor(() => expect(editorStore.state.openFilePath).toBe("note.md"));
    expect(editorStore.state.mode).toBe("edit-render");
    expect(refreshButton()).not.toBeNull();
    fireEvent.click(refreshButton()!);

    editorStore.setMode("view");
    await waitFor(() => expect(editorStore.state.mode).toBe("view"));
    expect(refreshButton()).not.toBeNull();

    editorStore.setMode("edit-source");
    await waitFor(() => expect(refreshButton()).toBeNull());
  });
});
