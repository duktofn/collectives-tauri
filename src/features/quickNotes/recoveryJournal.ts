import type { QuickNote } from '../../shared/ipc/client';

export interface RecoveryDraft {
  version: 1;
  noteId: string;
  baseRevision: number;
  operationId: string;
  pendingWriteId: string | null;
  title: string | null;
  content: string;
}
export interface JournalEntry { key: string; draft: RecoveryDraft }
const prefix = 'collectives:quick-notes:recovery:v1:';
const maxEntries = 32;
export class RecoveryJournal {
  constructor(private source: Storage | (() => Storage)) {}
  private get storage(): Storage { return typeof this.source === 'function' ? this.source() : this.source; }
  key(): string { return prefix + crypto.randomUUID(); }
  write(key: string, draft: RecoveryDraft): void {
    if (!key.startsWith(prefix)) throw new Error('Invalid journal key');
    // Never evict another unsaved session or truncate user content to make room.
    const existing = this.storage.getItem(key);
    if (existing === null && this.keys().length >= maxEntries) throw new Error('Recovery journal is full. Save or review existing drafts first.');
    this.storage.setItem(key, JSON.stringify(draft));
  }
  remove(key: string): void {
    if (!key.startsWith(prefix)) throw new Error('Invalid journal key');
    this.storage.removeItem(key);
  }
  removeForNote(noteId: string): void {
    for (const entry of this.read().entries) if (entry.draft.noteId === noteId) this.remove(entry.key);
  }
  private keys(): string[] {
    const keys: string[] = [];
    for (let i = 0; i < this.storage.length; i++) {
      const key = this.storage.key(i);
      if (key?.startsWith(prefix)) keys.push(key);
      if (keys.length > maxEntries) throw new Error('Too many recovery journals; review is required.');
    }
    return keys;
  }
  read(): { entries: JournalEntry[]; errors: string[] } {
    const entries: JournalEntry[] = [], errors: string[] = [];
    for (const key of this.keys()) {
      try {
        const value: unknown = JSON.parse(this.storage.getItem(key) ?? 'null');
        if (!validDraft(value)) throw new Error('Invalid Quick Notes recovery record');
        entries.push({ key, draft: value });
      } catch (cause) { errors.push(`${key}: ${String(cause)}`); }
    }
    return { entries, errors };
  }
}
function validDraft(value: unknown): value is RecoveryDraft {
  if (!value || typeof value !== 'object') return false;
  const draft = value as Partial<RecoveryDraft>;
  return draft.version === 1 && typeof draft.noteId === 'string' && draft.noteId.length > 0
    && Number.isSafeInteger(draft.baseRevision) && draft.baseRevision! > 0
    && typeof draft.operationId === 'string' && draft.operationId.length > 0
    && (draft.pendingWriteId === null || typeof draft.pendingWriteId === 'string')
    && (draft.title === null || typeof draft.title === 'string') && typeof draft.content === 'string';
}
export function recoveryRelation(draft: RecoveryDraft, native: QuickNote): 'base' | 'ownCommit' | 'committed' | 'conflict' {
  if (native.id !== draft.noteId) return 'conflict';
  if (native.writeId === draft.operationId && native.content === draft.content && native.title === draft.title) return 'committed';
  if (native.revision === draft.baseRevision) return 'base';
  if (native.revision === draft.baseRevision + 1 && native.writeId === draft.pendingWriteId) return 'ownCommit';
  return 'conflict';
}
