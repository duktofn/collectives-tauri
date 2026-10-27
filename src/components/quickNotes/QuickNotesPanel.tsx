import { createEffect, createSignal, createUniqueId, For, onCleanup, Show } from 'solid-js';
import { ModalLayer } from '../common/ModalLayer';
import { Icon } from '../common/Icon';
import { QuickNoteEditor } from './QuickNoteEditor';
import { quickNoteDisplayTitle, type QuickNote, type QuickNotesWorkspace } from '../../features/quickNotes/application';
import type { JournalEntry } from '../../features/quickNotes/recoveryJournal';
import './QuickNotes.css';

export function QuickNotesPanel(props: { workspace: QuickNotesWorkspace }) {
  const id = createUniqueId();
  let editorRegion!: HTMLElement;
  const [libraryOpen, setLibraryOpen] = createSignal(false);
  const [state, setState] = createSignal(props.workspace.state());
  const [deleting, setDeleting] = createSignal<QuickNote>();
  const [discarding, setDiscarding] = createSignal<'active' | JournalEntry>();
  onCleanup(props.workspace.subscribe(setState));
  createEffect(() => { if (!state().isOpen) setLibraryOpen(false); });
  const pick = async (action: () => Promise<boolean>) => { if (await action()) { setLibraryOpen(false); queueMicrotask(() => editorRegion.querySelector<HTMLElement>('[contenteditable="true"]')?.focus()); } };
  const blocked = () => state().busy || Boolean(deleting() || discarding());
  const prepareDelete = async () => { const note = await props.workspace.prepareDelete(); if (note) setDeleting(note); };
  const close = () => { if (!blocked()) void props.workspace.close(); };
  const confirmDelete = async () => { const target = deleting(); if (!target) return; setDeleting(undefined); await props.workspace.deleteConfirmed(target); };
  const confirmDiscard = async () => {
    const target = discarding(); setDiscarding(undefined);
    if (target === 'active') await props.workspace.useSavedAfterReview();
    else if (target) await props.workspace.discardRecoveryAfterReview(target);
  };
  return <ModalLayer isOpen={state().isOpen} labelledBy={`${id}-title`} describedBy={`${id}-description`}
    onClose={close} pending={blocked()} contentClass="quick-notes-panel" overlayClass="quick-notes-backdrop">
    <header class="quick-notes-header"><div><h2 id={`${id}-title`}>Quick Notes</h2><p id={`${id}-description`}>Global notes. Drag the bottom-right corner to resize.</p></div>
      <div class="quick-notes-header-actions">
      <button type="button" class="btn btn-text" aria-label="Show Quick Notes library" aria-expanded={libraryOpen()} aria-controls={`${id}-library`} disabled={blocked()} onClick={() => setLibraryOpen(!libraryOpen())}><Icon name="list" size={15} /><span>Notes</span><Show when={state().recoveries.length}><span class="quick-notes-recovery-count">{state().recoveries.length}</span></Show></button>
      <button type="button" class="btn btn-text" aria-label="New Quick Note" title="New Quick Note" disabled={blocked()} onClick={() => void pick(() => props.workspace.create())}><Icon name="plus" size={17} /></button>
      <button type="button" class="btn btn-text" aria-label="Close Quick Notes" disabled={blocked()} onClick={close}><Icon name="close" size={18} /></button></div>
    </header>
    <Show when={state().error}><p class="quick-note-error quick-notes-global-error" role="alert">{state().error}</p></Show>
    <Show when={state().recoveryErrors.length}><div class="quick-note-error" role="alert">Some recovery data needs attention. Original data has been kept.<For each={state().recoveryErrors}>{message => <p>{message}</p>}</For></div></Show>
    <div class="quick-notes-layout">
      <Show when={libraryOpen()}><aside id={`${id}-library`} class="quick-notes-list" aria-label="Quick Notes library">
        <div class="quick-notes-list-heading"><span>Your notes</span><button type="button" class="btn btn-text" disabled={blocked()} onClick={() => void props.workspace.refresh()}>Refresh</button></div>
        <nav aria-label="Quick Notes"><For each={state().notes}>{note => <button type="button" class="quick-notes-note" data-note-id={note.id}
          aria-current={state().active?.note.id === note.id ? 'true' : undefined} disabled={blocked()}
          onClick={() => void pick(() => props.workspace.select(note.id))}>
          <strong>{state().active?.note.id === note.id ? quickNoteDisplayTitle(state().active!.title, state().active!.content) : note.displayTitle}</strong>
          <span>{new Date(note.updatedAt).toLocaleDateString()}</span>
        </button>}</For></nav>
        <Show when={!state().notes.length && !state().busy}><p class="quick-notes-hint">No notes yet. Capture your first thought.</p></Show>
        <Show when={state().recoveries.length}><section class="quick-notes-recoveries" aria-label="Recovered Quick Notes"><h3>Recovered drafts</h3>
          <For each={state().recoveries}>{entry => <button type="button" class="quick-notes-note" disabled={blocked()} onClick={() => void pick(() => props.workspace.recover(entry))}>
            <strong>{quickNoteDisplayTitle(entry.draft.title, entry.draft.content)}</strong><span>Review recovered text</span>
          </button>}</For>
        </section></Show>
      </aside></Show>
      <main ref={editorRegion} class="quick-notes-content" aria-label="Quick Note editor">
        <Show when={state().active ? state().activeKey : 0} keyed fallback={<Show when={state().orphan} fallback={<div class="quick-notes-empty"><Icon name="edit" size={28} /><h3>Keep a thought close</h3><p>Create a note or open one from your list. You can come back to it from any collection.</p></div>}>
          {entry => <section class="quick-notes-orphan"><h3>Recovered draft</h3><p>The original saved note is missing. Your recovered text has been kept.</p>
            <textarea aria-label="Recovered Quick Note text" readOnly value={entry().draft.content} />
            <button class="btn btn-primary" disabled={blocked()} onClick={() => void props.workspace.saveOrphanAsNew()}>Save as a new Quick Note</button>
            <button class="btn btn-text" disabled={blocked()} onClick={() => setDiscarding(entry())}>Discard recovered draft…</button>
          </section>}
        </Show>}>
          {key => <QuickNoteEditor state={state().active!} viewKey={key} disabled={blocked()}
            onChange={content => props.workspace.edit(content, undefined, key)} onSave={() => { void props.workspace.flush(); }}
            onRename={title => props.workspace.rename(title)} onDelete={() => void prepareDelete()}
            onKeepDraft={() => { void props.workspace.keepDraft(); }} onUseSaved={() => setDiscarding('active')} />}
        </Show>
      </main>
    </div>
    <Show when={deleting()}>{note => <ModalLayer isOpen labelledBy={`${id}-delete`} onClose={() => setDeleting(undefined)} contentClass="quick-notes-confirm">
      <h2 id={`${id}-delete`}>Delete Quick Note permanently?</h2><p>“{quickNoteDisplayTitle(note().title, note().content)}” and its recovered drafts will be deleted. This cannot be undone.</p>
      <pre>{note().content}</pre><div><button class="btn btn-secondary" onClick={() => setDeleting(undefined)}>Cancel</button><button class="btn btn-danger" onClick={() => void confirmDelete()}>Delete permanently</button></div>
    </ModalLayer>}</Show>
    <Show when={discarding()}><ModalLayer isOpen labelledBy={`${id}-discard`} onClose={() => setDiscarding(undefined)} contentClass="quick-notes-confirm">
      <h2 id={`${id}-discard`}>Discard this local draft?</h2><p>The local recovery text will be removed. The saved note will stay as it is.</p>
      <div><button class="btn btn-secondary" onClick={() => setDiscarding(undefined)}>Cancel</button><button class="btn btn-danger" onClick={() => void confirmDiscard()}>Discard draft</button></div>
    </ModalLayer></Show>
  </ModalLayer>;
}
