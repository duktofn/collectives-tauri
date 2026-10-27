import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQuickNotesWorkspace, quickNoteDisplayTitle, RecoveryJournal, type QuickNote, type QuickNoteSummary, type WriteQuickNoteResult, type DeleteQuickNoteResult } from './application';
import { createAppCloseTransactionHandler } from '../../workflows/AppLifecycleWorkflow';
import { createOperationLeaseRegistry } from '../../workflows/operationLease';
function fixture() {
  const notes = new Map<string, QuickNote>();
  const api = {
    list: vi.fn(async (): Promise<QuickNoteSummary[]> => [...notes.values()].map(({ content, writeId: _writeId, ...note }) => ({ ...note, displayTitle: quickNoteDisplayTitle(note.title, content) }))),
    read: vi.fn(async (id: string) => notes.has(id) ? { ...notes.get(id)! } : null),
    create: vi.fn(async (title: string | null, content: string) => {
      const note = { id: crypto.randomUUID(), title, content, revision: 1, updatedAt: Date.now(), writeId: crypto.randomUUID() };
      notes.set(note.id, note); return { ...note };
    }),
    write: vi.fn(async (id: string, revision: number, title: string | null, content: string, writeId: string): Promise<WriteQuickNoteResult> => {
      const current = notes.get(id); if (!current) return { kind: 'notFound', id };
      if (current.revision !== revision) return { kind: 'stale', current: { ...current } };
      const note = { ...current, title, content, writeId, revision: revision + 1, updatedAt: Date.now() };
      notes.set(id, note); return { kind: 'saved', note: { ...note } };
    }),
    delete: vi.fn(async (id: string, revision: number, confirmed: boolean): Promise<DeleteQuickNoteResult> => {
      if (!confirmed) return { kind: 'confirmationRequired' };
      const current = notes.get(id); if (!current) return { kind: 'notFound', id };
      if (current.revision !== revision) return { kind: 'stale', current: { ...current } };
      notes.delete(id); return { kind: 'deleted', id };
    }),
  };
  const journal = new RecoveryJournal(localStorage);
  const workspace = createQuickNotesWorkspace(journal, api);
  return { workspace, journal, notes, api };
}
beforeEach(() => { localStorage.clear(); vi.useFakeTimers(); });
afterEach(() => { vi.clearAllTimers(); vi.useRealTimers(); });
describe('Quick Notes workspace', () => {
  it.each([[null, '', 'Untitled'], [null, '\n \nTiếng Việt 🌱\nSecond', 'Tiếng Việt 🌱'], ['Manual', 'Changed first line', 'Manual'], ['', 'First\nSecond', 'First']] as const)('derives title %j / %j', (title, content, expected) => {
    expect(quickNoteDisplayTitle(title, content)).toBe(expected);
  });
  it('creates a new blank note on every closed-to-open panel transition and keeps existing notes', async () => {
    const { workspace, notes } = fixture(); expect(await workspace.open()).toBe(true);
    const first = workspace.state().active!.note.id;
    workspace.edit('First idea'); expect(await workspace.close()).toBe(true);
    expect(await workspace.open()).toBe(true);
    expect(workspace.state().active!.note.id).not.toBe(first); expect(workspace.state().active!.content).toBe('');
    expect(notes.get(first)!.content).toBe('First idea'); expect(notes.size).toBe(2);
  });
  it('persists a manual title while body changes and allows restoring first-line titles', async () => {
    const { workspace, notes } = fixture(); await workspace.open();
    workspace.edit('\nTitle 🌱\nBody'); await workspace.flush();
    expect(workspace.state().notes[0].displayTitle).toBe('Title 🌱');
    expect(await workspace.rename('Manual')).toBe(true); workspace.edit('Different first line'); await workspace.flush();
    expect([...notes.values()][0].title).toBe('Manual'); expect(workspace.state().notes[0].displayTitle).toBe('Manual');
    await workspace.rename(null); expect(workspace.state().notes[0].displayTitle).toBe('Different first line');
  });
  it('flushes rapid input before switching and rejects stale editor callbacks', async () => {
    const { workspace, notes } = fixture(); await workspace.open(); const first = workspace.state().active!.note.id;
    const oldKey = workspace.state().activeKey;
    for (let i = 0; i < 100; i++) workspace.edit(`rapid ${i}`);
    await workspace.create(); const second = workspace.state().active!.note.id;
    expect(notes.get(first)!.content).toBe('rapid 99'); expect(workspace.edit('wrong target', undefined, oldKey)).toBe(false);
    workspace.edit('second'); await workspace.select(first);
    expect(notes.get(second)!.content).toBe('second'); expect(workspace.state().active!.content).toBe('rapid 99');
  });
  it('keeps failed/unsafe notes open and prevents app destruction until retry succeeds', async () => {
    const { workspace, api } = fixture(); await workspace.open(); workspace.edit('important');
    const nativeWrite = api.write.getMockImplementation()!;
    api.write.mockRejectedValue(new Error('disk full'));
    const destroy = vi.fn(async () => {});
    const close = createAppCloseTransactionHandler(createOperationLeaseRegistry(), () => workspace.flush(), destroy);
    await close({ preventDefault: vi.fn() }); expect(destroy).not.toHaveBeenCalled();
    expect(workspace.state().isOpen).toBe(true); expect(workspace.state().active!.content).toBe('important');
    expect(await workspace.close()).toBe(false); expect(workspace.state().isOpen).toBe(true);
    api.write.mockImplementation(nativeWrite); await close({ preventDefault: vi.fn() }); expect(destroy).toHaveBeenCalledOnce();
  });
  it('does not issue deletion until confirmation and rejects a changed target revision', async () => {
    const { workspace, notes, api } = fixture(); await workspace.open(); workspace.edit('saved');
    const target = (await workspace.prepareDelete())!; expect(api.delete).not.toHaveBeenCalled();
    notes.set(target.id, { ...target, content: 'external newer', revision: target.revision + 1, writeId: crypto.randomUUID() });
    expect(await workspace.deleteConfirmed(target)).toBe(false); expect(notes.get(target.id)!.content).toBe('external newer');
    expect(workspace.state().active!.content).toBe('saved');
  });
  it('cleans matching recovery keys only after committed deletion, never another note', async () => {
    const { workspace, journal, notes } = fixture(); await workspace.open(); workspace.edit('to delete');
    const target = (await workspace.prepareDelete())!;
    const same = journal.key(), other = journal.key();
    const draft = { version: 1 as const, noteId: target.id, baseRevision: target.revision, content: 'old', title: null, operationId: crypto.randomUUID(), pendingWriteId: null };
    journal.write(same, draft); journal.write(other, { ...draft, noteId: 'different-note' });
    expect(await workspace.deleteConfirmed(target)).toBe(true); expect(notes.has(target.id)).toBe(false);
    expect(journal.read().entries.map(entry => entry.key)).toEqual([other]); expect(workspace.state().active).toBeNull();
  });
  it('requires another review if the saved conflict version changes again', async () => {
    const { workspace, notes } = fixture(); await workspace.open(); const note = workspace.state().active!.note;
    workspace.edit('local'); notes.set(note.id, { ...note, content: 'other', revision: 2, writeId: crypto.randomUUID() });
    expect(await workspace.flush()).toBe(false); expect(workspace.state().active!.status).toBe('conflict');
    notes.set(note.id, { ...notes.get(note.id)!, content: 'even newer', revision: 3, writeId: crypto.randomUUID() });
    expect(await workspace.keepDraft()).toBe(false); expect(notes.get(note.id)!.content).toBe('even newer');
    expect(await workspace.keepDraft()).toBe(true); expect(notes.get(note.id)!.content).toBe('local');
  });
  it('restores journaled text explicitly after restart without overwriting unrelated revisions', async () => {
    const { workspace, notes, api, journal } = fixture(); await workspace.open(); workspace.edit('journal only');
    const entry = journal.read().entries[0]; vi.clearAllTimers();
    const restarted = createQuickNotesWorkspace(journal, api); await restarted.open();
    expect(await restarted.recover(entry)).toBe(true); expect(restarted.state().active!.content).toBe('journal only');
    expect(await restarted.flush()).toBe(true); expect(notes.get(entry.draft.noteId)!.content).toBe('journal only');
  });
  it('never recreates a missing identity from recovery; explicit save creates a different note', async () => {
    const { workspace, notes, journal } = fixture(); await workspace.open(); workspace.edit('orphan');
    const entry = journal.read().entries[0]; notes.delete(entry.draft.noteId); vi.clearAllTimers();
    // Simulate a fresh owner after termination, with the original journal kept.
    const again = fixture(); // fresh API deliberately contains no old native identity
    const recovered = createQuickNotesWorkspace(journal, again.api); await recovered.open();
    expect(await recovered.recover(entry)).toBe(true); expect(recovered.state().orphan?.draft.content).toBe('orphan');
    expect(await recovered.saveOrphanAsNew()).toBe(true); expect(recovered.state().active!.note.id).not.toBe(entry.draft.noteId);
  });
});
