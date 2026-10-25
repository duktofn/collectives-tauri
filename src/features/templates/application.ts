import type {
  CreateTemplateResult,
  CustomTemplate,
  DeleteTemplateResult,
  RenameTemplateResult,
  ReplaceTemplateResult,
  WriteTemplateResult,
} from "../../shared/ipc/client";
import {
  createCustomTemplateIpc,
  deleteCustomTemplateIpc,
  listCustomTemplatesIpc,
  overwriteCustomTemplateIpc,
  renameCustomTemplateIpc,
  replaceCustomTemplateFromRenameIpc,
  updateCustomTemplateIpc,
} from "./infrastructure/ipc";

export type {
  CreateTemplateResult,
  CustomTemplate,
  DeleteTemplateResult,
  RenameTemplateResult,
  ReplaceTemplateResult,
  WriteTemplateResult,
};

export const listCustomTemplates = (): Promise<CustomTemplate[]> => listCustomTemplatesIpc();

export const createCustomTemplate = (name: string, content: string): Promise<CreateTemplateResult> =>
  createCustomTemplateIpc(name, content);

export const updateCustomTemplate = (
  id: string,
  expectedRevision: number,
  content: string,
): Promise<WriteTemplateResult> => updateCustomTemplateIpc(id, expectedRevision, content);

export const overwriteCustomTemplate = (
  targetId: string,
  expectedRevision: number,
  content: string,
  confirmed: boolean,
): Promise<WriteTemplateResult> => overwriteCustomTemplateIpc(targetId, expectedRevision, content, confirmed);

export const renameCustomTemplate = (
  id: string,
  expectedRevision: number,
  newName: string,
): Promise<RenameTemplateResult> => renameCustomTemplateIpc(id, expectedRevision, newName);

export const replaceCustomTemplateFromRename = (
  sourceId: string,
  expectedSourceRevision: number,
  targetId: string,
  expectedTargetRevision: number,
  confirmedName: string,
  confirmed: boolean,
): Promise<ReplaceTemplateResult> => replaceCustomTemplateFromRenameIpc(
  sourceId,
  expectedSourceRevision,
  targetId,
  expectedTargetRevision,
  confirmedName,
  confirmed,
);

export const deleteCustomTemplate = (
  id: string,
  expectedRevision: number,
  confirmed: boolean,
): Promise<DeleteTemplateResult> => deleteCustomTemplateIpc(id, expectedRevision, confirmed);
