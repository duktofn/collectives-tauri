import { createSignal, onCleanup, onMount } from 'solid-js';
import { createQuickNotesWorkspace } from '../../features/quickNotes/application';
import { loadSettings } from '../../features/settings';
import { applyThemeSettings } from '../../lib/themeEngine';
import { getCurrentAppWindow, quickNotesTopmostKey, quickNotesPositionKey } from '../../platform';
import { QuickNotesPanel } from './QuickNotesPanel';
import '../../App.css';

export function QuickNotesCompanion() {
  const workspace = createQuickNotesWorkspace();
  const [topmost, setTopmost] = createSignal(false);
  const [error, setError] = createSignal('');
  const [pending, setPending] = createSignal(false);
  let closing = false;
  let disposed = false;
  let unlistenMoved: (() => void) | undefined;
  let unlisten: (() => void) | undefined;
  const nativeWindow = getCurrentAppWindow();
  let positionGeneration = 0;
  const rememberPosition = async () => {
    const generation = ++positionGeneration;
    const [position, scale] = await Promise.all([nativeWindow.outerPosition(), nativeWindow.scaleFactor()]);
    if (generation !== positionGeneration || disposed) return;
    localStorage.setItem(quickNotesPositionKey, JSON.stringify({ x: position.x / scale, y: position.y / scale }));
  };
  const close = async () => {
    if (closing || pending()) return;
    closing = true;
    try { await rememberPosition(); if (await workspace.close()) await nativeWindow.destroy(); }
    catch (cause) { setError(String(cause)); }
    finally { closing = false; }
  };
  onMount(() => {
    document.title = 'Quick Notes — Collectives';
    void (async () => {
      try {
        await nativeWindow.setTitle('Quick Notes — Collectives');
        const remove = await nativeWindow.onCloseRequested(event => { event.preventDefault(); void close(); });
        if (disposed) { remove(); return; }
        unlisten = remove;
        const moved = await nativeWindow.onMoved(() => { void rememberPosition().catch(cause => setError('Could not remember position: ' + String(cause))); });
        if (disposed) { moved(); return; }
        unlistenMoved = moved;
        try { applyThemeSettings(await loadSettings()); } catch (cause) { setError('Could not load appearance: ' + String(cause)); }
        const pinned = localStorage.getItem(quickNotesTopmostKey) === 'true';
        await nativeWindow.setAlwaysOnTop(pinned); setTopmost(pinned);
        await workspace.open();
      } catch (cause) { setError(String(cause)); }
      finally {
        if (!disposed) {
          try { await nativeWindow.show(); await nativeWindow.setFocus(); }
          catch (cause) { setError(String(cause)); }
        }
      }
    })();
  });
  onCleanup(() => { disposed = true; unlisten?.(); unlistenMoved?.(); });
  const changeTopmost = async (value: boolean) => {
    if (pending() || closing) return;
    const previous = topmost(); setTopmost(value); setPending(true); setError('');
    try {
      await nativeWindow.setAlwaysOnTop(value);
      try { localStorage.setItem(quickNotesTopmostKey, String(value)); }
      catch (cause) { await nativeWindow.setAlwaysOnTop(previous); throw cause; }
      setTopmost(value);
    } catch (cause) { setTopmost(previous); setError('Could not change Always on top: ' + String(cause)); }
    finally { setPending(false); }
  };
  return <QuickNotesPanel workspace={workspace} onClose={() => void close()}
    onDrag={() => { void nativeWindow.startDragging().catch(cause => setError(String(cause))); }}
    onMinimize={() => { void nativeWindow.minimize().catch(cause => setError(String(cause))); }}
    settings={<label class="quick-notes-pin-setting"><input type="checkbox" checked={topmost()} disabled={pending()} onChange={event => void changeTopmost(event.currentTarget.checked)} />Always on top</label>}
    windowError={error()} />;
}
