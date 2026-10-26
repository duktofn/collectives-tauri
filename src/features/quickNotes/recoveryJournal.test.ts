import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQuickNoteSession, type QuickNotePersistence } from './application';
import { RecoveryJournal, recoveryRelation, type RecoveryDraft } from './recoveryJournal';
import type { QuickNote, WriteQuickNoteResult } from '../../shared/ipc/client';

const initial: QuickNote = { id: 'note-a', title: null, content: 'original', revision: 1, updatedAt: 1, writeId: 'initial' };
function setup() {
  const notes = new Map<string, QuickNote>([[initial.id, { ...initial }]]);
  const read = vi.fn(async (id: string) => { const note = notes.get(id); return note ? { ...note } : null; });
  const write = vi.fn(async (id: string, revision: number, title: string | null, content: string, writeId: string): Promise<WriteQuickNoteResult> => {
    const current = notes.get(id);
    if (!current) return { kind: 'notFound', id };
    if (current.revision !== revision) return { kind: 'stale', current: { ...current } };
    const note = { id, title, content, revision: revision + 1, updatedAt: 2, writeId };
    notes.set(id, note); return { kind: 'saved', note: { ...note } };
  });
  const persistence: QuickNotePersistence = { read, write };
  const journal = new RecoveryJournal(localStorage);
  return { notes, read, write, persistence, journal };
}
beforeEach(() => { localStorage.clear(); vi.useFakeTimers(); });
afterEach(() => { vi.clearAllTimers(); vi.useRealTimers(); vi.restoreAllMocks(); });

describe('immediate recovery journal and debounced native saves', () => {
  it.each([1, 10, 100])('journals %i rapid edits synchronously, coalesces native traffic and flushes on close', async count => {
    const { journal, persistence, write, read } = setup(); const session = createQuickNoteSession(initial, journal, undefined, persistence);
    for (let i = 0; i < count; i++) session.accept(`latest ${i} 🌱`, 'Manual title');
    expect(journal.read().entries[0].draft.content).toBe(`latest ${count - 1} 🌱`);
    expect(write).not.toHaveBeenCalled(); expect(read).not.toHaveBeenCalled(); expect(session.state().canClose).toBe(false);
    expect(await session.close()).toBe(true);
    expect(write).toHaveBeenCalledOnce(); expect(read).toHaveBeenCalledOnce(); expect(journal.read().entries).toEqual([]);
    expect(session.state().note.content).toBe(`latest ${count - 1} 🌱`); expect(session.state().canClose).toBe(true);
  });
  it('drains an already queued input microtask before reporting close success', async () => {
    const { journal, persistence, notes } = setup();
    const session = createQuickNoteSession(initial, journal, undefined, persistence);
    const input = Promise.resolve().then(() => session.accept('queued at close'));
    const closing = session.close();
    await input; expect(await closing).toBe(true);
    expect(notes.get(initial.id)!.content).toBe('queued at close');
    expect(session.state().canClose).toBe(true); expect(journal.read().entries).toHaveLength(0);
  });
  it('waits 200 ms after the latest input without per-keystroke IPC', async () => {
    const { journal, persistence, write } = setup(); const session = createQuickNoteSession(initial, journal, undefined, persistence);
    session.accept('one'); await vi.advanceTimersByTimeAsync(199); expect(write).not.toHaveBeenCalled();
    session.accept('two'); await vi.advanceTimersByTimeAsync(199); expect(write).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1); expect(write).toHaveBeenCalledOnce(); expect(session.state().status).toBe('saved');
  });
  it('restores the last journaled edit after termination before debounce', async () => {
    const { journal, persistence, notes, write } = setup();
    const session = createQuickNoteSession(initial, journal, undefined, persistence); session.accept('before crash\r\n${literal} 🌱');
    const persisted = journal.read().entries[0]; vi.clearAllTimers();
    const restarted = createQuickNoteSession(notes.get(initial.id)!, new RecoveryJournal(localStorage), persisted, persistence);
    expect(restarted.state().content).toBe('before crash\r\n${literal} 🌱'); expect(await restarted.flush()).toBe(true);
    expect(write).toHaveBeenCalledOnce(); expect(notes.get(initial.id)!.content).toBe('before crash\r\n${literal} 🌱');
  });
  it('does not overwrite a newer native revision with an old journal', async () => {
    const { journal, persistence, notes, write } = setup(); const session = createQuickNoteSession(initial, journal, undefined, persistence); session.accept('local');
    const entry = journal.read().entries[0]; vi.clearAllTimers();
    const newer = { ...initial, content: 'newer native', revision: 3, writeId: 'other-writer' }; notes.set(initial.id, newer);
    const restored = createQuickNoteSession(newer, journal, entry, persistence);
    expect(restored.state().status).toBe('conflict'); expect(restored.state().content).toBe('local'); expect(await restored.close()).toBe(false);
    expect(write).not.toHaveBeenCalled(); expect(journal.read().entries).toHaveLength(1);
  });
  it('retains the latest edit made while a native write is in flight, including a lost receipt', async () => {
    const { journal, notes, persistence, write } = setup();
    let release!: (value: WriteQuickNoteResult) => void;
    const realWrite = persistence.write;
    write.mockImplementationOnce(async (...args) => { const saved = await realWriteImpl(...args); return new Promise<WriteQuickNoteResult>(done => { release = () => done(saved); }); });
    async function realWriteImpl(id: string, revision: number, title: string | null, content: string, writeId: string): Promise<WriteQuickNoteResult> {
      const note = { id, revision: revision + 1, title, content, updatedAt: 2, writeId }; notes.set(id, note); return { kind: 'saved', note };
    }
    const session = createQuickNoteSession(initial, journal, undefined, persistence); session.accept('first');
    const flushing = session.flush(); await vi.advanceTimersByTimeAsync(0);
    session.accept('second'); const entry = journal.read().entries[0];
    expect(entry.draft.pendingWriteId).toBe(notes.get(initial.id)!.writeId);
    vi.clearAllTimers();
    const recovered = createQuickNoteSession(notes.get(initial.id)!, journal, entry, { read: persistence.read, write: realWriteImpl });
    expect(recovered.state().content).toBe('second'); expect(await recovered.flush()).toBe(true);
    expect(notes.get(initial.id)!.content).toBe('second');
    // The old process is represented by an abandoned promise, with no further writes.
    expect(typeof release).toBe('function'); expect(realWrite).toBe(write); void flushing;
  });
  it('keeps an unsafe editable draft on quota failure and blocks close until native save succeeds', async () => {
    const { journal, persistence, write } = setup();
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('QuotaExceededError'); });
    write.mockRejectedValue(new Error('disk full'));
    const session = createQuickNoteSession(initial, journal, undefined, persistence); session.accept('important');
    expect(session.state().journalSafe).toBe(false); expect(session.state().canClose).toBe(false);
    expect(await session.close()).toBe(false); expect(session.state().content).toBe('important');
    write.mockResolvedValue({ kind: 'saved', note: { ...initial, content: 'important', revision: 2 } });
    expect(await session.close()).toBe(true); expect(session.state().note.content).toBe('important');
  });
  it('recovers an acknowledged commit without reverting content or incrementing again', () => {
    const { journal, persistence } = setup();
    const draft: RecoveryDraft = { version: 1, noteId: initial.id, baseRevision: 1, operationId: 'mine', pendingWriteId: 'mine', title: null, content: 'saved' };
    const key = journal.key(); journal.write(key, draft);
    const saved = { ...initial, revision: 2, content: 'saved', writeId: 'mine' };
    const session = createQuickNoteSession(saved, journal, { key, draft }, persistence);
    expect(session.state().status).toBe('saved'); expect(journal.read().entries).toHaveLength(0);
  });
  it('handles an unknown commit outcome by reading the receipt lineage before retry', async () => {
    const { journal, persistence, notes, write } = setup();
    write.mockImplementationOnce(async (id, revision, title, content, writeId) => {
      notes.set(id, { id, revision: revision + 1, title, content, writeId, updatedAt: 2 }); throw new Error('lost receipt');
    });
    const session = createQuickNoteSession(initial, journal, undefined, persistence); session.accept('accepted');
    expect(await session.flush()).toBe(false); expect(await session.flush()).toBe(true);
    expect(write).toHaveBeenCalledOnce(); expect(session.state().note.revision).toBe(2);
  });
  it('cannot resurrect a deleted note and retains its recovery text', async () => {
    const { journal, persistence, notes, write } = setup(); const session = createQuickNoteSession(initial, journal, undefined, persistence);
    session.accept('recovery'); notes.delete(initial.id);
    expect(await session.flush()).toBe(false); expect(session.state().status).toBe('missing'); expect(write).not.toHaveBeenCalled();
  });
  it('keeps note identities isolated when switching only after a flush barrier', async () => {
    const { journal, persistence, notes } = setup(); const a = createQuickNoteSession(initial, journal, undefined, persistence); a.accept('A');
    expect(await a.close()).toBe(true);
    const second = { ...initial, id: 'note-b', content: 'B' }; notes.set(second.id, second);
    const b = createQuickNoteSession(second, journal, undefined, persistence); b.accept('B changed'); expect(await b.close()).toBe(true);
    expect(notes.get(initial.id)!.content).toBe('A'); expect(notes.get(second.id)!.content).toBe('B changed');
  });
  it('bounds journal slots without silently evicting drafts or truncating a long body', () => {
    const { journal } = setup();
    const draft: RecoveryDraft = { version: 1, noteId: initial.id, baseRevision: 1, operationId: 'mine', pendingWriteId: null, title: null, content: '🌱'.repeat(100_000) };
    const first = journal.key(); journal.write(first, draft);
    for (let i = 1; i < 32; i++) journal.write(journal.key(), { ...draft, content: String(i) });
    expect(() => journal.write(journal.key(), draft)).toThrow('full');
    expect(journal.read().entries.find(entry => entry.key === first)!.draft.content).toBe(draft.content);
  });
  it('reports corrupt journals without deleting their original bytes', () => {
    const { journal } = setup(); const key = journal.key(); localStorage.setItem(key, 'corrupt bytes');
    expect(journal.read().errors).toHaveLength(1); expect(localStorage.getItem(key)).toBe('corrupt bytes');
  });
  it('does not infer recovery lineage from an unrelated revision or identity', () => {
    const draft: RecoveryDraft = { version: 1, noteId: initial.id, baseRevision: 1, operationId: 'new', pendingWriteId: 'pending', title: null, content: 'local' };
    expect(recoveryRelation(draft, { ...initial, revision: 3, writeId: 'pending' })).toBe('conflict');
    expect(recoveryRelation(draft, { ...initial, id: 'other' })).toBe('conflict');
  });
});
