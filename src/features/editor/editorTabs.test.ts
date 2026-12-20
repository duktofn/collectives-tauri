import { beforeEach, describe, expect, it } from "vitest";
import { editorTabsStore, isSameTabPath, tabLabelForPath } from "./editorTabs";

describe("editorTabsStore", () => {
  beforeEach(() => {
    editorTabsStore.resetForTests();
  });

  it("deduplicates tabs by normalized Windows/POSIX path and updates labels cleanly", () => {
    editorTabsStore.ensureTab("col-1", "e1", "D:\\Notes\\Alpha.md");
    editorTabsStore.ensureTab("col-1", "e1", "d:/notes/alpha.md");
    editorTabsStore.ensureTab("col-1", "e2", "D:/Notes/Beta.ts");

    const tabs = editorTabsStore.getTabs("col-1");
    expect(tabs).toHaveLength(2);
    expect(tabs[0].label).toBe("alpha");
    expect(tabs[1].label).toBe("Beta.ts");
    expect(isSameTabPath("D:\\Notes\\Alpha.md", "d:/notes/alpha.md")).toBe(true);
    expect(tabLabelForPath("D:/Notes/Guide.md")).toBe("Guide");
  });

  it("picks right neighbor then left neighbor when closing a tab and keeps collections isolated", () => {
    editorTabsStore.ensureTab("col-1", "e1", "D:/a.md");
    editorTabsStore.ensureTab("col-1", "e2", "D:/b.md");
    editorTabsStore.ensureTab("col-1", "e3", "D:/c.md");
    editorTabsStore.ensureTab("col-2", "x1", "D:/other.md");

    // Closing middle tab selects right neighbor (c.md).
    expect(editorTabsStore.getNextTabAfterClose("col-1", "D:/b.md")?.path).toBe("D:/c.md");
    editorTabsStore.removeTab("col-1", "D:/b.md");
    expect(editorTabsStore.getTabs("col-1").map((t) => t.label)).toEqual(["a", "c"]);

    // Closing last tab selects left neighbor (a.md).
    expect(editorTabsStore.getNextTabAfterClose("col-1", "D:/c.md")?.path).toBe("D:/a.md");
    editorTabsStore.removeTab("col-1", "D:/c.md");

    // Closing sole remaining tab returns null.
    expect(editorTabsStore.getNextTabAfterClose("col-1", "D:/a.md")).toBeNull();
    editorTabsStore.removeTab("col-1", "D:/a.md");
    expect(editorTabsStore.getTabs("col-1")).toHaveLength(0);

    // Other collection tabs stay untouched.
    expect(editorTabsStore.getTabs("col-2").map((t) => t.label)).toEqual(["other"]);
  });
});
