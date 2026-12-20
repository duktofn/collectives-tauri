import { Sidebar } from "../components/sidebar/Sidebar";
import type { FolderRefIntentInput } from "../features/filesystem/folderRefReadiness";
import type { OperationLeaseRegistry } from "./operationLease";

interface TreeWorkspaceProps {
  onNewNoteClick: () => void;
  onQuickOpen?: () => void;
  onContentSearch?: () => void;
  onNewCollectionClick: () => void;
  onSettingsClick: () => void;
  requestSelect: (entryId: string | null) => Promise<boolean>;
  requestFolderRefSelect: (intent: FolderRefIntentInput) => Promise<boolean>;
  onReviewMovePrompt: () => void;
  recoveryDraftCount: number;
  onReviewRecovery: () => void;
  operationLeaseRegistry?: OperationLeaseRegistry;
}

export function TreeWorkspace(props: TreeWorkspaceProps) {
  return <Sidebar {...props} />;
}
