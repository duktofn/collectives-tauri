import { quickNotesIpc } from './infrastructure/ipc';
import { RecoveryJournal, recoveryRelation, type JournalEntry, type RecoveryDraft } from './recoveryJournal';
import type { QuickNote, QuickNoteSummary, WriteQuickNoteResult, DeleteQuickNoteResult } from '../../shared/ipc/client';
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
      if (disposed) throw new Error('Quick Note session is closed');
      if (current.id !== draft.noteId) throw new Error('Wrong note identity');
      native = current; draft.baseRevision = current.revision; draft.pendingWriteId = null;
      draft.operationId = crypto.randomUUID(); blocked = null; dirty = true; issue = null; record(); emit(); schedule();
    },
    async discardAfterReview() {
      clearTimeout(timer);
      if (inFlight) await inFlight;
      try { journal.remove(key); }
      catch (cause) { issue = String(cause); emit(); return false; }
      disposed = true; dirty = false; listeners.clear(); return true;
    },
    retireDeleted(receipt: Extract<DeleteQuickNoteResult, { kind: 'deleted' }>) {
      if (receipt.id !== native.id || dirty || inFlight || saving) throw new Error('Cannot retire an active or unrelated note');
      clearTimeout(timer); disposed = true; listeners.clear();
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


export function quickNoteDisplayTitle(title: string | null, content: string): string {
  return title?.trim() ? title : content.match(/\S[^\r\n]*/u)?.[0].trim() || 'Untitled';
}

export interface QuickNotesWorkspaceState {
  isOpen: boolean;
  busy: boolean;
  notes: QuickNoteSummary[];
  active: QuickNoteSessionState | null;
  activeKey: number;
  recoveries: JournalEntry[];
  recoveryErrors: string[];
  orphan: JournalEntry | null;
  error: string | null;
}
interface WorkspaceApi extends QuickNotePersistence {
  list(): Promise<QuickNoteSummary[]>;
  create(title: string | null, content: string): Promise<QuickNote>;
  delete(id: string, revision: number, confirmed: boolean): Promise<DeleteQuickNoteResult>;
}

export function createQuickNotesWorkspace(journal = new RecoveryJournal(() => window.localStorage), api: WorkspaceApi = quickNotesIpc) {
  let value: QuickNotesWorkspaceState = { isOpen: false, busy: false, notes: [], active: null, activeKey: 0,
    recoveries: [], recoveryErrors: [], orphan: null, error: null };
  let session: ReturnType<typeof createQuickNoteSession> | null = null;
  let unsubscribe: (() => void) | undefined;
  let operation: Promise<boolean> | undefined;
  let deletingId: string | null = null;
  const listeners = new Set<(state: QuickNotesWorkspaceState) => void>();
  const publish = (patch: Partial<QuickNotesWorkspaceState> = {}) => {
    value = { ...value, ...patch }; for (const listener of listeners) listener(value);
  };
  function recoveries() {
    try { const stored = journal.read(); publish({ recoveries: stored.entries, recoveryErrors: stored.errors }); }
    catch (cause) { publish({ recoveryErrors: ['Recovery storage is unavailable: ' + String(cause)] }); }
  }
  function savedSummary(note: QuickNote): QuickNoteSummary {
    const { id, title, revision, updatedAt } = note;
    return { id, title, revision, updatedAt, displayTitle: quickNoteDisplayTitle(title, note.content) };
  }
  function attach(note: QuickNote, recovery?: JournalEntry) {
    unsubscribe?.();
    session = createQuickNoteSession(note, journal, recovery, api);
    value = { ...value, activeKey: value.activeKey + 1, orphan: null };
    unsubscribe = session.subscribe(active => {
      let notes = value.notes;
      if (active.canClose) {
        const summary = savedSummary(active.note);
        notes = [summary, ...notes.filter(item => item.id !== summary.id)].sort((a,b) => b.updatedAt - a.updatedAt || a.id.localeCompare(b.id));
      }
      publish({ active, notes });
      if (active.canClose) recoveries();
    });
  }
  async function release() {
    if (session && !await session.close()) { publish({ error: 'Save needs attention. Your note is kept open.' }); return false; }
    unsubscribe?.(); unsubscribe = undefined; session = null; publish({ active: null, orphan: null }); return true;
  }
  function run(action: () => Promise<boolean>): Promise<boolean> {
    if (operation) return Promise.resolve(false);
    operation = Promise.resolve().then(action).catch(cause => { publish({ error: String(cause) }); return false; })
      .finally(() => { operation = undefined; publish({ busy: false }); });
    publish({ busy: true, error: null });
    return operation;
  }
  async function flushActive() {
    const active = session;
    if (!active || await active.flush()) return true;
    publish({ isOpen: true, error: 'Save needs attention. Review the open note before closing.' }); return false;
  }
  async function select(id: string, recovery?: JournalEntry): Promise<boolean> {
    if (!recovery && session?.state().note.id === id) return true;
    if (!await flushActive()) return false;
    const note = await api.read(id);
    if (!note && !recovery) { publish({ error: 'This note was deleted. Refresh the list.' }); return false; }
    if (!await release()) return false;
    if (note) attach(note, recovery);
    else publish({ orphan: recovery ?? null });
    return true;
  }
  return {
    state: () => value,
    subscribe(listener: (state: QuickNotesWorkspaceState) => void) { listeners.add(listener); listener(value); return () => { listeners.delete(listener); }; },
    open: () => run(async () => {
      if (value.isOpen && session) return true;
      publish({ isOpen: true }); recoveries(); publish({ notes: await api.list() });
      if (!await flushActive()) return false;
      const note = await api.create(null, '');
      if (!await release()) return false;
      attach(note); recoveries(); return true;
    }),
    refresh: () => run(async () => { publish({ notes: await api.list() }); recoveries(); return true; }),
    create: () => run(async () => {
      if (!await flushActive()) return false;
      const note = await api.create(null, '');
      if (!await release()) return false;
      attach(note); recoveries(); return true;
    }),
    select: (id: string) => run(async () => {
      recoveries(); const entries = value.recoveries.filter(entry => entry.draft.noteId === id);
      return select(id, entries.length === 1 ? entries[0] : undefined);
    }),
    recover: (entry: JournalEntry) => run(() => select(entry.draft.noteId, entry)),
    edit(content: string, title: string | null = value.active?.title ?? null, activeKey = value.activeKey) {
      if (!session || deletingId || activeKey !== value.activeKey) return false;
      try { session.accept(content, title); return true; } catch { return false; }
    },
    rename: (title: string | null) => run(async () => {
      if (!session) return false;
      session.accept(session.state().content, title?.trim() ? title.trim() : null);
      return flushActive();
    }),
    prepareDelete: async (): Promise<QuickNote | null> => {
      let target: QuickNote | null = null;
      await run(async () => { if (!session || !await flushActive()) return false; target = await api.read(session.state().note.id); return Boolean(target); });
      return target;
    },
    deleteConfirmed: (target: QuickNote) => run(async () => {
      if (!session || session.state().note.id !== target.id || !session.state().canClose) {
        publish({ error: 'The note changed. Review deletion again.' }); return false;
      }
      let result: DeleteQuickNoteResult;
      deletingId = target.id;
      try { result = await api.delete(target.id, target.revision, true); }
      finally { deletingId = null; }
      if (result.kind !== 'deleted') { publish({ error: 'The note changed or was deleted elsewhere. Review deletion again.', notes: await api.list() }); return false; }
      session.retireDeleted(result); unsubscribe?.(); session = null; unsubscribe = undefined;
      publish({ active: null, notes: value.notes.filter(note => note.id !== target.id) });
      try { journal.removeForNote(target.id); }
      catch (cause) { publish({ error: 'Note deleted, but recovery cleanup needs attention: ' + String(cause) }); }
      recoveries(); return true;
    }),
    keepDraft: () => run(async () => {
      if (!session) return false;
      const reviewed = session.state();
      if (reviewed.status !== 'conflict') return false;
      // Use exactly the saved revision shown in the review. A later native
      // change must produce another conflict, never an implicit overwrite.
      session.rebaseAfterReview(reviewed.note); return flushActive();
    }),
    useSavedAfterReview: () => run(async () => {
      if (!session) return false;
      const current = await api.read(session.state().note.id);
      if (!await session.discardAfterReview()) return false;
      unsubscribe?.(); session = null; unsubscribe = undefined; publish({ active: null });
      if (current) attach(current); recoveries(); return true;
    }),
    discardRecoveryAfterReview: (entry: JournalEntry) => run(async () => { journal.remove(entry.key); publish({ orphan: null }); recoveries(); return true; }),
    saveOrphanAsNew: () => run(async () => {
      const entry = value.orphan; if (!entry) return false;
      const note = await api.create(entry.draft.title, entry.draft.content);
      // New identity only, after an explicit user action; never recreate the deleted ID.
      try { journal.remove(entry.key); } catch (cause) { publish({ error: 'New note saved; old recovery cleanup failed: ' + String(cause) }); }
      attach(note); recoveries(); return true;
    }),
    async flush() { if (operation) await operation; return run(flushActive); },
    close: () => run(async () => { if (!await release()) return false; publish({ isOpen: false }); recoveries(); return true; }),
  };
}
export type QuickNotesWorkspace = ReturnType<typeof createQuickNotesWorkspace>;
