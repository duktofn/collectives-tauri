import { Icon } from '../common/Icon';
import { JSX, Show } from "solid-js";

interface WorkspaceHeaderProps {
  isEditorOpen: boolean;
  children?: JSX.Element;
  onQuickNotes?: () => void;
}

export function WorkspaceHeader(props: WorkspaceHeaderProps) {
  return (
    <div class="workspace-header" data-editor-open={props.isEditorOpen ? "true" : "false"}>
      <div class="workspace-header-content">
        <Show
          when={props.isEditorOpen}
          fallback={
            <div class="workspace-overview-bar">
              <span class="workspace-overview-spacer" aria-hidden="true" />
              <Show when={props.onQuickNotes}>
                <div class="editor-actions workspace-quick-notes-island">
                  <button
                    class="quick-notes-launch editor-reference-toggle"
                    type="button"
                    aria-label="Quick Notes"
                    title="Quick Notes"
                    aria-description="Opens a separate Quick Notes companion window"
                    onClick={() => props.onQuickNotes?.()}
                  >
                    <Icon name="edit" size={15} />
                  </button>
                </div>
              </Show>
            </div>
          }
        >
          {props.children}
        </Show>
      </div>
    </div>
  );
}
