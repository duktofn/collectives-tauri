import { expect, test } from "@playwright/test";
import { installWorkspaceMock } from "./helpers/workspaceMock";

test("sidebar stays compact and keeps Files add/group controls pinned while scrolling", async ({
  page,
}) => {
  await installWorkspaceMock(page);
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/e2e/workspace.html");

  const actionsBar = page.locator(".active-col-actions");
  await expect(actionsBar).toBeVisible();
  const beforeScroll = (await actionsBar.boundingBox())!;

  // Compact sidebar leaves the file actions bar well within the upper 140px of the window.
  expect(beforeScroll.y).toBeLessThan(140);

  // Collection picker lives at the bottom of the left sidebar; tabs and workspace buttons live in the topbar.
  await expect(page.locator(".sidebar-footer").getByRole("button", { name: "Choose collection" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("button", { name: "Collapse sidebar" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("button", { name: "Refresh render" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("tablist", { name: "Open files" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("button", { name: "Quick Notes" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("button", { name: "Outline and backlinks" })).toBeVisible();
  await expect(page.locator(".window-titlebar").getByRole("button", { name: "Settings" })).toBeVisible();

  // Scroll the file tree all the way to the bottom; add-file and create-group bar stays pinned.
  await page.locator(".tree-content-container").evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  await expect(page.getByRole("treeitem", { name: /Research note 26/ })).toBeInViewport();

  const afterScroll = (await actionsBar.boundingBox())!;
  expect(Math.abs(afterScroll.y - beforeScroll.y)).toBeLessThan(2);
  await expect(page.getByRole("button", { name: "Add Markdown files", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Create virtual group", exact: true })).toBeVisible();
});

test("top bar renders VS Code-style tabs with switching, inactive close, active close, and Ctrl+W", async ({
  page,
}) => {
  await installWorkspaceMock(page, "dark", false, false, undefined, undefined, {
    "Alpha.md": "# Alpha Content",
    "Beta.md": "# Beta Content",
    "Dashboard.html": "<!doctype html><html><body><h1 id=\"dash\">Orbital Dashboard</h1></body></html>",
    "Gamma.ts": "export const gamma = 3;",
  });
  await page.goto("/e2e/workspace.html");

  const tablist = page.getByRole("tablist", { name: "Open files" });
  await expect(tablist.getByRole("tab")).toHaveCount(1);
  // Back and Forward buttons are removed from the tab bar.
  await expect(page.locator(".editor-tabbar").getByRole("button", { name: "Back", exact: true })).toHaveCount(0);
  await expect(page.locator(".editor-tabbar").getByRole("button", { name: "Forward", exact: true })).toHaveCount(0);
  await expect(tablist.getByRole("tab", { name: "Alpha" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  // Opening additional files appends tabs without duplicating existing ones,
  // and opening .html after .md renders HTML immediately on first open.
  await page.getByRole("treeitem", { name: "Beta", exact: true }).click();
  await expect(page.locator(".cm-content")).toContainText("Beta Content");
  await page.getByRole("treeitem", { name: "Dashboard.html", exact: true }).click();
  await expect(page.frameLocator('[data-testid="html-preview"] iframe').locator("#dash")).toHaveText(
    "Orbital Dashboard"
  );
  await page.getByRole("treeitem", { name: "Gamma.ts", exact: true }).click();
  await expect(page.locator(".cm-content")).toContainText("export const gamma = 3;");
  await expect(tablist.getByRole("tab")).toHaveCount(4);
  await expect(tablist.getByRole("tab", { name: "Gamma.ts" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  // Clicking back and forth across .md and .html tabs switches reliably and renders immediately.
  await tablist.getByRole("tab", { name: "Alpha" }).click();
  await expect(page.locator(".cm-content")).toContainText("Alpha Content");
  await expect(tablist.getByRole("tab", { name: "Alpha" })).toHaveAttribute(
    "aria-selected",
    "true"
  );
  await tablist.getByRole("tab", { name: "Dashboard.html" }).click();
  await expect(page.frameLocator('[data-testid="html-preview"] iframe').locator("#dash")).toHaveText(
    "Orbital Dashboard"
  );
  await tablist.getByRole("tab", { name: "Alpha" }).click();
  await expect(page.locator(".cm-content")).toContainText("Alpha Content");

  // Closing inactive tabs keeps the active document untouched.
  await page.getByRole("button", { name: "Close Dashboard.html", exact: true }).click();
  await page.getByRole("button", { name: "Close Gamma.ts", exact: true }).click();
  await expect(tablist.getByRole("tab")).toHaveCount(2);
  await expect(page.locator(".cm-content")).toContainText("Alpha Content");

  // Closing the active tab switches to its remaining neighbor (Beta).
  await page.getByRole("button", { name: "Close Alpha", exact: true }).click();
  await expect(tablist.getByRole("tab")).toHaveCount(1);
  await expect(tablist.getByRole("tab", { name: "Beta" })).toHaveAttribute(
    "aria-selected",
    "true"
  );
  await expect(page.locator(".cm-content")).toContainText("Beta Content");

  // Ctrl+W closes the last active tab and returns cleanly to the workspace overview.
  await page.keyboard.press("Control+w");
  await expect(tablist).toHaveCount(0);
  await expect(page.locator(".cm-content")).toHaveCount(0);
});

test("topbar order matches left-to-right spec and tables fit 1-4 columns without horizontal scroll while 5+ columns scroll", async ({
  page,
}) => {
  const fourCol = [
    "| Stage | Metric | Value | Notes |",
    "| --- | --- | --- | --- |",
    "| Orbit | Delta-V | 3.2 km/s | Nominal trajectory burn with reserve |",
  ].join("\n");
  const fiveCol = [
    "| Col 1 | Col 2 | Col 3 | Col 4 | Col 5 |",
    "| --- | --- | --- | --- | --- |",
    "| Alpha value | Beta value | Gamma value | Delta value | Epsilon value |",
  ].join("\n");
  await installWorkspaceMock(
    page,
    "dark",
    false,
    false,
    `# Tables\n\n${fourCol}\n\n${fiveCol}`
  );
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/e2e/workspace.html");

  const titlebar = page.locator(".window-titlebar");
  const leftToggle = (await titlebar.getByRole("button", { name: "Collapse sidebar" }).boundingBox())!;
  const refresh = (await titlebar.getByRole("button", { name: "Refresh render" }).boundingBox())!;
  const tablist = (await titlebar.getByRole("tablist", { name: "Open files" }).boundingBox())!;
  const quickNotes = (await titlebar.getByRole("button", { name: "Quick Notes" }).boundingBox())!;
  const outline = (await titlebar.getByRole("button", { name: "Outline and backlinks" }).boundingBox())!;
  const settings = (await titlebar.getByRole("button", { name: "Settings" }).boundingBox())!;

  expect(leftToggle.x).toBeLessThan(refresh.x);
  expect(refresh.x).toBeLessThan(tablist.x);
  expect(tablist.x).toBeLessThan(quickNotes.x);
  expect(quickNotes.x).toBeLessThan(outline.x);
  expect(outline.x).toBeLessThan(settings.x);

  const containers = page.locator(".cm-table-widget-container");
  await expect(containers).toHaveCount(2);
  await expect(containers.nth(0)).toHaveAttribute("data-wide-columns", "false");
  await expect(containers.nth(1)).toHaveAttribute("data-wide-columns", "true");

  const metrics = await containers.evaluateAll((nodes) =>
    nodes.map((node) => {
      const scroll = node.querySelector(".cm-table-scroll") as HTMLElement;
      return {
        clientWidth: scroll.clientWidth,
        scrollWidth: scroll.scrollWidth,
      };
    })
  );
  expect(metrics[0].scrollWidth).toBeLessThanOrEqual(metrics[0].clientWidth + 1);
  expect(metrics[1].scrollWidth).toBeGreaterThanOrEqual(metrics[1].clientWidth);
});

test("open tabs share an equal fixed width that can be adjusted in Settings", async ({ page }) => {
  await installWorkspaceMock(page, "dark", false, false, undefined, undefined, {
    "A.md": "# Short",
    "VeryLongDocumentNameThatTruncates.md": "# Long",
    "Code.zig": "pub fn main() void {}",
  });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/e2e/workspace.html");

  await page.getByRole("treeitem", { name: /^VeryLongDocumentNameThatTruncates/ }).click();
  await page.getByRole("treeitem", { name: /^Code\.zig/ }).click();

  const tabs = page.locator(".window-titlebar .editor-tab");
  await expect(tabs).toHaveCount(3);

  const initialWidths = await tabs.evaluateAll((els) =>
    els.map((el) => Math.round(el.getBoundingClientRect().width))
  );
  expect(initialWidths).toEqual([160, 160, 160]);

  // Adjust Tab width in Settings -> Behavior and verify every tab updates equally.
  await page.locator(".window-titlebar").getByRole("button", { name: "Settings", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  await dialog.getByRole("tab", { name: "Behavior", exact: true }).click();
  const slider = dialog.getByLabel(/Tab width/);
  await slider.fill("220");
  const applyButton = dialog.getByRole("button", { name: "Apply", exact: true });
  await applyButton.click();
  await expect(applyButton).toBeDisabled();
  await dialog.getByRole("button", { name: "Close settings", exact: true }).click();
  await expect(dialog).toHaveCount(0);

  const updatedWidths = await tabs.evaluateAll((els) =>
    els.map((el) => Math.round(el.getBoundingClientRect().width))
  );
  expect(updatedWidths).toEqual([220, 220, 220]);

  // Verify newly added programming language (Zig) renders highlighted syntax tokens.
  const zigTokens = page.locator('.cm-source-editor [class*="cm-token-"]');
  await expect(zigTokens.first()).toBeVisible();
});
