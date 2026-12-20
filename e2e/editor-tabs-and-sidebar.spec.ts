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

  // Compact sidebar leaves the file actions bar well within the upper 180px of the window.
  expect(beforeScroll.y).toBeLessThan(180);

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
    "Gamma.ts": "export const gamma = 3;",
  });
  await page.goto("/e2e/workspace.html");

  const tablist = page.getByRole("tablist", { name: "Open files" });
  await expect(tablist.getByRole("tab")).toHaveCount(1);
  await expect(tablist.getByRole("tab", { name: "Alpha" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  // Opening additional files appends tabs without duplicating existing ones.
  await page.getByRole("treeitem", { name: "Beta", exact: true }).click();
  await expect(page.locator(".cm-content")).toContainText("Beta Content");
  await page.getByRole("treeitem", { name: "Gamma.ts", exact: true }).click();
  await expect(page.locator(".cm-content")).toContainText("export const gamma = 3;");
  await expect(tablist.getByRole("tab")).toHaveCount(3);
  await expect(tablist.getByRole("tab", { name: "Gamma.ts" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  // Clicking a tab switches back to that file.
  await tablist.getByRole("tab", { name: "Alpha" }).click();
  await expect(page.locator(".cm-content")).toContainText("Alpha Content");
  await expect(tablist.getByRole("tab", { name: "Alpha" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  // Closing an inactive tab keeps the active document untouched.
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
