import { describe, expect, it } from "vitest";
import type { FsEntry } from "./types";
import {
  breadcrumbsFor,
  filterEntries,
  invertSelection,
  kindForName,
  parentPath,
  selectAll,
  selectionBytes,
  selectionToSend,
  sortEntries,
  toggleSelection,
} from "./browser";
import { mockDownloadEntries, mockEntries, mockMedia } from "./mockData";

function entry(
  name: string,
  overrides: Partial<FsEntry> = {},
): FsEntry {
  return {
    id: name,
    name,
    path: `/mock/${name}`,
    kind: kindForName(name),
    size: 100,
    modified: 1_700_000_000_000,
    ...overrides,
  };
}

const entries: FsEntry[] = [
  entry("beta.pdf", { size: 500, modified: 3 }),
  entry("Alpha.txt", { size: 100, modified: 1 }),
  entry("photos", { kind: "folder", childCount: 4, modified: 2, size: 0 }),
  entry(".hidden", { size: 50, modified: 4, hidden: true }),
];

describe("file browser helpers", () => {
  it("infers file kinds and labels unknown extensions", () => {
    expect(kindForName("holiday.JPG")).toBe("image");
    expect(kindForName("report.pdf")).toBe("pdf");
    expect(kindForName("build.APK")).toBe("apk");
    expect(kindForName("no-extension")).toBe("other");
  });

  it("sorts by name, date, size and type with folders first", () => {
    const byName = sortEntries(entries, { key: "name", direction: "asc" });
    expect(byName[0]?.name).toBe("photos");
    expect(byName.slice(1).map((item) => item.name)).toEqual([
      ".hidden",
      "Alpha.txt",
      "beta.pdf",
    ]);

    const byDate = sortEntries(entries, { key: "date", direction: "desc" });
    expect(byDate[0]?.name).toBe("photos");
    expect(byDate[1]?.name).toBe(".hidden");

    const bySize = sortEntries(entries, { key: "size", direction: "desc" });
    expect(bySize.map((item) => item.size)).toEqual([0, 500, 100, 50]);

    const byType = sortEntries(entries, { key: "type", direction: "asc" });
    expect(byType[0]?.kind).toBe("folder");
  });

  it("filters by current-folder search and hidden visibility", () => {
    expect(filterEntries(entries, "beta", true).map((item) => item.name)).toEqual([
      "beta.pdf",
    ]);
    expect(filterEntries(entries, "ALPHA", false).map((item) => item.name)).toEqual([
      "Alpha.txt",
    ]);
    expect(filterEntries(entries, "hidden", false)).toHaveLength(0);
    expect(filterEntries(entries, "hidden", true)).toHaveLength(1);
  });

  it("builds breadcrumbs and resolves parents", () => {
    expect(breadcrumbsFor("internal/DCIM/Camera", "Internal Storage").map((crumb) => crumb.label)).toEqual([
      "Internal Storage",
      "DCIM",
      "Camera",
    ]);
    expect(breadcrumbsFor("internal/DCIM/Camera").at(-1)?.path).toBe("internal/DCIM/Camera");
    expect(parentPath("internal/DCIM/Camera")).toBe("internal/DCIM");
    expect(parentPath("internal")).toBeNull();
  });

  it("toggles, selects all, inverts and summarises selection", () => {
    const visible = filterEntries(entries, "", false);
    let selection = toggleSelection([], visible[0]!);
    expect(selection).toHaveLength(1);
    selection = toggleSelection(selection, visible[1]!);
    expect(selection.map((item) => item.name)).toEqual(["beta.pdf", "Alpha.txt"]);
    selection = toggleSelection(selection, visible[0]!);
    expect(selection.map((item) => item.name)).toEqual(["Alpha.txt"]);

    const all = selectAll(visible);
    expect(all).toHaveLength(3);
    const inverted = invertSelection(all, visible);
    expect(inverted).toHaveLength(0);
    expect(selectionBytes(all)).toBe(600);
    expect(selectionToSend(all)[0]?.path).toContain("/mock/");
  });

  it("loads 10,000 mock files and sorts/filters them within a frame budget", () => {
    const memory = (
      performance as Performance & { memory?: { usedJSHeapSize: number } }
    ).memory;
    const heapBefore = memory?.usedJSHeapSize ?? 0;
    const start = performance.now();
    const files = mockDownloadEntries();
    expect(files).toHaveLength(10_008);
    const filtered = filterEntries(files, "report", false);
    expect(filtered.length).toBeGreaterThan(1_000);
    const sorted = sortEntries(filtered, { key: "size", direction: "desc" });
    const visible = sorted.slice(0, 80);
    const elapsed = performance.now() - start;
    const heapDelta = (memory?.usedJSHeapSize ?? heapBefore) - heapBefore;

    expect(visible).toHaveLength(80);
    expect(elapsed).toBeLessThan(1_000);
    expect(heapDelta).toBeLessThan(120 * 1024 * 1024);
    console.info(
      `[files-perf] entries=${files.length} filter+sort=${elapsed.toFixed(1)}ms heapDelta=${(heapDelta / 1024 / 1024).toFixed(1)}MB`,
    );
  });

  it("exposes browsable roots and media collections", () => {
    expect(mockEntries("internal").some((item) => item.name === "Downloads")).toBe(true);
    expect(mockEntries("internal/DCIM/Camera").filter((item) => item.kind === "image").length).toBeGreaterThan(0);
    expect(mockMedia("photos").every((item) => item.kind === "image")).toBe(true);
    expect(mockMedia("videos").every((item) => item.kind === "video")).toBe(true);
    expect(mockMedia("music").every((item) => item.kind === "audio")).toBe(true);
    expect(mockMedia("apps").every((item) => item.kind === "apk")).toBe(true);
  });
});
