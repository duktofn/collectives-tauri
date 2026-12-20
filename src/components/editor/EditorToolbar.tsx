import { FileTypeIcon } from '../common/FileTypeIcon';
import { createEffect, For, Show } from 'solid-js';
import { editorStore } from '../../stores/editor';
import { Icon } from '../common/Icon';
import { isSameTabPath, tabLabelForPath, type EditorTab } from '../../features/editor/editorTabs';

interface EditorToolbarProps {
  tabs: () => EditorTab[];
  activePath: () => string | null;
  onSelectTab: (tab: EditorTab) => void;
  onCloseTab: (tab: EditorTab) => void;
}

export function EditorToolbar(props: EditorToolbarProps) {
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

  let stripRef: HTMLDivElement | undefined;

  createEffect(() => {
    const active = props.activePath();
    if (!active || !stripRef) return;
    queueMicrotask(() => {
      const activeEl = stripRef?.querySelector<HTMLElement>('.editor-tab.active');
      activeEl?.scrollIntoView?.({ inline: 'nearest', block: 'nearest' });
    });
  });

  return (
    <div class="editor-toolbar editor-tabbar topbar-tabbar">
      <div
        ref={stripRef}
        class="editor-tabs-strip"
        role="tablist"
        aria-label="Open files"
        onWheel={(event) => {
          if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
            event.preventDefault();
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
  );
}
