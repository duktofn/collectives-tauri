import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createStartupScheduler,
  STARTUP_MAX_DELAY_MS,
  type StartupProgress,
} from "./startupScheduler";
import {
  applyCachedStartupTheme,
  cacheStartupTheme,
  resetStartupOriginForTests,
} from "../lib/startupThemeCache";

describe("createStartupScheduler", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetStartupOriginForTests(0);
  });

  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.style.cssText = "";
  });

  it("caps startup budget at 1000ms and unlocks the workspace shell even if critical work stalls", () => {
    expect(STARTUP_MAX_DELAY_MS).toBe(1000);
    let clock = 100;
    const states: StartupProgress[] = [];
    const scheduler = createStartupScheduler({
      startedAt: 100,
      now: () => clock,
      onChange: (state) => states.push(state),
    });

    expect(scheduler.state.blockingShell).toBe(false);
    const restoring = createStartupScheduler({
      startedAt: 100,
      expectRestore: true,
      now: () => clock,
      onChange: (state) => states.push(state),
    });
    expect(restoring.state.blockingShell).toBe(true);
    expect(restoring.remainingBudgetMs()).toBe(1000);

    clock = 1100;
    vi.advanceTimersByTime(1000);
    expect(restoring.state.blockingShell).toBe(false);
    expect(restoring.state.stage).toBe("ready");

    scheduler.dispose();
    restoring.dispose();
  });

  it("runs progressive deferred waves within the remaining 1s budget and transitions to ready when complete", async () => {
    let clock = 0;
    const order: string[] = [];
    const scheduler = createStartupScheduler({
      startedAt: 0,
      expectRestore: true,
      now: () => clock,
    });

    scheduler.setStage("loading-workspace", "Opening workspace…", 45);
    expect(scheduler.state.blockingShell).toBe(true);

    // Critical path finishes quickly at 40ms with zero artificial delay.
    clock = 40;
    scheduler.releaseShell("Loading background services…");
    expect(scheduler.state.blockingShell).toBe(false);
    expect(scheduler.state.stage).toBe("hydrating");

    scheduler.scheduleDeferred(16, () => {
      order.push("wave1");
    });
    scheduler.scheduleDeferred(70, () => {
      order.push("wave2");
    });
    // Even a large requested delay is clamped to the remaining 1s startup budget.
    scheduler.scheduleDeferred(5000, () => {
      order.push("wave3");
    });

    clock = 60;
    await vi.advanceTimersByTimeAsync(20);
    expect(order).toEqual(["wave1"]);

    clock = 120;
    await vi.advanceTimersByTimeAsync(60);
    expect(order).toEqual(["wave1", "wave2"]);

    clock = 1000;
    await vi.advanceTimersByTimeAsync(900);
    expect(order).toEqual(["wave1", "wave2", "wave3"]);
    expect(scheduler.state.stage).toBe("ready");

    scheduler.dispose();
  });

  it("cancels all pending deferred waves cleanly on dispose", async () => {
    const spy = vi.fn();
    const scheduler = createStartupScheduler({ startedAt: 0, now: () => 0 });
    scheduler.scheduleDeferred(50, spy);
    scheduler.dispose();
    await vi.advanceTimersByTimeAsync(1000);
    expect(spy).not.toHaveBeenCalled();
  });
});

describe("startupThemeCache", () => {
  afterEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.style.cssText = "";
    delete document.documentElement.dataset.noteLayout;
  });

  it("caches and synchronously applies theme settings for instant first paint", () => {
    cacheStartupTheme({
      theme: "light",
      fontScale: 1.15,
      colorAccent: "#2563eb",
      noteLayout: "wide",
      noteWidth: 840,
      themeColors: {
        background: "#fafafa",
        surface: "#f0f0f0",
        text: "#111111",
        secondaryText: "#555555",
      },
    });

    const applied = applyCachedStartupTheme();
    expect(applied?.theme).toBe("light");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(document.documentElement.style.getPropertyValue("--bg-primary")).toBe("#fafafa");
    expect(document.documentElement.style.getPropertyValue("--color-accent")).toBe("#2563eb");
    expect(document.documentElement.style.getPropertyValue("--font-scale")).toBe("1.15");
    expect(document.documentElement.dataset.noteLayout).toBe("wide");
  });
});
