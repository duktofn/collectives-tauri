import { createStore, reconcile } from "solid-js/store";

export interface EditorTab {
  entryId: string;
  path: string;
  label: string;
}

export function normalizeTabPath(path: string): string {
  return path.replace(/\\/g, "/").toLowerCase();
}

export function isSameTabPath(left: string | null | undefined, right: string | null | undefined): boolean {
  if (!left || !right) return false;
  return normalizeTabPath(left) === normalizeTabPath(right);
}

export function tabLabelForPath(path: string): string {
  return path.split(/[/\\]/).pop()?.replace(/\.md$/i, "") || path;
}

interface EditorTabsState {
  tabsByCollection: Record<string, EditorTab[]>;
}

const [state, setState] = createStore<EditorTabsState>({
  tabsByCollection: {},
});

export const editorTabsStore = {
  state,

  getTabs(collectionId: string | null): EditorTab[] {
    if (!collectionId) return [];
    return state.tabsByCollection[collectionId] ?? [];
  },

  hasPath(collectionId: string | null, path: string | null | undefined): boolean {
    if (!collectionId || !path) return false;
    const normalized = normalizeTabPath(path);
    return (state.tabsByCollection[collectionId] ?? []).some(
      (tab) => normalizeTabPath(tab.path) === normalized
    );
  },

  ensureTab(collectionId: string, entryId: string, path: string): void {
    if (!collectionId || !path) return;
    const normalized = normalizeTabPath(path);
    const label = tabLabelForPath(path);
    const current = state.tabsByCollection[collectionId] ?? [];
    const existingIndex = current.findIndex((tab) => normalizeTabPath(tab.path) === normalized);
    if (existingIndex >= 0) {
      const existing = current[existingIndex];
      if (existing.entryId === entryId && existing.path === path && existing.label === label) {
        return;
      }
      setState(
        "tabsByCollection",
        collectionId,
        current.map((tab, index) => (index === existingIndex ? { entryId, path, label } : tab))
      );
      return;
    }
    setState("tabsByCollection", collectionId, [...current, { entryId, path, label }]);
  },

  /** Returns the neighbor tab to activate if closing the active tab (right neighbor first, then left). */
  getNextTabAfterClose(collectionId: string, path: string): EditorTab | null {
    const current = state.tabsByCollection[collectionId] ?? [];
    const normalized = normalizeTabPath(path);
    const index = current.findIndex((tab) => normalizeTabPath(tab.path) === normalized);
    if (index < 0) return null;
    if (index + 1 < current.length) return current[index + 1];
    if (index - 1 >= 0) return current[index - 1];
    return null;
  },

  removeTab(collectionId: string, path: string): void {
    if (!collectionId || !path) return;
    const current = state.tabsByCollection[collectionId];
    if (!current || current.length === 0) return;
    const normalized = normalizeTabPath(path);
    const next = current.filter((tab) => normalizeTabPath(tab.path) !== normalized);
    if (next.length !== current.length) {
      setState("tabsByCollection", collectionId, next);
    }
  },

  clearCollection(collectionId: string): void {
    if (!collectionId || !state.tabsByCollection[collectionId]) return;
    setState("tabsByCollection", collectionId, []);
  },

  resetForTests(): void {
    setState("tabsByCollection", reconcile({}));
  },
};
