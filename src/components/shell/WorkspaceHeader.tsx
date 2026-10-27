import { Icon } from '../common/Icon';
import { JSX, Show } from "solid-js";

interface WorkspaceHeaderProps {
  isEditorOpen: boolean;
  children?: JSX.Element;
  onQuickNotes?: () => void;
  quickNotesOpen?: boolean;
}

export function WorkspaceHeader(props: WorkspaceHeaderProps) {
  return (
    <div class="workspace-header" data-editor-open={props.isEditorOpen ? "true" : "false"}>
      <div class="workspace-header-content"><Show when={props.isEditorOpen} fallback={<div class="workspace-context-header">Workspace</div>}>
        {props.children}
      </Show></div>
      <Show when={props.onQuickNotes}><button class="quick-notes-launch" type="button" aria-label="Quick Notes" aria-haspopup="dialog" aria-expanded={Boolean(props.quickNotesOpen)} onClick={() => props.onQuickNotes?.()}><Icon name="edit" size={14} />Quick Notes</button></Show>
    </div>
  );
}
