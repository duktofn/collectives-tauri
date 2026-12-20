import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CollectionPicker } from "./CollectionPicker";
import { Sidebar } from "./Sidebar";

afterEach(cleanup);

describe("Sidebar & CollectionPicker accessibility contract", () => {
  it("uses a labelled collection button and keeps actions outside the listbox", () => {
    render(() => (
      <CollectionPicker
        onNewCollectionClick={vi.fn()}
        onImportFolderClick={vi.fn()}
        onImportZipClick={vi.fn()}
        requestSwitch={vi.fn(async () => true)}
      />
    ));
    const trigger = document.querySelector<HTMLButtonElement>('[aria-label="Choose collection"]');
    expect(trigger?.getAttribute("aria-haspopup")).toBe("listbox");
    expect(trigger?.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(trigger!);
    expect(document.querySelector('[role="listbox"]')).toBeTruthy();
    expect(document.querySelectorAll('[role="listbox"] [role="option"]')).toHaveLength(0);
    expect(document.querySelector('[aria-label="New Collection"]')?.closest('[role="listbox"]')).toBeNull();
  });

  it("renders sidebar navigation with the collection picker in its footer", () => {
    render(() => (
      <Sidebar
        onNewNoteClick={vi.fn()}
        recoveryDraftCount={0}
        onReviewRecovery={vi.fn()}
        onNewCollectionClick={vi.fn()}
        onImportFolderClick={vi.fn()}
        onImportZipClick={vi.fn()}
        requestSelect={vi.fn(async () => true)}
        requestFolderRefSelect={vi.fn(async () => true)}
        requestSwitch={vi.fn(async () => true)}
        onReviewMovePrompt={vi.fn()}
      />
    ));
    expect(document.querySelector('[aria-label="Collection navigation"]')).toBeTruthy();
    expect(document.querySelector('.sidebar-footer [aria-label="Choose collection"]')).toBeTruthy();
  });
});
