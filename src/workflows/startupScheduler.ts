import { getStartupOrigin } from "../lib/startupThemeCache";

/** Maximum time (ms) from app launch before the interactive workspace must be unlocked. */
export const STARTUP_MAX_DELAY_MS = 1000;

export type StartupStage =
  | "booting"
  | "loading-workspace"
  | "opening-note"
  | "hydrating"
  | "ready";

export interface StartupProgress {
  stage: StartupStage;
  label: string;
  progress: number;
  blockingShell: boolean;
}

export const READY_STARTUP_PROGRESS: StartupProgress = {
  stage: "ready",
  label: "",
  progress: 100,
  blockingShell: false,
};

interface SchedulerOptions {
  startedAt?: number;
  maxDelayMs?: number;
  expectRestore?: boolean;
  now?: () => number;
  setTimer?: typeof setTimeout;
  clearTimer?: typeof clearTimeout;
  onChange?: (progress: StartupProgress) => void;
}

export interface StartupScheduler {
  readonly state: StartupProgress;
  readonly disposed: boolean;
  elapsedMs(): number;
  remainingBudgetMs(): number;
  setStage(
    stage: StartupStage,
    label: string,
    progress: number,
    options?: { blockingShell?: boolean }
  ): void;
  releaseShell(hydratingLabel?: string): void;
  scheduleDeferred(delayMs: number, task: () => void | Promise<void>): void;
  finish(): void;
  dispose(): void;
}

/**
 * Coordinates Obsidian-style progressive startup:
 * - Zero artificial delay on the critical path.
 * - Background hydration waves yield to the main thread in short slices.
 * - Every scheduled slice and the shell-release watchdog are strictly bounded
 *   to `maxDelayMs` (1000 ms) from app launch.
 */
export function createStartupScheduler(options: SchedulerOptions = {}): StartupScheduler {
  const now = options.now ?? (() => (typeof performance !== "undefined" ? performance.now() : Date.now()));
  const setTimer = options.setTimer ?? ((cb: () => void, ms: number) => setTimeout(cb, ms));
  const clearTimer = options.clearTimer ?? ((id: ReturnType<typeof setTimeout>) => clearTimeout(id));
  const maxDelayMs = Math.max(0, options.maxDelayMs ?? STARTUP_MAX_DELAY_MS);
  const startedAt = options.startedAt ?? getStartupOrigin();

  let disposed = false;
  let deadlineHit = false;
  let shellReleased = !options.expectRestore;
  let pendingDeferred = 0;
  let current: StartupProgress = options.expectRestore
    ? {
        stage: "booting",
        label: "Loading workspace…",
        progress: 18,
        blockingShell: true,
      }
    : {
        stage: "hydrating",
        label: "Preparing workspace…",
        progress: 65,
        blockingShell: false,
      };

  const timers = new Set<ReturnType<typeof setTimeout>>();

  const emit = (next: StartupProgress) => {
    current = next;
    options.onChange?.(current);
  };

  const elapsedMs = () => Math.max(0, now() - startedAt);
  const remainingBudgetMs = () => Math.max(0, maxDelayMs - elapsedMs());

  const clearAllTimers = () => {
    for (const timer of timers) clearTimer(timer);
    timers.clear();
  };

  let deadlineTimer: ReturnType<typeof setTimeout> | undefined;
  const clearDeadline = () => {
    if (deadlineTimer !== undefined) {
      clearTimer(deadlineTimer);
      timers.delete(deadlineTimer);
      deadlineTimer = undefined;
    }
  };

  // Hard 1-second watchdog: never let startup keep the workspace shell waiting beyond maxDelayMs.
  const initialRemaining = remainingBudgetMs();
  if (initialRemaining === 0) {
    deadlineHit = true;
    shellReleased = true;
    current = READY_STARTUP_PROGRESS;
  } else {
    deadlineTimer = setTimer(() => {
      if (disposed) return;
      deadlineTimer = undefined;
      deadlineHit = true;
      shellReleased = true;
      if (current.stage !== "ready") {
        emit(READY_STARTUP_PROGRESS);
      }
    }, initialRemaining);
    timers.add(deadlineTimer);
  }

  options.onChange?.(current);

  const maybeCompleteHydration = () => {
    if (disposed || pendingDeferred > 0 || !shellReleased) return;
    if (current.stage !== "ready") {
      clearDeadline();
      emit(READY_STARTUP_PROGRESS);
    }
  };

  return {
    get state() {
      return current;
    },
    get disposed() {
      return disposed;
    },
    elapsedMs,
    remainingBudgetMs,
    setStage(stage, label, progress, stageOptions) {
      if (disposed) return;
      if (stage === "ready") {
        shellReleased = true;
        clearDeadline();
        emit(READY_STARTUP_PROGRESS);
        return;
      }
      if (deadlineHit) return;
      const blocking =
        stageOptions?.blockingShell !== undefined
          ? stageOptions.blockingShell && !shellReleased
          : current.blockingShell && !shellReleased;
      if (!blocking) shellReleased = true;
      emit({
        stage,
        label,
        progress: Math.max(0, Math.min(100, progress)),
        blockingShell: blocking,
      });
    },
    releaseShell(hydratingLabel) {
      if (disposed) return;
      shellReleased = true;
      if (deadlineHit) {
        if (current.stage !== "ready") emit(READY_STARTUP_PROGRESS);
        return;
      }
      if (hydratingLabel) {
        emit({
          stage: "hydrating",
          label: hydratingLabel,
          progress: Math.max(current.progress, 82),
          blockingShell: false,
        });
      } else if (pendingDeferred === 0) {
        clearDeadline();
        emit(READY_STARTUP_PROGRESS);
      } else {
        emit({ ...current, stage: "hydrating", blockingShell: false });
      }
    },
    scheduleDeferred(delayMs, task) {
      if (disposed) return;
      pendingDeferred += 1;
      const clampedDelay = Math.min(Math.max(0, delayMs), remainingBudgetMs());
      const timer = setTimer(() => {
        timers.delete(timer);
        if (disposed) return;
        Promise.resolve()
          .then(() => task())
          .catch((error) => {
            console.error("Deferred startup task failed:", error);
          })
          .finally(() => {
            pendingDeferred = Math.max(0, pendingDeferred - 1);
            maybeCompleteHydration();
          });
      }, clampedDelay);
      timers.add(timer);
    },
    finish() {
      if (disposed) return;
      shellReleased = true;
      pendingDeferred = 0;
      clearDeadline();
      emit(READY_STARTUP_PROGRESS);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      clearAllTimers();
      deadlineTimer = undefined;
    },
  };
}
