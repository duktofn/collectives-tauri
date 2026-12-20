import { createSignal, onCleanup, Show, For, onMount } from "solid-js";
import { createFile, readFile } from "../../features/editor";
import { isMarkdownPath } from "../../shared/fileCapabilities.generated";
import { collectionsStore } from "../../stores/collections";
import { uiStore } from "../../stores/ui";
import { Icon } from "../common/Icon";
import { TreeNode } from "../tree/TreeNode";
import { Dialog } from "../common/Dialog";
import { pickFiles, pickDirectory } from "../../platform";
import { installTreeKeyboardModel } from "../tree/treeAccessibility";
import { asSafetyError, formatIpcError } from "../../shared/ipc/errors";
import "./Sidebar.css";

interface SidebarProps {
  onNewNoteClick: () => void;
  onQuickOpen?: () => void;
  onContentSearch?: () => void;
  onNewCollectionClick: () => void;
  onSettingsClick: () => void;
  requestSelect: (entryId: string | null) => Promise<boolean>;
  requestFolderRefSelect: (intent: import("../../features/filesystem/folderRefReadiness").FolderRefIntentInput) => Promise<boolean>;
  onReviewMovePrompt: () => void;
  recoveryDraftCount: number;
  onReviewRecovery: () => void;
  operationLeaseRegistry?: import("../../workflows/operationLease").OperationLeaseRegistry;
}

export function Sidebar(props: SidebarProps) {
  const [isResizing, setIsResizing] = createSignal(false);
  const [isNewGroupOpen, setIsNewGroupOpen] = createSignal(false);
  const [newGroupError, setNewGroupError] = createSignal("");
  const [actionError, setActionError] = createSignal<{ title: string; message: string; details: string } | null>(null);
  let treeRoot: HTMLDivElement | undefined;
  let sidebarRef: HTMLElement | undefined;
  let disposeTreeKeyboardModel: (() => void) | undefined;

  // Set the CSS variable on mount based on store state
  onMount(() => {
    document.documentElement.style.setProperty("--sidebar-width", `${uiStore.state.sidebarWidth}px`);
    if (treeRoot) disposeTreeKeyboardModel = installTreeKeyboardModel(treeRoot);
  });

  // Resizing logic
  const handleMouseDown = (e: MouseEvent) => {
    e.preventDefault();
    setIsResizing(true);
    document.addEventListener("mousemove", handleMouseMove);
    document.addEventListener("mouseup", handleMouseUp);
  };

  const handleMouseMove = (e: MouseEvent) => {
    let newWidth = e.clientX - (sidebarRef?.getBoundingClientRect().left ?? 0);
    if (newWidth < 180) newWidth = 180;
    if (newWidth > 480) newWidth = 480;
    document.documentElement.style.setProperty("--sidebar-width", `${newWidth}px`);
  };

  const handleMouseUp = (e: MouseEvent) => {
    setIsResizing(false);
    let newWidth = e.clientX - (sidebarRef?.getBoundingClientRect().left ?? 0);
    if (newWidth < 180) newWidth = 180;
    if (newWidth > 480) newWidth = 480;
    uiStore.setSidebarWidth(newWidth);
    document.removeEventListener("mousemove", handleMouseMove);
    document.removeEventListener("mouseup", handleMouseUp);
  };

  onCleanup(() => {
    disposeTreeKeyboardModel?.();
    document.removeEventListener("mousemove", handleMouseMove);
    document.removeEventListener("mouseup", handleMouseUp);
  });

  // Active Collection action triggers
  const handleAddFiles = async () => {
    setActionError(null);
    try {
      const selected = await pickFiles("Select Markdown Notes");
      if (selected && selected.length > 0) {
        // Windows can return a newly named path from its native file picker
        // before that document exists. Publish it before adding its reference.
        for (const path of selected) {
          if (!isMarkdownPath(path)) continue;
          try {
            await readFile(path);
          } catch (error) {
            const safety = asSafetyError(error);
            const details = safety?.details as { reason?: string } | undefined;
            if (safety?.code !== "stale_read" || details?.reason !== "absent_or_create_rename") {
              throw error;
            }
            try {
              await createFile(path, "");
            } catch (createError) {
              if (asSafetyError(createError)?.code !== "external_change_conflict") throw createError;
              await readFile(path);
            }
          }
        }
        await collectionsStore.addFiles(selected);
      }
    } catch (err) {
      console.error("Failed to pick files", err);
      setActionError({ title: "Could not add files", message: asSafetyError(err)?.message || "Check that the files are available, then try again.", details: formatIpcError(err) });
    }
  };

  const handleAddFolderRef = async () => {
    setActionError(null);
    try {
      const selected = await pickDirectory("Select Folder to Reference");
      if (selected) {
        await collectionsStore.addFolderRef(selected);
      }
    } catch (err) {
      console.error("Failed to pick directory", err);
      setActionError({ title: "Could not add folder", message: asSafetyError(err)?.message || "Check that the folder is available, then try again.", details: formatIpcError(err) });
    }
  };

  const handleCreateRootGroup = async (name?: string) => {
    if (!name) {
      setNewGroupError("Group name cannot be empty");
      return;
    }
    try {
      await collectionsStore.createGroup(name, []);
      setIsNewGroupOpen(false);
      setNewGroupError("");
    } catch (err) {
      setNewGroupError(err instanceof Error ? err.message : String(err));
    }
  };

  const activeCol = () => collectionsStore.activeCollection();

  return (
    <aside
      ref={sidebarRef}
      aria-label="Collection navigation"
      class={`sidebar ${isResizing() ? "resizing" : ""}`}
    >
      <div class="sidebar-primary-actions sidebar-top-bar">
        <Show
          when={activeCol()}
          fallback={<span class="sidebar-top-bar-label">Workspace</span>}
        >
          <button
            class="btn btn-primary sidebar-new-note"
            onClick={() => props.onNewNoteClick()}
            title="New note (Ctrl+N)"
          >
            <Icon name="plus" size={14} /><span>New note</span>
          </button>
          <Show when={props.onQuickOpen}>
            <button
              type="button"
              class="sidebar-icon-action sidebar-search"
              onClick={() => props.onQuickOpen?.()}
              aria-label="Quick Open"
              title="Find a note… (Ctrl+P)"
            >
              <Icon name="search" size={14} />
            </button>
          </Show>
          <Show when={props.onContentSearch}>
            <button
              type="button"
              class="sidebar-icon-action sidebar-content-search"
              onClick={() => props.onContentSearch?.()}
              aria-label="Search note contents"
              title="Search in notes (Ctrl+Shift+F)"
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M4 6h10" />
                <path d="M4 12h6" />
                <path d="M4 18h6" />
                <circle cx="16.5" cy="14.5" r="3.5" />
                <path d="m19 17 2.5 2.5" />
              </svg>
            </button>
          </Show>
        </Show>
        <button
          type="button"
          class="sidebar-icon-action sidebar-toggle-btn"
          onClick={() => {
            const open = uiStore.state.isSidebarOpen;
            uiStore.toggleSidebar();
            if (open) {
              queueMicrotask(() =>
                document.querySelector<HTMLButtonElement>('[aria-label="Expand sidebar"]')?.focus(),
              );
            }
          }}
          aria-label={uiStore.state.isSidebarOpen ? "Collapse sidebar" : "Pin sidebar"}
          title={uiStore.state.isSidebarOpen ? "Collapse sidebar" : "Pin sidebar"}
        >
          <Icon name="menu" size={15} />
        </button>
      </div>

      <Show when={props.recoveryDraftCount > 0}>
        <div class="sidebar-move-reminder" role="status">
          <span>{props.recoveryDraftCount} recovered draft{props.recoveryDraftCount === 1 ? "" : "s"} need review.</span>
          <button class="btn btn-text" onClick={() => props.onReviewRecovery()}>Review</button>
        </div>
      </Show>

      {/* Main content area */}
      <div class="sidebar-content">
        <Show
          when={activeCol()}
          fallback={
            <div class="sidebar-empty">
              <Icon name="folder" size={22} />
              <span>Choose a collection or start from your local notes.</span>
              <button class="btn btn-text sidebar-empty-action" onClick={props.onNewCollectionClick}>
                <Icon name="plus" size={14} />
                Create collection
              </button>
            </div>
          }
        >
          {(col) => (
            <div class="tree-content-container">
              <Show when={collectionsStore.state.movePrompt && collectionsStore.state.movePromptDeferred}>
                <div class="sidebar-move-reminder" role="status">
                  <span>Moved file needs attention.</span>
                  <button class="btn btn-text" onClick={() => props.onReviewMovePrompt()}>Review</button>
                </div>
              </Show>
              <Show when={actionError()}>
                {(error) => (
                  <div class="sidebar-action-error" role="alert">
                    <strong>{error().title}</strong>
                    <span>{error().message}</span>
                    <details><summary>Technical details</summary><code>{error().details}</code></details>
                    <button class="btn btn-text" onClick={() => setActionError(null)}>Dismiss</button>
                  </div>
                )}
              </Show>

              {/* Active Collection Toolbar */}
              <div class="active-col-actions">
                <span class="active-col-section-title">Files</span>
                <div class="active-col-buttons">
                  <button
                    class="btn btn-text btn-icon"
                    onClick={handleAddFiles}
                    aria-label="Add Markdown files"
                    title="Add Markdown files"
                  >
                    <Icon name="file-plus" size={14} />
                  </button>
                  <button
                    class="btn btn-text btn-icon"
                    onClick={handleAddFolderRef}
                    aria-label="Add folder reference"
                    title="Add Folder reference"
                  >
                    <Icon name="folder-plus" size={14} />
                  </button>
                  <button
                    class="btn btn-text btn-icon"
                    onClick={() => {
                      setNewGroupError("");
                      setIsNewGroupOpen(true);
                    }}
                    aria-label="Create virtual group"
                    title="Create virtual group"
                  >
                    <Icon name="plus" size={14} />
                  </button>
                </div>
              </div>

              <div class="tree-content-scroll">
                <div ref={treeRoot} role="tree" aria-label="Notes">
                <Show
                  when={col().entries.length > 0}
                  fallback={
                    <div class="tree-empty">
                      <Icon name="file-plus" size={22} />
                      <span>No notes here yet.</span>
                      <div class="tree-empty-actions">
                        <button class="btn btn-text" onClick={handleAddFiles}>
                          <Icon name="file-plus" size={14} />
                          Add Files
                        </button>
                        <button class="btn btn-text" onClick={handleAddFolderRef}>
                          <Icon name="folder-plus" size={14} />
                          Add Folder
                        </button>
                      </div>
                    </div>
                  }
                >
                  <For each={col().entries}>
                    {(entry, idx) => (
                      <TreeNode
                        entry={entry}
                        depth={0}
                        parentPath={[]}
                        index={idx()}
                        requestSelect={props.requestSelect}
                        requestFolderRefSelect={props.requestFolderRefSelect}
                      />
                    )}
                  </For>
                </Show>
                </div>
              </div>
            </div>
          )}
        </Show>
      </div>

      {/* Footer actions */}
      <div class="sidebar-footer">
        <button
          class="btn btn-text"
          type="button"
          onClick={() => props.onSettingsClick()}
          aria-label="Settings"
          title="Settings"
        >
          <Icon name="settings" size={16} /><span>Settings</span>
        </button>
        <span class="sidebar-local-label"><span aria-hidden="true" />Local workspace</span>
      </div>

      {/* Resize handle */}
      <div
        class={`sidebar-resizer ${isResizing() ? "resizing" : ""}`}
        onMouseDown={handleMouseDown}
        role="separator"
        aria-label="Resize sidebar"
        aria-orientation="vertical"
        aria-valuemin={180}
        aria-valuemax={480}
        aria-valuenow={uiStore.state.sidebarWidth}
        tabIndex={uiStore.state.isSidebarOpen ? 0 : -1}
        onKeyDown={(event) => {
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          const width = event.key === "Home" ? 180 : event.key === "End" ? 480 : uiStore.state.sidebarWidth + (event.key === "ArrowLeft" ? -16 : 16);
          const next = Math.max(180, Math.min(480, width));
          uiStore.setSidebarWidth(next);
          document.documentElement.style.setProperty("--sidebar-width", `${next}px`);
        }}
      />

      <Dialog
        isOpen={isNewGroupOpen()}
        title="Create Group"
        type="input"
        placeholder="Group name"
        errorMessage={newGroupError()}
        onConfirm={handleCreateRootGroup}
        onClose={() => setIsNewGroupOpen(false)}
      />
    </aside>
  );
}
