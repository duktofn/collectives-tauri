import { invokeCommand } from "../../../shared/ipc/client";
import type {
  CreateTemplateResult,
  CustomTemplate,
  DeleteTemplateResult,
  RenameTemplateResult,
  ReplaceTemplateResult,
  WriteTemplateResult,
} from "../../../shared/ipc/client";

export function listCustomTemplatesIpc(): Promise<CustomTemplate[]> {
  return invokeCommand("list_custom_templates");
}

export function createCustomTemplateIpc(name: string, content: string): Promise<CreateTemplateResult> {
  return invokeCommand("create_custom_template", { name, content });
}

export function updateCustomTemplateIpc(
  id: string,
  expectedRevision: number,
  content: string,
): Promise<WriteTemplateResult> {
  return invokeCommand("update_custom_template", { id, expectedRevision, content });
}

export function overwriteCustomTemplateIpc(
  targetId: string,
  expectedRevision: number,
  content: string,
  confirmed: boolean,
): Promise<WriteTemplateResult> {
  return invokeCommand("overwrite_custom_template", { targetId, expectedRevision, content, confirmed });
}

export function renameCustomTemplateIpc(
  id: string,
  expectedRevision: number,
  newName: string,
): Promise<RenameTemplateResult> {
  return invokeCommand("rename_custom_template", { id, expectedRevision, newName });
}

export function replaceCustomTemplateFromRenameIpc(
  sourceId: string,
  expectedSourceRevision: number,
  targetId: string,
  expectedTargetRevision: number,
  confirmedName: string,
  confirmed: boolean,
): Promise<ReplaceTemplateResult> {
  return invokeCommand("replace_custom_template_from_rename", {
    sourceId,
    expectedSourceRevision,
    targetId,
    expectedTargetRevision,
    confirmedName,
    confirmed,
  });
}

export function deleteCustomTemplateIpc(
  id: string,
  expectedRevision: number,
  confirmed: boolean,
): Promise<DeleteTemplateResult> {
  return invokeCommand("delete_custom_template", { id, expectedRevision, confirmed });
}
