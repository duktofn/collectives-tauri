import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { availableMonitors, currentMonitor } from '@tauri-apps/api/window';

export const quickNotesTopmostKey = 'collectives:quick-notes:always-on-top:v1';
export const quickNotesPositionKey = 'collectives:quick-notes:position:v1';
let launching: Promise<void> | undefined;

export function openQuickNotesWindow(): Promise<void> {
  if (launching) return launching;
  launching = (async () => {
    const existing = await WebviewWindow.getByLabel('quick-notes');
    if (existing) { await existing.unminimize(); await existing.show(); await existing.setFocus(); return; }
    let stored: { x: number; y: number } | undefined;
    try {
      const candidate = JSON.parse(localStorage.getItem(quickNotesPositionKey) ?? 'null') as { x?: unknown; y?: unknown } | null;
      if (candidate && typeof candidate.x === 'number' && Number.isFinite(candidate.x) && typeof candidate.y === 'number' && Number.isFinite(candidate.y)) stored = { x: candidate.x, y: candidate.y };
    } catch { /* Invalid position must not prevent capture. */ }
    const monitors = stored ? await availableMonitors() : [];
    const monitor = monitors.find(item => {
      const { position, size } = item.workArea; const scale = item.scaleFactor;
      return stored && stored.x >= position.x / scale && stored.y >= position.y / scale
        && stored.x < (position.x + size.width) / scale && stored.y < (position.y + size.height) / scale;
    }) ?? await currentMonitor();
    const scale = monitor?.scaleFactor ?? 1;
    const area = monitor?.workArea;
    const availableWidth = area ? area.size.width / scale : window.screen.availWidth;
    const availableHeight = area ? area.size.height / scale : window.screen.availHeight;
    const width = Math.min(Math.max(280, availableWidth / 4), availableWidth - 32);
    const height = Math.min(Math.max(260, availableHeight / 2), availableHeight - 64);
    const left = (area?.position.x ?? 0) / scale;
    const top = (area?.position.y ?? 0) / scale;
    const x = stored ? Math.max(left + 8, Math.min(stored.x, left + availableWidth - width - 8)) : left + (availableWidth - width) / 2;
    const y = stored ? Math.max(top + 8, Math.min(stored.y, top + availableHeight - height - 8)) : top + (availableHeight - height) / 2;
    const companion = new WebviewWindow('quick-notes', {
      url: 'index.html?surface=quick-notes', title: 'Quick Notes — Collectives',
      width, height, minWidth: Math.min(280, width), minHeight: Math.min(260, height),
      x, y,
      decorations: false, resizable: true, visible: false, focus: false,
    });
    await new Promise<void>((resolve, reject) => {
      void companion.once('tauri://created', () => resolve());
      void companion.once('tauri://error', event => reject(new Error(String(event.payload))));
    });
  })().finally(() => { launching = undefined; });
  return launching;
}
