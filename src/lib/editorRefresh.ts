/** Allows topbar controls outside the editor to trigger a clean render refresh. */
let refreshHandler: (() => void) | null = null;

export function registerEditorRenderRefresh(fn: () => void): () => void {
  refreshHandler = fn;
  return () => {
    if (refreshHandler === fn) {
      refreshHandler = null;
    }
  };
}

export function requestEditorRenderRefresh(): void {
  refreshHandler?.();
}
