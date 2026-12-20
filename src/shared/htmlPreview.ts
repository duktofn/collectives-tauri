import { fileExtension, type FileKind } from "./fileCapabilities.generated";
import type { EditorMode } from "../types";

/** Standalone HTML documents support Source and sandboxed Read (view) modes only. */
export function isHtmlFilePath(path: string | null | undefined): boolean {
  if (!path) return false;
  const extension = fileExtension(path);
  return extension === "html" || extension === "htm";
}

export function isHtmlPreviewMode(
  fileKind: FileKind | null,
  path: string | null | undefined,
  mode: EditorMode
): boolean {
  return fileKind === "text-source" && isHtmlFilePath(path) && mode === "view";
}
