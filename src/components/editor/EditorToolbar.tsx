import { FileTypeIcon } from '../common/FileTypeIcon';
import { createSignal, For, onCleanup, Show } from 'solid-js';
import { editorStore } from '../../stores/editor';
import { uiStore } from '../../stores/ui';
import { Icon } from '../common/Icon';
import { requestDocumentFormat } from '../../lib/editorCommands';
import { canFormatDocument } from '../../lib/documentFormatting';
import { isHtmlPreviewMode } from '../../shared/htmlPreview';
import { isSameTabPath, tabLabelForPath, type EditorTab } from '../../features/editor/editorTabs';

interface EditorToolbarProps {
  tabs: () => EditorTab[];
  activePath: () => string | null;
  onSelectTab: (tab: EditorTab) => void;
  onCloseTab: (tab: EditorTab) => void;
  onQuickNotes?: () => void;
}

export function EditorToolbar(props: EditorToolbarProps) {
  const [message, setMessage] = createSignal('');
  const [formatting, setFormatting] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));

  const displayTabs = (): EditorTab[] => {
    const existing = props.tabs();
    const active = props.activePath();
    if (!active) return existing;
    if (existing.some((tab) => isSameTabPath(tab.path, active))) return existing;
    return [...existing, { entryId: active, path: active, label: tabLabelForPath(active) }];
  };

  const isDirtyOrAttention = () =>
    Boolean(
      editorStore.state.isDirty ||
        editorStore.state.isSaving ||
        editorStore.state.error ||
        editorStore.state.conflictKind
    );

  const saveLabel = () =>
    editorStore.state.error || editorStore.state.conflictKind
      ? 'Save needs attention'
      : editorStore.state.isSaving
        ? 'Saving'
        : 'Unsaved changes';

  const formatDocument = async () => {
    if (formatting()) return;
    setFormatting(true);
    try {
      if (await requestDocumentFormat()) setMessage('Document formatted');
    } catch (error) {
      setMessage(`Could not format: ${error instanceof Error ? error.message : String(error)}`);
    } finally {
      setFormatting(false);
      clearTimeout(timer);
      timer = setTimeout(() => setMessage(''), 3000);
    }
  };

  const canFormat = () =>
    editorStore.state.fileKind === 'text-source' &&
    !editorStore.state.isReadOnly &&
    !isHtmlPreviewMode(
      editorStore.state.fileKind,
      editorStore.state.openFilePath,
      editorStore.state.mode
    ) &&
    canFormatDocument(editorStore.state.openFilePath ?? '');

  const hasRightActions = () =>
    Boolean(canFormat() || props.onQuickNotes || editorStore.state.fileKind === 'markdown');

  return (
    <div class="editor-toolbar editor-tabbar">
      <div class="editor-document-context">
        <div
          class="editor-tabs-strip"
          role="tablist"
          aria-label="Open files"
          onWheel={(event) => {
            if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
              event.currentTarget.scrollLeft += event.deltaY;
            }
          }}
        >
          <For each={displayTabs()}>
            {(tab) => {
              const isActive = () => isSameTabPath(tab.path, props.activePath());
              return (
                <div
                  class="editor-tab"
                  classList={{ active: isActive() }}
                  title={tab.path}
                  onAuxClick={(event) => {
                    if (event.button === 1) {
                      event.preventDefault();
                      props.onCloseTab(tab);
                    }
                  }}
                >
                  <button
                    type="button"
                    role="tab"
                    aria-selected={isActive() ? 'true' : 'false'}
                    class="editor-tab-button"
                    onClick={() => props.onSelectTab(tab)}
                  >
                    <span class={isActive() ? 'editor-file-name' : 'editor-tab-title'}>
                      <FileTypeIcon path={tab.path} />
                      <span class="editor-file-label">{tab.label}</span>
                      <Show when={isActive() && isDirtyOrAttention()}>
                        <span
                          class="editor-unsaved-dot"
                          classList={{
                            'needs-attention': Boolean(
                              editorStore.state.error || editorStore.state.conflictKind
                            ),
                          }}
                          role="status"
                          aria-label={saveLabel()}
                          title={saveLabel()}
                        />
                      </Show>
                    </span>
                  </button>
                  <Show when={isActive() && editorStore.state.isReadOnly}>
                    <span class="badge badge-readonly">Read only</span>
                  </Show>
                  <button
                    type="button"
                    class="editor-tab-close"
                    aria-label={`Close ${tab.label}`}
                    title={`Close ${tab.label} (Ctrl+W)`}
                    onClick={(event) => {
                      event.stopPropagation();
                      props.onCloseTab(tab);
                    }}
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
              );
            }}
          </For>
        </div>
      </div>

      <Show when={hasRightActions()}>
        <div class="editor-actions">
          <Show when={canFormat()}>
            <button
              type="button"
              class="editor-template-btn"
              aria-label="Format document"
              disabled={formatting()}
              onClick={() => void formatDocument()}
            >
              {formatting() ? 'Formatting…' : 'Format'}
            </button>
          </Show>
          <Show when={props.onQuickNotes}>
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
          </Show>
          <Show when={editorStore.state.fileKind === 'markdown'}>
            <button
              class="editor-reference-toggle"
              type="button"
              aria-label="Outline and backlinks"
              title="Outline and backlinks"
              aria-expanded={uiStore.state.isReferencePanelOpen}
              onClick={() => uiStore.toggleReferencePanel()}
            >
              <Icon name="panel-right" size={15} />
            </button>
          </Show>
        </div>
      </Show>
      <Show when={message()}>
        <span class="editor-copy-toast" role="status">
          {message()}
        </span>
      </Show>
    </div>
  );
}
