import { quickNotesIpc } from './infrastructure/ipc';
import { RecoveryJournal, recoveryRelation, type JournalEntry, type RecoveryDraft } from './recoveryJournal';
import type { QuickNote, WriteQuickNoteResult } from '../../shared/ipc/client';
export type { QuickNote, QuickNoteSummary, WriteQuickNoteResult, DeleteQuickNoteResult } from '../../shared/ipc/client';
export { RecoveryJournal } from './recoveryJournal';
export const listQuickNotes = quickNotesIpc.list;
export const readQuickNote = quickNotesIpc.read;
export const createQuickNote = quickNotesIpc.create;
export const deleteQuickNote = quickNotesIpc.delete;
export interface QuickNotePersistence {
  read(id: string): Promise<QuickNote | null>;
  write(id: string, revision: number, title: string | null, content: string, writeId: string): Promise<WriteQuickNoteResult>;
}
export interface QuickNoteSessionState {
  note: QuickNote;
  title: string | null;
  content: string;
  dirty: boolean;
  saving: boolean;
  journalSafe: boolean;
  canClose: boolean;
  status: 'saved' | 'journaled' | 'unsafe' | 'saving' | 'error' | 'conflict' | 'missing';
  error: string | null;
}
/** Own one active note. Consumers must await close/flush before switching/hide/Quit.
 * UI wiring is deliberately left to plan tasks 019–021. */
export function createQuickNoteSession(note: QuickNote, journal: RecoveryJournal,
  recovery?: JournalEntry, persistence: QuickNotePersistence = quickNotesIpc) {
  let native = { ...note };
  const key = recovery?.key ?? journal.key();
  let draft: RecoveryDraft = recovery?.draft ? { ...recovery.draft } : {
    version: 1, noteId: note.id, baseRevision: note.revision, operationId: crypto.randomUUID(),
    pendingWriteId: null, title: note.title, content: note.content,
  };
  let dirty = Boolean(recovery), saving = false, journalSafe = true, disposed = false;
  let issue: string | null = null;
  let blocked: 'conflict' | 'missing' | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let inFlight: Promise<boolean> | undefined;
  const listeners = new Set<(value: QuickNoteSessionState) => void>();
  function state(): QuickNoteSessionState {
    return { note: { ...native }, title: draft.title, content: draft.content, dirty, saving, journalSafe,
      canClose: !dirty && !saving && !blocked,
      status: blocked ?? (saving ? 'saving' : !dirty ? 'saved' : issue ? 'error' : journalSafe ? 'journaled' : 'unsafe'), error: issue };
  }
  function emit() { const value = state(); for (const listener of listeners) listener(value); }
  function record() {
    try { journal.write(key, draft); journalSafe = true; }
    catch (cause) { journalSafe = false; issue = `Recovery is not safe yet: ${String(cause)}`; }
  }
  function clearRecord() {
    try { journal.remove(key); journalSafe = true; }
    catch (cause) { issue = `Saved, but recovery cleanup failed: ${String(cause)}`; }
  }
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => { timer = undefined; void commit(); }, 200);
  }
  function reconcile(current: QuickNote | null): boolean {
    if (!current) { blocked = 'missing'; issue = 'This note was deleted. The recovery text is retained.'; return false; }
    const relation = recoveryRelation(draft, current);
    if (relation === 'conflict') { blocked = 'conflict'; issue = 'A newer native revision exists. Review both versions before replacing either.'; native = current; return false; }
    native = current;
    if (relation === 'committed') { dirty = false; clearRecord(); }
    else if (relation === 'ownCommit') { draft.baseRevision = current.revision; draft.pendingWriteId = null; record(); }
    return true;
  }
  if (recovery) {
    if (reconcile(native) && dirty) { record(); schedule(); }
  }
  async function perform(): Promise<boolean> {
    saving = true; issue = null; emit();
    try {
      if (!reconcile(await persistence.read(native.id))) return false;
      if (!dirty) return true;
      const snapshot = { ...draft };
      // Save acknowledgement lineage before dispatch, including for edits that
      // arrive while the native transaction is in flight.
      draft.pendingWriteId = snapshot.operationId; record(); emit();
      const result = await persistence.write(native.id, native.revision, snapshot.title, snapshot.content, snapshot.operationId);
      if (result.kind !== 'saved') {
        if (result.kind === 'stale') { blocked = 'conflict'; native = result.current; issue = 'Native content changed. Review both versions.'; }
        else { blocked = 'missing'; issue = 'This note was deleted. Your draft is retained.'; }
        return false;
      }
      native = result.note;
      if (draft.operationId === snapshot.operationId) { dirty = false; clearRecord(); }
      else { draft.baseRevision = native.revision; draft.pendingWriteId = null; record(); }
      return true;
    } catch (cause) { issue = String(cause); return false; }
    finally { saving = false; emit(); }
  }
  function commit(): Promise<boolean> {
    if (inFlight) return inFlight;
    if (!dirty || disposed || blocked) return Promise.resolve(!dirty && !blocked);
    inFlight = Promise.resolve().then(perform).finally(() => {
      inFlight = undefined;
      // Failed writes wait for explicit retry; avoid an endless error loop.
      if (dirty && !issue && !blocked && !disposed) schedule();
    });
    return inFlight;
  }
  async function flush(): Promise<boolean> {
    clearTimeout(timer); timer = undefined;
    while (dirty || inFlight) {
      if (!await commit()) return false;
      clearTimeout(timer); timer = undefined;
    }
    return !blocked;
  }
  return {
    state,
    subscribe(listener: (value: QuickNoteSessionState) => void) {
      listeners.add(listener); listener(state()); return () => { listeners.delete(listener); };
    },
    accept(content: string, title: string | null = draft.title) {
      if (disposed) throw new Error('Quick Note session is closed');
      draft = { ...draft, title, content, operationId: crypto.randomUUID() };
      dirty = true; issue = null; record(); emit();
      if (!blocked) schedule();
      return state();
    },
    // Explicit review only: a CAS still protects against another concurrent edit.
    rebaseAfterReview(current: QuickNote) {
      if (current.id !== draft.noteId) throw new Error('Wrong note identity');
      native = current; draft.baseRevision = current.revision; draft.pendingWriteId = null;
      draft.operationId = crypto.randomUUID(); blocked = null; dirty = true; issue = null; record(); emit(); schedule();
    },
    flush,
    async close() {
      // A previously queued input microtask can run between flush resolving
      // and this continuation. Recheck atomically before sealing the session.
      do { if (!await flush()) return false; } while (dirty || inFlight);
      disposed = true; clearTimeout(timer); listeners.clear(); return true;
    },
  };
}
