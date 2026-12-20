import type { Settings } from "../types";

const STARTUP_THEME_KEY = "collectives:startup-theme:v1";

export interface StartupThemeSnapshot {
  theme?: string;
  background?: string;
  surface?: string;
  text?: string;
  secondaryText?: string;
  accent?: string;
  fontScale?: number;
  noteLayout?: "centered" | "wide";
  noteWidth?: number;
  tabWidth?: number;
}

let startupOriginMs: number | null = null;

export function markStartupOrigin(now: number = typeof performance !== "undefined" ? performance.now() : 0): number {
  if (startupOriginMs === null) {
    startupOriginMs = now;
  }
  return startupOriginMs;
}

export function getStartupOrigin(): number {
  if (startupOriginMs === null) {
    startupOriginMs = typeof performance !== "undefined" ? performance.now() : 0;
  }
  return startupOriginMs;
}

export function resetStartupOriginForTests(origin: number | null = null): void {
  startupOriginMs = origin;
}

export function cacheStartupTheme(settings: Settings): void {
  if (typeof localStorage === "undefined") return;
  try {
    const snapshot: StartupThemeSnapshot = {
      theme: settings.theme,
      background: settings.themeColors?.background,
      surface: settings.themeColors?.surface,
      text: settings.themeColors?.text,
      secondaryText: settings.themeColors?.secondaryText,
      accent: settings.colorAccent,
      fontScale: settings.fontScale,
      noteLayout: settings.noteLayout,
      noteWidth: settings.noteWidth,
      tabWidth: settings.tabWidth,
    };
    localStorage.setItem(STARTUP_THEME_KEY, JSON.stringify(snapshot));
  } catch {
    /* Storage quota/privacy errors never block applying settings. */
  }
}

export function readCachedStartupTheme(): StartupThemeSnapshot | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(STARTUP_THEME_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as StartupThemeSnapshot | null;
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

/** Synchronously apply the last persisted theme variables before the main App bundle loads. */
export function applyCachedStartupTheme(): StartupThemeSnapshot | null {
  if (typeof document === "undefined") return null;
  const cached = readCachedStartupTheme();
  if (!cached) return null;
  const root = document.documentElement;
  if (cached.theme === "dark" || cached.theme === "light") {
    root.setAttribute("data-theme", cached.theme);
  } else {
    root.removeAttribute("data-theme");
  }
  if (cached.background) root.style.setProperty("--bg-primary", cached.background);
  if (cached.surface) root.style.setProperty("--bg-secondary", cached.surface);
  if (cached.text) root.style.setProperty("--color-text-primary", cached.text);
  if (cached.secondaryText) root.style.setProperty("--color-text-secondary", cached.secondaryText);
  if (cached.accent) root.style.setProperty("--color-accent", cached.accent);
  if (typeof cached.fontScale === "number" && cached.fontScale > 0) {
    root.style.setProperty("--font-scale", String(cached.fontScale));
  }
  if (cached.noteLayout) {
    root.dataset.noteLayout = cached.noteLayout === "wide" ? "wide" : "centered";
  }
  if (typeof cached.noteWidth === "number" && cached.noteWidth > 0) {
    root.style.setProperty("--note-column-width", `${Math.max(480, Math.min(1200, cached.noteWidth))}px`);
  }
  if (typeof cached.tabWidth === "number" && cached.tabWidth > 0) {
    root.style.setProperty("--tab-width", `${Math.max(100, Math.min(280, cached.tabWidth))}px`);
  }
  return cached;
}
