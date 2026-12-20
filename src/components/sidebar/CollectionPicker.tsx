import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import { collectionsStore } from "../../stores/collections";
import { Icon } from "../common/Icon";
import { formatIpcError } from "../../shared/ipc/errors";

export interface CollectionPickerProps {
  onNewCollectionClick: () => void;
  onImportFolderClick: () => void;
  onImportZipClick: () => void;
  requestSwitch: (collectionId: string) => Promise<boolean>;
}

export function CollectionPicker(props: CollectionPickerProps) {
  const [isDropdownOpen, setIsDropdownOpen] = createSignal(false);
  const [renameId, setRenameId] = createSignal<string | null>(null);
  const [renameValue, setRenameValue] = createSignal("");
  const [renameError, setRenameError] = createSignal("");
  const [renamePending, setRenamePending] = createSignal(false);

  let dropdownRef: HTMLDivElement | undefined;
  let collectionPickerRef: HTMLButtonElement | undefined;
  let renameInput: HTMLInputElement | undefined;

  const activeCol = () => collectionsStore.activeCollection();

  const startRenameCollection = () => {
    const collection = collectionsStore.activeCollection();
    if (!collection) return;
    setRenameId(collection.id);
    setRenameValue(collection.name);
    setRenameError("");
    queueMicrotask(() => {
      renameInput?.focus();
      renameInput?.select();
    });
  };

  const cancelRenameCollection = () => {
    if (renamePending()) return;
    setRenameId(null);
    setRenameError("");
    collectionPickerRef?.focus();
  };

  const saveCollectionName = async (event: SubmitEvent) => {
    event.preventDefault();
    const id = renameId();
    const name = renameValue().trim();
    if (!id || renamePending()) return;
    if (!name) {
      setRenameError("Enter a collection name.");
      renameInput?.focus();
      return;
    }
    setRenamePending(true);
    setRenameError("");
    try {
      await collectionsStore.renameCollection(id, name);
      setRenameId(null);
      collectionPickerRef?.focus();
    } catch (error) {
      setRenameError(formatIpcError(error));
    } finally {
      setRenamePending(false);
    }
  };

  const focusCollectionOption = (index: number) => {
    const options = dropdownRef
      ? Array.from(dropdownRef.querySelectorAll<HTMLButtonElement>('[role="option"]'))
      : [];
    if (options.length === 0) return;
    const next = Math.min(Math.max(index, 0), options.length - 1);
    options[next]?.focus();
  };

  const handleCollectionPickerKeyDown = (event: KeyboardEvent) => {
    const options = dropdownRef
      ? Array.from(dropdownRef.querySelectorAll<HTMLButtonElement>('[role="option"]'))
      : [];
    if (
      event.key === "ArrowDown" ||
      event.key === "ArrowUp" ||
      event.key === "Home" ||
      event.key === "End"
    ) {
      event.preventDefault();
      setIsDropdownOpen(true);
      queueMicrotask(() =>
        focusCollectionOption(
          event.key === "Home"
            ? 0
            : event.key === "End"
              ? options.length - 1
              : event.key === "ArrowDown"
                ? 0
                : Math.max(options.length - 1, 0),
        ),
      );
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      const willOpen = !isDropdownOpen();
      setIsDropdownOpen(willOpen);
      if (willOpen) {
        queueMicrotask(() =>
          focusCollectionOption(
            Math.max(
              collectionsStore.state.collections.findIndex(
                (collection) => collection.id === collectionsStore.state.activeCollectionId,
              ),
              0,
            ),
          ),
        );
      }
    }
  };

  const handleCollectionOptionKeyDown = (event: KeyboardEvent, index: number) => {
    const options = dropdownRef
      ? Array.from(dropdownRef.querySelectorAll<HTMLButtonElement>('[role="option"]'))
      : [];
    if (
      event.key === "ArrowDown" ||
      event.key === "ArrowUp" ||
      event.key === "Home" ||
      event.key === "End"
    ) {
      event.preventDefault();
      const next =
        event.key === "Home"
          ? 0
          : event.key === "End"
            ? options.length - 1
            : event.key === "ArrowDown"
              ? Math.min(index + 1, options.length - 1)
              : Math.max(index - 1, 0);
      focusCollectionOption(next);
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      setIsDropdownOpen(false);
      collectionPickerRef?.focus();
      return;
    }
    if (event.key === "Tab") {
      setIsDropdownOpen(false);
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      const collection = collectionsStore.state.collections[index];
      if (!collection) return;
      void props.requestSwitch(collection.id);
      setIsDropdownOpen(false);
      collectionPickerRef?.focus();
    }
  };

  const handleDocumentClick = (e: MouseEvent) => {
    if (dropdownRef && !e.composedPath().includes(dropdownRef)) {
      setIsDropdownOpen(false);
    }
  };

  document.addEventListener("click", handleDocumentClick);
  onCleanup(() => {
    document.removeEventListener("click", handleDocumentClick);
  });

  createEffect(
    on(isDropdownOpen, (open) => {
      if (!open && !renamePending()) {
        setRenameId(null);
        setRenameError("");
      }
    }),
  );

  return (
    <div class="sidebar-collection-picker" ref={dropdownRef}>
      <button
        ref={collectionPickerRef}
        type="button"
        class="sidebar-collection-trigger"
        onClick={(event) => {
          event.stopPropagation();
          setIsDropdownOpen(!isDropdownOpen());
        }}
        title="Switch or manage collections"
        aria-label="Choose collection"
        aria-haspopup="listbox"
        aria-expanded={isDropdownOpen() ? "true" : "false"}
        aria-controls="collection-picker-listbox"
        onKeyDown={handleCollectionPickerKeyDown}
      >
        <Icon name="folder" size={13} class="topbar-collection-icon" />
        <span class="topbar-collection-kicker">Collection</span>
        <span class="active-col-name">{activeCol()?.name || "Choose a collection"}</span>
        <Icon name="chevron-down" size={12} class="topbar-collection-chevron" />
      </button>
      <Show when={isDropdownOpen()}>
        <div class="sidebar-dropdown sidebar-collection-dropdown">
          <span class="dropdown-header">Collections</span>
          <div id="collection-picker-listbox" role="listbox" aria-label="Collections">
            <For each={collectionsStore.state.collections}>
              {(collection, index) => (
                <button
                  class="dropdown-item"
                  classList={{ active: activeCol()?.id === collection.id }}
                  type="button"
                  role="option"
                  aria-selected={activeCol()?.id === collection.id ? "true" : "false"}
                  onKeyDown={(event) => handleCollectionOptionKeyDown(event, index())}
                  onClick={() => {
                    void props.requestSwitch(collection.id);
                    setIsDropdownOpen(false);
                  }}
                >
                  <Icon name="folder" size={14} />
                  <span class="dropdown-item-text">{collection.name}</span>
                </button>
              )}
            </For>
          </div>
          <div class="dropdown-divider" />
          <Show when={activeCol()}>
            <Show
              when={renameId()}
              fallback={
                <button
                  class="dropdown-item"
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    startRenameCollection();
                  }}
                >
                  <Icon name="edit" size={14} />
                  <span>Rename collection</span>
                </button>
              }
            >
              <form
                class="collection-rename-form"
                onSubmit={saveCollectionName}
                aria-label="Rename collection"
                aria-busy={renamePending()}
              >
                <label for="collection-rename-input">Collection name</label>
                <input
                  ref={renameInput}
                  id="collection-rename-input"
                  value={renameValue()}
                  disabled={renamePending()}
                  onInput={(event) => setRenameValue(event.currentTarget.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Escape") {
                      event.preventDefault();
                      event.stopPropagation();
                      cancelRenameCollection();
                    }
                  }}
                />
                <Show when={renameError()}>
                  <p role="alert">{renameError()}</p>
                </Show>
                <div>
                  <button
                    class="btn btn-text"
                    type="button"
                    disabled={renamePending()}
                    onClick={cancelRenameCollection}
                  >
                    Cancel
                  </button>
                  <button class="btn btn-primary" type="submit" disabled={renamePending()}>
                    {renamePending() ? "Saving…" : "Save name"}
                  </button>
                </div>
              </form>
            </Show>
            <div class="dropdown-divider" />
          </Show>
          <button
            class="dropdown-item"
            type="button"
            aria-label="New Collection"
            onClick={() => {
              props.onNewCollectionClick();
              setIsDropdownOpen(false);
            }}
          >
            <Icon name="plus" size={14} />
            <span>New Collection</span>
          </button>
          <button
            class="dropdown-item"
            type="button"
            aria-label="Import Local Folder"
            onClick={() => {
              props.onImportFolderClick();
              setIsDropdownOpen(false);
            }}
          >
            <Icon name="folder-plus" size={14} />
            <span>Import Local Folder</span>
          </button>
          <button
            class="dropdown-item"
            type="button"
            aria-label="Import ZIP Archive"
            onClick={() => {
              props.onImportZipClick();
              setIsDropdownOpen(false);
            }}
          >
            <Icon name="file" size={14} />
            <span>Import ZIP Archive</span>
          </button>
        </div>
      </Show>
    </div>
  );
}
