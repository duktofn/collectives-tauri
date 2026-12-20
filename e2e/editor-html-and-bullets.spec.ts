import { expect, test } from "@playwright/test";
import { installWorkspaceMock } from "./helpers/workspaceMock";

test("bullet lists render with left spacing and nested indentation while Markdown HTML stays unrendered", async ({
  page,
}) => {
  await installWorkspaceMock(
    page,
    "dark",
    false,
    false,
    "Paragraph\n- Top bullet\n  - Nested bullet\n1. Ordered item\n<div class=\"md-html\">Raw HTML</div>"
  );
  await page.goto("/e2e/workspace.html");

  const lines = page.locator(".editor-workspace .cm-line");
  await expect(lines).toHaveCount(5);

  const metrics = await lines.evaluateAll((elements) =>
    elements.map((element) => {
      const style = getComputedStyle(element);
      return {
        text: element.textContent,
        paddingLeft: parseFloat(style.paddingLeft),
        isList: element.classList.contains("cm-list-line"),
        depth2: element.classList.contains("cm-list-depth-2"),
      };
    })
  );

  expect(metrics[0].isList).toBe(false);
  expect(metrics[1].isList).toBe(true);
  expect(metrics[1].paddingLeft).toBeGreaterThan(metrics[0].paddingLeft + 8);
  expect(metrics[2].depth2).toBe(true);
  expect(metrics[2].paddingLeft).toBeGreaterThan(metrics[1].paddingLeft);
  expect(metrics[3].isList).toBe(true);
  expect(metrics[4].text).toBe('<div class="md-html">Raw HTML</div>');
  await expect(page.locator(".md-html")).toHaveCount(0);
  await expect(page.locator('[data-testid="html-preview"]')).toHaveCount(0);
});

test("standalone .html files support Read and Source modes (no Write) with sandboxed HTML rendering", async ({
  page,
}) => {
  await installWorkspaceMock(page, "dark", false, false, undefined, undefined, {
    "Preview.html":
      "<!doctype html><html><body><h1 id=\"title\">Hello World</h1><p>Rendered safely</p></body></html>",
    "Note.md": "# Markdown Note\n\n<b>Not rendered</b>",
    "Script.ts": "export const value = 42;",
  });
  await page.goto("/e2e/workspace.html");

  // Standalone HTML file opens in Read mode with only Read and Source buttons (no Write).
  const modeButtons = page.locator(".editor-mode-icon");
  await expect(modeButtons).toHaveCount(2);
  await expect(page.getByRole("button", { name: "Read", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true"
  );
  await expect(page.getByRole("button", { name: "Write", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Source", exact: true })).toBeVisible();

  const iframe = page.locator('[data-testid="html-preview"] iframe');
  await expect(iframe).toBeVisible();
  await expect(iframe).toHaveAttribute("sandbox", "");
  await expect(page.frameLocator('[data-testid="html-preview"] iframe').locator("#title")).toHaveText(
    "Hello World"
  );

  // Switch to Source, edit HTML, and verify the updated markup renders when switching back to Read.
  await page.getByRole("button", { name: "Source", exact: true }).click();
  await expect(iframe).toHaveCount(0);
  const content = page.locator(".editor-workspace .cm-content");
  await expect(content).toBeVisible();
  await content.focus();
  await page.keyboard.press("Control+a");
  await page.keyboard.insertText("<h1 id=\"title\">Updated Preview</h1>");

  await page.getByRole("button", { name: "Read", exact: true }).click();
  await expect(iframe).toBeVisible();
  await expect(page.frameLocator('[data-testid="html-preview"] iframe').locator("#title")).toHaveText(
    "Updated Preview"
  );

  // Switching to Markdown shows Read/Write/Source and does NOT render HTML preview.
  await page.getByRole("treeitem", { name: /^Note/ }).click();
  await expect(iframe).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Write", exact: true })).toBeVisible();
  await expect(content).toContainText("<b>Not rendered</b>");

  // Switching to TypeScript shows Source only.
  await page.getByRole("treeitem", { name: /^Script/ }).click();
  await expect(iframe).toHaveCount(0);
  await expect(modeButtons).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Source", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Refresh render", exact: true })).toHaveCount(0);
});

test("blockquotes hide > markers when inactive and render modes expose bottom-left Refresh render button", async ({
  page,
}) => {
  await installWorkspaceMock(
    page,
    "dark",
    false,
    false,
    "Intro paragraph\n> Primary quote\n>\n> > Nested quote"
  );
  await page.goto("/e2e/workspace.html");

  const lines = page.locator(".editor-workspace .cm-line");
  await expect(lines).toHaveCount(4);
  await expect(lines.nth(1)).toHaveText("Primary quote");
  await expect(lines.nth(2)).toHaveText("");
  await expect(lines.nth(3)).toHaveText("Nested quote");

  // Refresh render button sits in the left section of the topbar in Write and Read, hidden in Source.
  const refresh = page.locator(".window-titlebar").getByRole("button", { name: "Refresh render", exact: true });
  await expect(refresh).toBeVisible();
  const leftToggleBox = (await page.locator(".window-titlebar").getByRole("button", { name: "Collapse sidebar", exact: true }).boundingBox())!;
  const refreshBox = (await refresh.boundingBox())!;
  expect(refreshBox.x).toBeGreaterThan(leftToggleBox.x);
  await refresh.click();
  await expect(lines.nth(1)).toHaveText("Primary quote");

  await page.getByRole("button", { name: "Read", exact: true }).click();
  await expect(refresh).toBeVisible();
  await expect(lines.nth(1)).toHaveText("Primary quote");
  await expect(lines.nth(3)).toHaveText("Nested quote");

  await page.getByRole("button", { name: "Source", exact: true }).click();
  await expect(refresh).toHaveCount(0);
});

test("hover-revealed collapsed sidebar auto-retracts when moving onto an open HTML preview", async ({
  page,
}) => {
  await installWorkspaceMock(page, "dark", false, false, undefined, undefined, {
    "Preview.html":
      "<!doctype html><html><body><h1 id=\"title\">HTML Full Preview</h1><p>Hover test</p></body></html>",
    "Note.md": "# Note",
  });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/e2e/workspace.html");

  await expect(page.locator('[data-testid="html-preview"] iframe')).toBeVisible();
  await page.getByRole("button", { name: "Collapse sidebar", exact: true }).click();

  const slot = page.locator(".app-shell-sidebar-slot");
  await expect(slot).toHaveClass(/is-collapsed/);

  // Hover left edge to reveal the sidebar over the HTML preview.
  await page.mouse.move(4, 240);
  await expect(slot).toHaveClass(/is-hover-open/);

  // Move pointer onto the HTML preview iframe area; sidebar must auto-retract.
  await page.mouse.move(640, 240);
  await expect(slot).not.toHaveClass(/is-hover-open/);
});
