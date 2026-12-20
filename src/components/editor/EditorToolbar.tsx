import { FileTypeIcon } from '../common/FileTypeIcon';
import { createSignal, For, onCleanup, Show } from 'solid-js';
import { editorStore } from '../../stores/editor';
import { uiStore } from '../../stores/ui';
import { collectionsStore } from '../../stores/collections';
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
  canGoBack: () => boolean;
  canGoForward: () => boolean;
  onBack: () => void;
  onForward: () => void;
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

  const getBreadcrumb = () => {
    const parts = editorStore.state.openFilePath?.split(/[/\\]/).filter(Boolean) ?? [];
    return [collectionsStore.activeCollection()?.name, parts.slice(0, -1).slice(-2).join(' / ')]
      .filter(Boolean)
      .join(' / ');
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

  return (
    <div class="editor-toolbar editor-tabbar">
      <div class="editor-document-context">
        <div class="editor-navigation" aria-label="Document history">
          <button
            class="editor-nav-btn"
            type="button"
            aria-label="Back"
            title="Back (Alt+Left outside text fields)"
            disabled={!props.canGoBack()}
            onClick={props.onBack}
          >
            <Icon name="chevron-left" size={15} />
          </button>
          <button
            class="editor-nav-btn"
            type="button"
            aria-label="Forward"
            title="Forward (Alt+Right outside text fields)"
            disabled={!props.canGoForward()}
            onClick={props.onForward}
          >
            <Icon name="chevron-right" size={15} />
          </button>
        </div>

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

      <div class="editor-actions">
        <Show when={getBreadcrumb()}>
          <span class="editor-breadcrumb" title={getBreadcrumb()}>
            {getBreadcrumb()}
          </span>
        </Show>
        <Show
          when={
            editorStore.state.fileKind === 'text-source' &&
            !editorStore.state.isReadOnly &&
            !isHtmlPreviewMode(
              editorStore.state.fileKind,
              editorStore.state.openFilePath,
              editorStore.state.mode
            ) &&
            canFormatDocument(editorStore.state.openFilePath ?? '')
          }
        >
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
        <Show when={editorStore.state.fileKind === 'markdown'}>
          <button
            class="editor-reference-toggle"
            type="button"
            aria-label="Outline and backlinks"
            title="Outline and backlinks"
            aria-expanded={uiStore.state.isReferencePanelOpen}
            onClick={() => uiStore.toggleReferencePanel()}
          >
            <Icon name="list" size={16} />
          </button>
        </Show>
      </div>
      <Show when={message()}>
        <span class="editor-copy-toast" role="status">
          {message()}
        </span>
      </Show>
    </div>
  );
}
