import { Icon } from '../common/Icon';
import { createEffect, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { EditorState, Compartment, Transaction } from '@codemirror/state';
import { completionStatus } from '@codemirror/autocomplete';
import { EditorView, placeholder } from '@codemirror/view';
import { getBaseExtensionsForFile, getExtensionsForMode } from '../../lib/cm-extensions/markdown-mode';
import { editorSessionKeyFacet } from '../../lib/cm-extensions/editor-session';
import { quickNoteDisplayTitle, type QuickNoteSessionState } from '../../features/quickNotes/application';

export function QuickNoteEditor(props: {
  state: QuickNoteSessionState;
  viewKey: number;
  disabled: boolean;
  onChange: (content: string) => boolean;
  onSave: () => void;
  onRename: (title: string | null) => Promise<boolean>;
  onDelete: () => void;
  onKeepDraft: () => void;
  onUseSaved: () => void;
}) {
  let host!: HTMLDivElement;
  let view: EditorView | undefined;
  let syncing = false;
  let syncGeneration = 0;
  let focused = false;
  let completionEscape = false;
  const rememberCompletion = (event: KeyboardEvent) => {
    completionEscape = event.key === 'Escape' && Boolean(view && completionStatus(view.state) !== null);
  };
  const editable = new Compartment();
  const [renaming, setRenaming] = createSignal(false);
  const [name, setName] = createSignal('');
  const title = () => quickNoteDisplayTitle(props.state.title, props.state.content);
  const status = () => {
    const state = props.state;
    if (state.status === 'conflict') return 'Save conflict';
    if (state.status === 'missing') return 'Saved note missing';
    if (!state.journalSafe && state.dirty) return 'Not yet safe — save needed';
    if (state.status === 'error') return 'Save failed';
    if (state.saving) return 'Saving…';
    return state.dirty ? 'Pending save' : 'Saved';
  };
  onMount(() => {
    view = new EditorView({ parent: host, state: EditorState.create({ doc: props.state.content, extensions: [
      getBaseExtensionsForFile('markdown'), getExtensionsForMode('edit-source'), EditorView.lineWrapping, placeholder('Write a quick note…'),
      editorSessionKeyFacet.of(`quick-note:${props.state.note.id}:${props.viewKey}`),
      editable.of([EditorState.readOnly.of(props.disabled), EditorView.editable.of(!props.disabled)]),
      EditorView.contentAttributes.of({ role: 'textbox', tabindex: '0', 'aria-label': 'Quick Note content', 'aria-multiline': 'true' }),
      EditorView.updateListener.of(update => {
        if (update.docChanged && !syncing) props.onChange(update.state.doc.toString());
      }),
      EditorView.domEventHandlers({ keydown(event) {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
          event.preventDefault(); event.stopPropagation(); props.onSave(); return true;
        }
        return false;
      } }),
    ] }) });
    host.addEventListener('keydown', rememberCompletion, true);
    view.focus();
  });
  createEffect(() => {
    const content = props.state.content;
    const disabled = props.disabled;
    const generation = ++syncGeneration;
    queueMicrotask(() => {
      if (!view || generation !== syncGeneration) return;
      if (content !== view.state.doc.toString()) {
        syncing = true;
        try { view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content }, annotations: Transaction.addToHistory.of(false) }); }
        finally { syncing = false; }
      }
      if (view.state.readOnly !== disabled) view.dispatch({ effects: editable.reconfigure([EditorState.readOnly.of(disabled), EditorView.editable.of(!disabled)]) });
      if (!disabled && !focused) { focused = true; view.focus(); }
    });
  });
  onCleanup(() => { host.removeEventListener('keydown', rememberCompletion, true); ++syncGeneration; view?.destroy(); view = undefined; });
  let renamingInFlight = false;
  const rename = async (focusEditor: boolean) => {
    if (!renaming() || renamingInFlight) return;
    renamingInFlight = true;
    try { if (await props.onRename(name())) { setRenaming(false); if (focusEditor) view?.focus(); } }
    finally { renamingInFlight = false; }
  };
  const beginRename = () => { setName(title()); setRenaming(true); };
  return <div class="quick-note-editor">
    <div class="quick-note-heading">
      <div class="quick-note-title-group"><Show when={renaming()} fallback={<h3 title={title()}><button class="quick-note-title-button" type="button" title="Click to rename" disabled={props.disabled} onClick={beginRename}>{title()}</button></h3>}>
        <input class="quick-note-title-input" aria-label="Quick Note title" value={name()} disabled={props.disabled}
          ref={element => queueMicrotask(() => { element.focus(); element.select(); })}
          onInput={event => setName(event.currentTarget.value)} onBlur={() => void rename(false)} onKeyDown={event => {
            if (event.isComposing) { event.stopPropagation(); return; }
            if (event.key === 'Enter') { event.preventDefault(); event.stopPropagation(); void rename(true); }
            if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); setRenaming(false); view?.focus(); }
          }} />
      </Show><span class="quick-note-save-status" role="status" data-save-state={props.state.status}>{status()}</span></div>
      <div class="quick-note-actions">
        <button type="button" class="btn btn-text" disabled={props.disabled} onClick={props.onSave}>Save now</button>
        <button type="button" class="btn btn-text" disabled={props.disabled} aria-label="Delete" title="Delete" onClick={props.onDelete}><Icon name="trash" size={14} /></button>
      </div>
    </div>
    <Show when={props.state.title !== null && !renaming()}><button class="quick-note-auto-title" type="button" disabled={props.disabled} onClick={() => void props.onRename(null)}>Use first line as title</button></Show>
    <Show when={props.state.error}><div class="quick-note-error" role="alert">{props.state.error}</div></Show>
    <Show when={props.state.status === 'conflict' || props.state.status === 'missing'}>
      <section class="quick-note-conflict" aria-label="Quick Note save review">
        <strong>Review before continuing</strong>
        <p>Your local text is kept in the editor. The latest saved version is shown below.</p>
        <pre>{props.state.note.content}</pre>
        <Show when={props.state.status === 'conflict'}><button class="btn btn-secondary" disabled={props.disabled} onClick={props.onKeepDraft}>Replace saved version with my draft</button></Show>
        <button class="btn btn-text" disabled={props.disabled} onClick={props.onUseSaved}>Discard local draft…</button>
      </section>
    </Show>
    <div class="quick-note-cm" ref={host} onKeyDown={event => {
      if (event.isComposing || event.key === 'Escape' && completionEscape) event.stopPropagation();
    }} />
  </div>;
}
