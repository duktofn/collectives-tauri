import { expect, test } from "@playwright/test";
import { installWorkspaceMock } from "./helpers/workspaceMock";

test("opens the active note immediately without waiting for slow watcher/validation IPC and caches startup theme", async ({
  page,
}) => {
  await installWorkspaceMock(
    page,
    "dark",
    false,
    false,
    "# Progressive Startup\n\nReady to type immediately."
  );

  // Simulate slow background filesystem watcher and validation work (>600ms) while note reads stay fast.
  await page.addInitScript(() => {
    const host = window as unknown as {
      __TAURI_INTERNALS__: {
        invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
      };
      __startupReadCount: number;
      __validationFinishedAt: number;
      __startupMountedAt: number;
    };
    host.__startupReadCount = 0;
    host.__validationFinishedAt = 0;
    host.__startupMountedAt = performance.now();
    const original = host.__TAURI_INTERNALS__.invoke;
    host.__TAURI_INTERNALS__.invoke = async (command, args = {}) => {
      if (command === "read_file") {
        host.__startupReadCount += 1;
      }
      if (
        command === "initialize_identity_cache" ||
        command === "watch_collection" ||
        command === "validate_entries"
      ) {
        await new Promise((resolve) => setTimeout(resolve, 350));
      }
      const result = await original(command, args);
      if (command === "validate_entries") {
        host.__validationFinishedAt = performance.now();
      }
      return result;
    };
  });

  await page.goto("/e2e/workspace.html");

  // Note becomes visible and editable before deferred watcher/validation completes, well under 1000ms.
  const editor = page.locator(".editor-workspace .cm-content");
  await expect(editor).toContainText("Ready to type immediately.");
  const readyTiming = await page.evaluate(() => {
    const host = window as unknown as {
      __startupReadCount: number;
      __validationFinishedAt: number;
      __startupMountedAt: number;
    };
    return {
      elapsedMs: performance.now() - host.__startupMountedAt,
      readCount: host.__startupReadCount,
      validationFinishedAlready: host.__validationFinishedAt > 0,
      cachedTheme: localStorage.getItem("collectives:startup-theme:v1"),
    };
  });

  expect(readyTiming.readCount).toBe(1);
  expect(readyTiming.validationFinishedAlready).toBe(false);
  expect(readyTiming.elapsedMs).toBeLessThan(1000);
  expect(readyTiming.cachedTheme).toContain('"theme":"dark"');

  // Background hydration still completes cleanly afterward and hides the startup activity bar.
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { __validationFinishedAt: number }).__validationFinishedAt > 0
      )
    )
    .toBe(true);
  await expect(page.locator('[data-testid="startup-hydrating"]')).toHaveCount(0);
});
