import { expect, test, type Page } from "@playwright/test";

async function mount(page: Page, doc: string, anchor = doc.length) {
  await page.goto("/e2e/editor-interaction.html");
  await page.evaluate(
    async ({ doc, anchor }) => {
      const host = document.createElement("div");
      host.id = "typing-qol-host";
      host.style.cssText =
        "position:fixed;inset:16px;background:var(--bg-primary);z-index:9999";
      document.body.appendChild(host);
      const { mountCodeBlockInteractionFixture } = await import(
        "/src/visual-fixtures/editorCodeBlockFixture.ts"
      );
      const view = mountCodeBlockInteractionFixture(host);
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: doc },
        selection: { anchor },
      });
      view.focus();
    },
    { doc, anchor }
  );
  await expect(page.locator("#typing-qol-host .cm-content")).toBeVisible();
}

async function source(page: Page) {
  return page.evaluate(() =>
    (
      window as unknown as {
        __codeBlockInteractionView: import("@codemirror/view").EditorView;
      }
    ).__codeBlockInteractionView.state.doc.toString()
  );
}

test("task lists continue on Enter, exit cleanly when empty, and toggle via Ctrl+Enter", async ({
  page,
}) => {
  await mount(page, "- [ ] First task");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Second task");
  await page.keyboard.press("Control+Enter");
  await expect.poll(() => source(page)).toBe("- [ ] First task\n- [x] Second task");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await expect.poll(() => source(page)).toBe("- [ ] First task\n- [x] Second task\n");
});

test("fenced code blocks auto-close on Enter and support Tab indentation inside the body", async ({
  page,
}) => {
  await mount(page, "```ts");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Tab");
  await page.keyboard.type("const x = 1;");
  await expect.poll(() => source(page)).toBe("```ts\n  const x = 1;\n```");
});

test("pasting an http(s) URL onto selected text wraps it as a Markdown link", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mount(page, "Check documentation now");
  await page.evaluate(async () => {
    const view = (
      window as unknown as {
        __codeBlockInteractionView: import("@codemirror/view").EditorView;
      }
    ).__codeBlockInteractionView;
    const start = "Check ".length;
    view.dispatch({ selection: { anchor: start, head: start + "documentation".length } });
    await navigator.clipboard.writeText("https://example.com/docs");
  });
  await page.keyboard.press("Control+v");
  await expect
    .poll(() => source(page))
    .toBe("Check [documentation](https://example.com/docs) now");
});

test("Ctrl+B toggles bold on and off on selection, Ctrl+2 toggles heading, and active Markdown links reveal syntax", async ({
  page,
}) => {
  await mount(page, "Visit [Collectives](https://collectives.app) today", 0);
  const link = page.locator("#typing-qol-host .cm-link-text");
  await expect(link).toHaveText("Collectives");
  await expect(page.locator("#typing-qol-host .cm-content")).toHaveText("Visit Collectives today");

  // Move caret inside the link to reveal editable [label](url) syntax.
  await page.evaluate(() => {
    const view = (
      window as unknown as {
        __codeBlockInteractionView: import("@codemirror/view").EditorView;
      }
    ).__codeBlockInteractionView;
    view.dispatch({ selection: { anchor: 10 } });
  });
  await expect(page.locator("#typing-qol-host .cm-content")).toHaveText(
    "Visit [Collectives](https://collectives.app) today"
  );

  // Toggle heading with Ctrl+2 and toggle bold on selection twice.
  await page.keyboard.press("Control+2");
  await expect
    .poll(() => source(page))
    .toBe("## Visit [Collectives](https://collectives.app) today");

  await page.evaluate(() => {
    const view = (
      window as unknown as {
        __codeBlockInteractionView: import("@codemirror/view").EditorView;
      }
    ).__codeBlockInteractionView;
    const text = view.state.doc.toString();
    const start = text.indexOf("today");
    view.dispatch({ selection: { anchor: start, head: start + "today".length } });
  });
  await page.keyboard.press("Control+b");
  await expect
    .poll(() => source(page))
    .toBe("## Visit [Collectives](https://collectives.app) **today**");
  await page.keyboard.press("Control+b");
  await expect
    .poll(() => source(page))
    .toBe("## Visit [Collectives](https://collectives.app) today");
});
