import { invokeCommand } from '../../../shared/ipc/client';
export const quickNotesIpc = {
  list: () => invokeCommand('list_quick_notes'),
  read: (id: string) => invokeCommand('read_quick_note', { id }),
  create: (title: string | null = null, content = '') => invokeCommand('create_quick_note', { title, content }),
  write: (id: string, expectedRevision: number, title: string | null, content: string, writeId: string) =>
    invokeCommand('write_quick_note', { id, expectedRevision, title, content, writeId }),
  delete: (id: string, expectedRevision: number, confirmed: boolean) => invokeCommand('delete_quick_note', { id, expectedRevision, confirmed }),
};
