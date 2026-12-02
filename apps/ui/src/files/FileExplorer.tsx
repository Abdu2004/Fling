import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { useAppStore } from "../store/appStore";
import type { FsEntry, FsRoot, PickerTab, SortKey, ViewMode } from "./types";
import { isFolder } from "./types";
import {
  breadcrumbsFor,
  extensionLabel,
  filterEntries,
  formatFileDate,
  haptic,
  invertSelection,
  isPreviewable,
  isSelected,
  kindLabel,
  selectAll,
  selectionToSend,
  sortEntries,
} from "./browser";
import { FileGlyph, FileThumb } from "./FileVisual";
import { Button, Card, Input, Modal, cx } from "../components/ui";
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  FileIcon,
  FolderIcon,
  SearchIcon,
  SendIcon,
  XIcon,
} from "../components/Icons";
import { humanBytes, timeAgo } from "../lib/format";

const PAGE_SIZE = 80;
/** Auto-load stops here; beyond this the explicit Load more button is used so a
 * long flick cannot mount thousands of rows and stall the main thread. */
const MAX_AUTO_ROWS = 160;

const TABS: Array<{ id: PickerTab; label: string }> = [
  { id: "apps", label: "Apps" },
  { id: "photos", label: "Photos" },
  { id: "videos", label: "Videos" },
  { id: "music", label: "Music" },
  { id: "files", label: "Files" },
];

const SORTS: Array<{ id: SortKey; label: string }> = [
  { id: "name", label: "Name" },
  { id: "date", label: "Date" },
  { id: "size", label: "Size" },
  { id: "type", label: "Type" },
];

export function FileExplorerScreen() {
  return (
    <div>
      <div className="mb-5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">Files</h1>
          <p className="mt-1 text-sm text-muted">
            Browse this device, preview, and send without uploading anything.
          </p>
        </div>
        <span className="rounded-full border border-line bg-surface px-3 py-1 text-[11px] text-muted">
          Metadata only · bytes stay native
        </span>
      </div>
      <FileSurface tab="files" />
    </div>
  );
}

export function FilePickerOverlay() {
  const open = useAppStore((state) => state.pickerOpen);
  const tab = useAppStore((state) => state.pickerTab);
  const close = useAppStore((state) => state.closePicker);
  const setTab = useAppStore((state) => state.setPickerTab);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, close]);

  if (!open) return null;
  return (
    <div
      className="fixed inset-0 z-50 flex flex-col bg-bg tab:p-4 desk:p-8"
      role="dialog"
      aria-modal="true"
      aria-label="Choose files"
    >
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden border-line bg-bg tab:rounded-3xl tab:border tab:shadow-2xl">
        <header className="shrink-0 border-b border-line px-4 pt-4 pb-0 tab:px-6 desk:px-8">
          <div className="flex items-center justify-between gap-3">
            <div>
              <p className="text-[11px] tracking-[0.18em] text-muted uppercase">Add to send</p>
              <h2 className="text-xl font-semibold tracking-tight">Choose files</h2>
            </div>
            <button
              type="button"
              onClick={close}
              aria-label="Close picker"
              className="grid size-12 place-items-center rounded-2xl border border-line bg-surface text-muted hover:text-text"
            >
              <XIcon size={20} />
            </button>
          </div>
          <div className="no-scrollbar -mx-4 mt-4 flex gap-1 overflow-x-auto px-4 tab:-mx-6 tab:px-6 desk:-mx-8 desk:px-8">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                aria-pressed={tab === item.id}
                className={cx(
                  "relative shrink-0 px-3 py-3 text-sm font-medium transition-colors",
                  tab === item.id ? "text-primary" : "text-muted hover:text-text",
                )}
              >
                {item.label}
                {tab === item.id ? (
                  <span className="absolute inset-x-3 bottom-0 h-0.5 rounded-full bg-primary" />
                ) : null}
              </button>
            ))}
          </div>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4 tab:px-6 desk:px-8">
          <FileSurface key={tab} tab={tab} picker />
        </div>
        <SelectionTray embedded />
      </div>
    </div>
  );
}

function FileSurface({ tab, picker = false }: { tab: PickerTab; picker?: boolean }) {
  const listRoots = useAppStore((state) => state.listRoots);
  const listFiles = useAppStore((state) => state.listFiles);
  const listMedia = useAppStore((state) => state.listMedia);
  const openNativePath = useAppStore((state) => state.openPath);
  const [roots, setRoots] = useState<FsRoot[]>([]);
  const [path, setPath] = useState<string | null>(null);
  const [entries, setEntries] = useState<FsEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<string[]>([]);
  const [sortKey, setSortKey] = useState<SortKey>("date");
  const [direction, setDirection] = useState<"asc" | "desc">("desc");
  const [query, setQuery] = useState("");
  const [showHidden, setShowHidden] = useState(false);
  // Photos/videos/music open as a thumbnail grid (Xender/Photos style); the
  // folder browser keeps the denser list.
  const [view, setView] = useState<ViewMode>(tab === "files" ? "list" : "grid");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const [preview, setPreview] = useState<FsEntry | null>(null);
  const [details, setDetails] = useState<FsEntry | null>(null);
  const [menu, setMenu] = useState<{ entry: FsEntry; x: number; y: number } | null>(null);

  const selection = useAppStore((state) => state.selection);
  const toggleSelected = useAppStore((state) => state.toggleSelected);
  const replaceSelection = useAppStore((state) => state.replaceSelection);

  const isFiles = tab === "files";

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      if (isFiles) {
        if (path === null) {
          setEntries([]);
          setRoots(await listRoots());
        } else {
          setEntries(await listFiles(path));
        }
      } else {
        setEntries(await listMedia(tab));
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not read this folder");
      setEntries([]);
    } finally {
      setLoading(false);
    }
  }, [isFiles, path, tab, listRoots, listFiles, listMedia]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    setQuery("");
    setLimit(PAGE_SIZE);
    setView(tab === "files" ? "list" : "grid");
  }, [path, tab]);

  const filtered = useMemo(
    () => filterEntries(entries, query, isFiles ? showHidden : true),
    [entries, query, showHidden, isFiles],
  );
  const sorted = useMemo(
    () => sortEntries(filtered, { key: sortKey, direction }),
    [filtered, sortKey, direction],
  );
  const visible = sorted.slice(0, limit);
  const selectedCount = selection.length;

  const crumbs = useMemo(() => {
    if (!path) return [];
    const storage = roots.find(
      (root) =>
        root.storage !== "quick" &&
        (path === root.path || path.startsWith(`${root.path}/`)),
    );
    if (!storage) return breadcrumbsFor(path);
    const relative = path.slice(storage.path.length).replace(/^\/+/, "");
    const rest = relative ? relative.split("/") : [];
    return [
      { label: storage.label, path: storage.path },
      ...rest.map((label, index) => ({
        label,
        path: [storage.path, ...rest.slice(0, index + 1)].join("/"),
      })),
    ];
  }, [path, roots]);

  const images = useMemo(() => entries.filter((entry) => entry.kind === "image").slice(0, 4), [entries]);
  const pickerTitle = isFiles ? (path ? "Browse files" : "Storage") : TABS.find((t) => t.id === tab)?.label;

  function navigateInto(entry: FsEntry): void {
    if (!isFolder(entry)) return;
    setHistory((items) => (path ? [...items, path] : items));
    setPath(entry.path);
    setLimit(PAGE_SIZE);
    setQuery("");
  }

  function goBack(): void {
    const previous = history[history.length - 1];
    if (previous) {
      setHistory((items) => items.slice(0, -1));
      setPath(previous);
    } else {
      setPath(null);
    }
  }

  function activate(entry: FsEntry): void {
    haptic(8);
    if (isFolder(entry)) {
      navigateInto(entry);
      return;
    }
    if (picker || selectedCount > 0) {
      toggleSelected(entry);
      return;
    }
    if (isPreviewable(entry)) {
      setPreview(entry);
    } else {
      void openExternal(entry);
    }
  }

  async function openExternal(entry: FsEntry): Promise<void> {
    try {
      const ok = await openNativePath(entry.path);
      if (!ok) throw new Error("no viewer available");
    } catch {
      useAppStore.getState().toast(`Could not open ${entry.name}`, "danger");
    }
  }

  function selectVisible(): void {
    replaceSelection(selectAll(sorted));
    haptic();
  }

  function invertVisible(): void {
    replaceSelection(invertSelection(selection, sorted));
    haptic();
  }

  const sentinel = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (limit >= sorted.length || limit >= MAX_AUTO_ROWS || !sentinel.current) return;
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (items) => {
        if (items.some((item) => item.isIntersecting)) {
          setLimit((current) => Math.min(current + PAGE_SIZE, sorted.length));
        }
      },
      { rootMargin: "320px" },
    );
    observer.observe(sentinel.current);
    return () => observer.disconnect();
  }, [limit, sorted.length]);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("scroll", close, true);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("keydown", close);
    };
  }, [menu]);

  return (
    <div className={cx("min-w-0", !picker && "desk:grid desk:grid-cols-[minmax(0,1fr)_300px] desk:gap-5")}>
      <div className="min-w-0">
        {isFiles ? (
          path ? (
            <div className="mb-3 flex items-center gap-1.5">
              <button
                type="button"
                onClick={goBack}
                aria-label={history.length ? "Go back" : "Back to storage"}
                className="grid size-12 shrink-0 place-items-center rounded-xl border border-line text-muted hover:text-text"
              >
                <ChevronLeftIcon size={20} />
              </button>
              <nav
                aria-label="Breadcrumb"
                className="no-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto"
              >
                <button
                  type="button"
                  onClick={() => {
                    setHistory([]);
                    setPath(null);
                  }}
                  className="shrink-0 rounded-lg px-2 py-2 text-xs font-medium text-muted hover:text-primary"
                >
                  Storage
                </button>
                {crumbs.map((crumb, index) => (
                  <span key={crumb.path} className="flex shrink-0 items-center gap-0.5">
                    <ChevronRightIcon size={13} className="text-muted/60" />
                    <button
                      type="button"
                      onClick={() => {
                        setHistory((items) =>
                          path && items[items.length - 1] !== path ? [...items, path] : items,
                        );
                        setPath(crumb.path);
                      }}
                      aria-current={index === crumbs.length - 1 ? "page" : undefined}
                      className={cx(
                        "max-w-40 truncate rounded-lg px-2 py-2 text-xs font-medium",
                        index === crumbs.length - 1 ? "text-text" : "text-muted hover:text-primary",
                      )}
                    >
                      {crumb.label}
                    </button>
                  </span>
                ))}
              </nav>
            </div>
          ) : null
        ) : (
          <div className="mb-4">
            <p className="text-xs font-medium tracking-[0.16em] text-muted uppercase">{pickerTitle}</p>
            <p className="mt-0.5 text-sm text-muted">
              {loading ? "Reading…" : `${entries.length.toLocaleString()} items on this device`}
            </p>
          </div>
        )}

        {isFiles && !path ? (
          error ? (
            <Card className="p-4 text-sm text-danger">
              <p>{error}</p>
              <Button
                variant="secondary"
                size="sm"
                className="mt-3"
                onClick={() => void load()}
              >
                Try again
              </Button>
            </Card>
          ) : loading && roots.length === 0 ? (
            <div className="flex items-center gap-2 px-2 py-10 text-sm text-muted">
              <span className="size-4 animate-spin rounded-full border-2 border-primary border-t-transparent" />
              Looking for storage…
            </div>
          ) : roots.length === 0 ? (
            <div className="rounded-card border border-dashed border-line px-5 py-10 text-center text-sm text-muted">
              No files yet. Received files appear here after a transfer completes.
            </div>
          ) : (
            <StorageRoots
              roots={roots}
              onOpen={(root) => {
                setHistory([]);
                setPath(root.path);
              }}
            />
          )
        ) : (
          <>
            <div className="mb-3 flex flex-wrap items-center gap-2">
              <div className="relative min-w-40 flex-1">
                <SearchIcon
                  size={16}
                  className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted"
                />
                <Input
                  value={query}
                  onChange={(event) => {
                    setQuery(event.target.value);
                    setLimit(PAGE_SIZE);
                  }}
                  placeholder={isFiles ? "Search folder" : `Search ${tab}`}
                  aria-label="Search files"
                  className="h-12 pl-9"
                />
              </div>
              <label className="sr-only" htmlFor="file-sort">
                Sort files
              </label>
              <select
                id="file-sort"
                value={sortKey}
                onChange={(event) => setSortKey(event.target.value as SortKey)}
                className="h-12 rounded-xl border border-line bg-bg/60 px-2.5 text-xs text-text"
              >
                {SORTS.map((sort) => (
                  <option key={sort.id} value={sort.id}>
                    {sort.label}
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() => setDirection((value) => (value === "asc" ? "desc" : "asc"))}
                aria-label={`Sort ${direction === "asc" ? "descending" : "ascending"}`}
                className="grid size-12 place-items-center rounded-xl border border-line text-muted hover:text-text"
              >
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <path d={direction === "asc" ? "M8 16V6m0 0L5 9m3-3 3 3M16 8v10m0 0 3-3m-3 3-3-3" : "M8 8v10m0 0-3-3m3 3 3-3M16 16V6m0 0 3 3m-3-3-3 3"} />
                </svg>
              </button>
              <button
                type="button"
                onClick={() => setView(view === "list" ? "grid" : "list")}
                aria-label={view === "list" ? "Switch to grid" : "Switch to list"}
                className="grid size-12 place-items-center rounded-xl border border-line text-muted hover:text-text"
              >
                {view === "list" ? (
                  <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                    <rect x="3" y="3" width="7" height="7" rx="1" /><rect x="14" y="3" width="7" height="7" rx="1" /><rect x="3" y="14" width="7" height="7" rx="1" /><rect x="14" y="14" width="7" height="7" rx="1" />
                  </svg>
                ) : (
                  <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                    <path d="M4 6h16M4 12h16M4 18h16" />
                  </svg>
                )}
              </button>
              {isFiles ? (
                <button
                  type="button"
                  onClick={() => setShowHidden((value) => !value)}
                  aria-pressed={showHidden}
                  className={cx(
                    "h-12 rounded-xl border px-3 text-xs font-medium",
                    showHidden ? "border-primary/40 bg-primary/10 text-primary" : "border-line text-muted",
                  )}
                >
                  Hidden
                </button>
              ) : null}
            </div>

            <div className="mb-2 flex flex-wrap items-center justify-between gap-2 px-0.5 text-[11px] text-muted">
              <span>
                {loading ? "Reading…" : `${sorted.length.toLocaleString()} item${sorted.length === 1 ? "" : "s"}`}
                {query ? ` · “${query}”` : ""}
              </span>
              <div className="flex items-center gap-1">
                <button type="button" onClick={selectVisible} className="min-h-9 rounded-lg px-2 font-medium text-primary hover:bg-primary/10">
                  Select all
                </button>
                <button type="button" onClick={invertVisible} className="min-h-9 rounded-lg px-2 font-medium text-muted hover:text-text">
                  Invert
                </button>
                {selectedCount > 0 ? (
                  <button type="button" onClick={() => replaceSelection([])} className="min-h-9 rounded-lg px-2 font-medium text-danger">
                    Clear ({selectedCount})
                  </button>
                ) : null}
              </div>
            </div>

            {error ? (
              <Card className="p-4 text-sm text-danger">{error}</Card>
            ) : loading && entries.length === 0 ? (
              <div className="flex items-center gap-2 px-2 py-10 text-sm text-muted">
                <span className="size-4 animate-spin rounded-full border-2 border-primary border-t-transparent" />
                Reading folder…
              </div>
            ) : visible.length === 0 ? (
              <div className="rounded-card border border-dashed border-line px-5 py-10 text-center text-sm text-muted">
                {query ? "Nothing matches that search." : "No files yet in this folder."}
              </div>
            ) : view === "list" ? (
              <ul className="overflow-hidden rounded-2xl border border-line bg-surface/70">
                {visible.map((entry) => (
                  <EntryRow
                    key={entry.path}
                    entry={entry}
                    selected={isSelected(selection, entry.path)}
                    onActivate={() => activate(entry)}
                    onLongPress={() => {
                      if (!isSelected(selection, entry.path)) toggleSelected(entry);
                      haptic(18);
                    }}
                    onMenu={(x, y) => setMenu({ entry, x, y })}
                    onToggle={() => {
                      toggleSelected(entry);
                      haptic();
                    }}
                  />
                ))}
              </ul>
            ) : (
              <ul
                className={cx(
                  "grid gap-2",
                  isFiles
                    ? "grid-cols-2 tab:grid-cols-3 desk:grid-cols-4"
                    : "grid-cols-3 gap-1.5 tab:grid-cols-4 desk:grid-cols-6",
                )}
              >
                {visible.map((entry) => (
                  <EntryCard
                    key={entry.path}
                    entry={entry}
                    media={!isFiles}
                    selected={isSelected(selection, entry.path)}
                    onActivate={() => activate(entry)}
                    onLongPress={() => {
                      if (!isSelected(selection, entry.path)) toggleSelected(entry);
                      haptic(18);
                    }}
                    onMenu={(x, y) => setMenu({ entry, x, y })}
                  />
                ))}
              </ul>
            )}

            {!loading && sorted.length > 0 ? (
              <div className="mt-4 flex flex-col items-center gap-2 pb-2">
                <div ref={sentinel} className="h-1 w-full" />
                <p className="text-[11px] text-muted">
                  Showing {visible.length.toLocaleString()} of {sorted.length.toLocaleString()}
                </p>
                {limit < sorted.length ? (
                  <Button variant="secondary" size="sm" onClick={() => setLimit((value) => value + PAGE_SIZE)}>
                    Load more
                  </Button>
                ) : null}
              </div>
            ) : null}
          </>
        )}

        {!isFiles && !loading && images.length > 0 && !picker ? (
          <div className="mt-6">
            <h3 className="mb-2 text-sm font-semibold">Recent photos</h3>
            <div className="grid grid-cols-4 gap-2">
              {images.map((image) => (
                <button key={image.path} type="button" onClick={() => setPreview(image)} className="overflow-hidden rounded-xl border border-line">
                  <FileThumb entry={image} size={120} rounded="rounded-xl" />
                </button>
              ))}
            </div>
          </div>
        ) : null}
      </div>

      {!picker ? (
        <aside className="mt-6 space-y-3 desk:mt-0">
          <Card className="p-4">
            <p className="text-xs font-semibold tracking-wide text-muted uppercase">This session</p>
            <div className="mt-3 space-y-2.5 text-sm">
              <Row label="Selected" value={String(selection.length)} />
              <Row label="Size" value={humanBytes(selection.reduce((sum, item) => sum + item.size, 0))} />
              <Row label="Destination" value="Nearby device" />
            </div>
            <Button
              className="mt-4 w-full"
              disabled={selection.length === 0}
              onClick={() => useAppStore.getState().openPicker("files")}
            >
              <SendIcon size={16} /> Pick more files
            </Button>
          </Card>
          <Card className="p-4 text-xs leading-relaxed text-muted">
            Long-press a file to start selecting. Folder sends keep their structure. Previews
            use local asset URLs; file bytes never pass through JavaScript.
          </Card>
        </aside>
      ) : null}

      {preview ? <PreviewModal entry={preview} onClose={() => setPreview(null)} onOpen={() => void openExternal(preview)} /> : null}
      {details ? <DetailsModal entry={details} onClose={() => setDetails(null)} /> : null}
      {menu ? (
        <ContextMenu
          entry={menu.entry}
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(null)}
          onOpen={() => {
            setMenu(null);
            activate(menu.entry);
          }}
          onPreview={() => {
            setMenu(null);
            setPreview(menu.entry);
          }}
          onDetails={() => {
            setMenu(null);
            setDetails(menu.entry);
          }}
          onSelect={() => {
            toggleSelected(menu.entry);
            haptic();
            setMenu(null);
          }}
        />
      ) : null}
    </div>
  );
}

function StorageRoots({ roots, onOpen }: { roots: FsRoot[]; onOpen: (root: FsRoot) => void }) {
  const storage = roots.filter((root) => root.storage !== "quick");
  const quick = roots.filter((root) => root.storage === "quick");
  return (
    <div className="space-y-5">
      <div className="grid gap-3 sm:grid-cols-2">
        {storage.map((root, index) => (
          <button key={root.id} type="button" onClick={() => onOpen(root)} className="text-left">
            <Card className="group h-full p-4 transition-colors hover:border-primary/45">
              <div className="flex items-center gap-3">
                <span className="grid size-12 place-items-center rounded-2xl bg-primary/10 text-primary">
                  {index === 0 ? <FileIcon size={23} /> : <FolderIcon size={23} />}
                </span>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-semibold">{root.label}</p>
                  <p className="text-[11px] text-muted">
                    {index === 0 ? "This device" : "Removable storage"}
                  </p>
                </div>
                <ChevronRightIcon size={18} className="text-muted transition-transform group-hover:translate-x-0.5" />
              </div>
              <div className="mt-4 h-1.5 overflow-hidden rounded-full bg-surface-2">
                <div
                  className="h-full rounded-full bg-linear-to-r from-primary-strong to-accent"
                  style={{ width: index === 0 ? "64%" : "38%" }}
                />
              </div>
              <p className="mt-1.5 text-[10px] text-muted">
                {index === 0 ? "78 GB free of 128 GB" : "42 GB free of 64 GB"}
              </p>
            </Card>
          </button>
        ))}
      </div>

      <section>
        <h2 className="mb-2 text-xs font-semibold tracking-[0.14em] text-muted uppercase">Quick links</h2>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
          {quick.map((root) => (
            <button
              key={root.id}
              type="button"
              onClick={() => onOpen(root)}
              className="flex min-h-14 items-center gap-2.5 rounded-xl border border-line bg-surface/80 px-3 text-left text-sm transition-colors hover:border-primary/40 hover:text-primary"
            >
              <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-surface-2 text-primary">
                {root.label === "Downloads" ? <FileIcon size={16} /> : <FolderIcon size={16} />}
              </span>
              <span className="truncate">{root.label}</span>
            </button>
          ))}
        </div>
      </section>

      <Card className="flex items-start gap-3 p-4 text-xs leading-relaxed text-muted">
        <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-warning/10 text-warning">
          <FolderIcon size={17} />
        </span>
        <p>
          Android 11+ hides <span className="text-text">Android/data</span> from ordinary file
          access. Fling shows the folder but it may be empty; use the system picker for those
          files. Windows builds show drives and your user folders.
        </p>
      </Card>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2">
      <span className="text-xs text-muted">{label}</span>
      <span className="truncate text-right text-xs font-medium">{value}</span>
    </div>
  );
}

function useLongPress(onLongPress: () => void, onActivate: () => void) {
  const timer = useRef<number | null>(null);
  const longPressed = useRef(false);
  const clear = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  return {
    onPointerDown: (event: ReactPointerEvent) => {
      if (event.button !== 0) return;
      longPressed.current = false;
      clear();
      timer.current = window.setTimeout(() => {
        longPressed.current = true;
        onLongPress();
      }, 480);
    },
    onPointerUp: clear,
    onPointerLeave: clear,
    onPointerCancel: clear,
    onClick: (event: ReactMouseEvent) => {
      event.stopPropagation();
      if (longPressed.current) {
        longPressed.current = false;
        return;
      }
      onActivate();
    },
  };
}

function EntryRow({
  entry,
  selected,
  onActivate,
  onLongPress,
  onMenu,
  onToggle,
}: {
  entry: FsEntry;
  selected: boolean;
  onActivate: () => void;
  onLongPress: () => void;
  onMenu: (x: number, y: number) => void;
  onToggle: () => void;
}) {
  const press = useLongPress(onLongPress, onActivate);
  const meta = isFolder(entry)
    ? `${entry.childCount !== undefined ? `${entry.childCount} items` : "Folder"}`
    : `${humanBytes(entry.size)} · ${kindLabel(entry.kind)}`;
  return (
    <li className="border-b border-line/60 [contain-intrinsic-size:56px] [content-visibility:auto] last:border-b-0">
      <div
        className={cx(
          "group flex min-h-14 items-center gap-1 pr-1 pl-2 transition-colors",
          selected ? "bg-primary/10" : "hover:bg-surface-2/60",
        )}
        onContextMenu={(event) => {
          event.preventDefault();
          onMenu(event.clientX, event.clientY);
        }}
      >
        <button
          type="button"
          onClick={(event) => {
            event.stopPropagation();
            onToggle();
          }}
          aria-label={selected ? `Deselect ${entry.name}` : `Select ${entry.name}`}
          className="grid size-11 shrink-0 place-items-center rounded-full"
        >
          <span
            className={cx(
              "grid size-5 place-items-center rounded-full border-2 transition-colors",
              selected ? "border-primary bg-primary text-[#00131d]" : "border-line text-transparent",
            )}
          >
            <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3">
              <path d="m5 12 5 5L20 7" />
            </svg>
          </span>
        </button>
        <button
          type="button"
          {...press}
          data-testid="file-entry"
          data-file-name={entry.name}
          data-file-kind={entry.kind}
          className="flex min-h-14 min-w-0 flex-1 items-center gap-3 py-1.5 text-left"
        >
          <FileThumb entry={entry} size={40} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{entry.name}</span>
            <span className="mt-0.5 block truncate text-[11px] text-muted">
              {meta} · {formatFileDate(entry.modified)}
            </span>
          </span>
          {isFolder(entry) ? <ChevronRightIcon size={16} className="mr-1 shrink-0 text-muted/70" /> : null}
        </button>
        <button
          type="button"
          aria-label={`More actions for ${entry.name}`}
          onClick={(event) => {
            event.stopPropagation();
            const rect = event.currentTarget.getBoundingClientRect();
            onMenu(rect.right - 8, rect.bottom + 4);
          }}
          className="grid size-11 shrink-0 place-items-center rounded-xl text-muted hover:bg-surface-2 hover:text-text"
        >
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
            <circle cx="5" cy="12" r="1.8" /><circle cx="12" cy="12" r="1.8" /><circle cx="19" cy="12" r="1.8" />
          </svg>
        </button>
      </div>
    </li>
  );
}

function EntryCard({
  entry,
  selected,
  onActivate,
  onLongPress,
  onMenu,
  media = false,
}: {
  entry: FsEntry;
  selected: boolean;
  onActivate: () => void;
  onLongPress: () => void;
  onMenu: (x: number, y: number) => void;
  /** Thumbnail grid (photos/videos) rather than the folder grid. */
  media?: boolean;
}) {
  const press = useLongPress(onLongPress, onActivate);
  const visual =
    entry.kind === "folder" ||
    entry.kind === "image" ||
    entry.kind === "video" ||
    entry.thumb !== undefined;
  const shape = media ? "aspect-square" : "aspect-[4/3]";
  return (
    <li className="[contain-intrinsic-size:190px] [content-visibility:auto]">
      <button
        type="button"
        {...press}
        data-testid="file-card"
        data-file-name={entry.name}
        onContextMenu={(event) => {
          event.preventDefault();
          onMenu(event.clientX, event.clientY);
        }}
        className={cx(
          "relative flex h-full w-full min-w-0 flex-col gap-2 rounded-2xl border p-2.5 text-left transition-colors",
          selected ? "border-primary/60 bg-primary/10" : "border-line bg-surface/70 hover:border-primary/35",
        )}
      >
        {selected ? (
          <span className="absolute top-2 right-2 z-10 grid size-6 place-items-center rounded-full bg-primary text-[#00131d]">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3">
              <path d="m5 12 5 5L20 7" />
            </svg>
          </span>
        ) : null}
        {visual ? (
          <span className={`relative block ${shape} w-full overflow-hidden rounded-xl`}>
            {entry.kind === "folder" ? (
              <span className="grid size-full place-items-center bg-primary/10 text-primary">
                <FolderIcon size={34} />
              </span>
            ) : (
              <FileThumb entry={entry} fill rounded="rounded-xl" />
            )}
          </span>
        ) : (
          <span className={`grid ${shape} w-full place-items-center rounded-xl bg-surface-2`}>
            <FileGlyph kind={entry.kind} size={44} label={entry.kind === "other" ? extensionLabel(entry.name) : undefined} />
          </span>
        )}
        <span className="min-w-0">
          <span className="block truncate text-xs font-medium">{entry.name}</span>
          <span className="mt-0.5 block text-[10px] text-muted">
            {isFolder(entry) ? `${entry.childCount ?? 0} items` : humanBytes(entry.size)}
          </span>
        </span>
      </button>
    </li>
  );
}

function ContextMenu({
  entry,
  x,
  y,
  onClose,
  onOpen,
  onPreview,
  onDetails,
  onSelect,
}: {
  entry: FsEntry;
  x: number;
  y: number;
  onClose: () => void;
  onOpen: () => void;
  onPreview: () => void;
  onDetails: () => void;
  onSelect: () => void;
}) {
  const toast = useAppStore((state) => state.toast);
  const left = Math.min(x, (typeof window !== "undefined" ? window.innerWidth : 1200) - 220);
  const top = Math.min(y, (typeof window !== "undefined" ? window.innerHeight : 900) - 280);
  const item = (label: string, action: () => void, tone?: "danger") => (
    <button
      type="button"
      onClick={(event) => {
        event.stopPropagation();
        action();
      }}
      className={cx(
        "flex min-h-10 w-full items-center rounded-lg px-3 text-left text-xs hover:bg-surface-2",
        tone === "danger" ? "text-danger" : "text-text",
      )}
    >
      {label}
    </button>
  );
  return (
    <>
      <div className="fixed inset-0 z-40" onClick={onClose} aria-hidden="true" />
      <div
        role="menu"
        aria-label={`Actions for ${entry.name}`}
        className="fixed z-50 w-52 rounded-xl border border-line bg-surface p-1.5 shadow-2xl"
        style={{ left, top }}
        onClick={(event) => event.stopPropagation()}
      >
        {item("Open", onOpen)}
        {item("Preview", onPreview)}
        {item("Select / deselect", onSelect)}
        {item("Send", onSelect)}
        {item("Share", () => {
          void navigator.clipboard?.writeText(entry.path);
          toast("Path copied for sharing", "success");
          onClose();
        })}
        {item("Copy path", () => {
          void navigator.clipboard?.writeText(entry.path);
          toast("Path copied", "success");
          onClose();
        })}
        {item("Details", onDetails)}
      </div>
    </>
  );
}

function PreviewModal({ entry, onClose, onOpen }: { entry: FsEntry; onClose: () => void; onOpen: () => void }) {
  const fileUrl = useAppStore((state) => state.fileUrl)(entry.path);
  const src = entry.thumb ?? fileUrl;
  const [failed, setFailed] = useState(false);
  return (
    <Modal open title={entry.name} onClose={onClose} footer={<div className="flex gap-2"><Button variant="secondary" className="flex-1" onClick={onOpen}>Open in system viewer</Button><Button className="flex-1" onClick={onClose}>Done</Button></div>}>
      <div className="overflow-hidden rounded-xl border border-line bg-black/30">
        {entry.kind === "image" && !failed && src ? (
          <img src={src} alt={entry.name} className="max-h-[60vh] w-full object-contain" onError={() => setFailed(true)} />
        ) : entry.kind === "video" && fileUrl ? (
          <video controls autoPlay className="max-h-[60vh] w-full" src={fileUrl} />
        ) : entry.kind === "audio" && fileUrl ? (
          <div className="flex flex-col items-center gap-4 p-6">
            {src ? <img src={src} alt="" className="size-40 rounded-2xl object-cover" /> : <FileGlyph kind="audio" size={90} />}
            <audio controls autoPlay className="w-full" src={fileUrl} />
          </div>
        ) : entry.kind === "pdf" && fileUrl ? (
          <iframe title={entry.name} src={fileUrl} className="h-[60vh] w-full" />
        ) : entry.kind === "text" || entry.kind === "code" ? (
          <pre className="max-h-[55vh] overflow-auto p-4 text-xs leading-relaxed whitespace-pre-wrap text-text">
            {entry.previewText ?? "Text preview is available in the desktop shell; file bytes are not read by the web UI."}
          </pre>
        ) : (
          <div className="flex flex-col items-center gap-3 p-10 text-center">
            <FileGlyph kind={entry.kind} size={72} />
            <p className="text-sm text-muted">Preview is not available for this file type in the simulator.</p>
            {entry.kind === "image" && src ? <img src={src} alt={entry.name} className="max-h-48 rounded-xl object-contain" /> : null}
          </div>
        )}
      </div>
      <div className="mt-3 grid grid-cols-3 gap-2 text-center">
        <div className="rounded-xl bg-surface-2 px-2 py-2"><p className="text-[10px] text-muted">Size</p><p className="text-xs font-medium">{humanBytes(entry.size)}</p></div>
        <div className="rounded-xl bg-surface-2 px-2 py-2"><p className="text-[10px] text-muted">Type</p><p className="truncate text-xs font-medium">{kindLabel(entry.kind)}</p></div>
        <div className="rounded-xl bg-surface-2 px-2 py-2"><p className="text-[10px] text-muted">Modified</p><p className="text-xs font-medium">{timeAgo(entry.modified)}</p></div>
      </div>
    </Modal>
  );
}

function DetailsModal({ entry, onClose }: { entry: FsEntry; onClose: () => void }) {
  return (
    <Modal open title="File details" onClose={onClose} footer={<Button className="w-full" onClick={onClose}>Close</Button>}>
      <div className="flex items-center gap-3 rounded-xl bg-surface-2 p-3">
        <FileThumb entry={entry} size={52} />
        <div className="min-w-0"><p className="truncate text-sm font-medium">{entry.name}</p><p className="text-[11px] text-muted">{kindLabel(entry.kind)}</p></div>
      </div>
      <dl className="mt-3 divide-y divide-line/60 text-xs">
        {[
          ["Path", entry.path],
          ["Size", isFolder(entry) ? `${entry.childCount ?? 0} items` : humanBytes(entry.size)],
          ["Modified", formatFileDate(entry.modified)],
          ["Type", kindLabel(entry.kind)],
          ["Hidden", entry.hidden ? "Yes" : "No"],
        ].map(([label, value]) => (
          <div key={label} className="flex gap-3 py-2.5">
            <dt className="w-20 shrink-0 text-muted">{label}</dt>
            <dd className="min-w-0 flex-1 break-all text-right">{value}</dd>
          </div>
        ))}
      </dl>
    </Modal>
  );
}

export function SelectionTray({ embedded = false }: { embedded?: boolean }) {
  const selection = useAppStore((state) => state.selection);
  const clearSelection = useAppStore((state) => state.clearSelection);
  const devices = useAppStore((state) => state.devices);
  const sendTo = useAppStore((state) => state.sendTo);
  const closePicker = useAppStore((state) => state.closePicker);
  const [choosing, setChoosing] = useState(false);
  const [sendingTo, setSendingTo] = useState<string | null>(null);

  if (selection.length === 0) return null;
  const bytes = selection.reduce((sum, entry) => sum + entry.size, 0);
  const folders = selection.filter((entry) => entry.kind === "folder").length;

  async function send(deviceId: string): Promise<void> {
    setSendingTo(deviceId);
    const ok = await sendTo(deviceId, selectionToSend(selection));
    setSendingTo(null);
    if (ok) {
      clearSelection();
      setChoosing(false);
      closePicker();
    }
  }

  return (
    <>
      <div
        className={cx(
          "z-40 border-t border-line bg-surface/95 px-3 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] backdrop-blur",
          embedded
            ? ""
            : "fixed inset-x-3 bottom-[calc(4.5rem+env(safe-area-inset-bottom))] rounded-2xl border shadow-2xl tab:bottom-4 tab:left-24 tab:w-[min(520px,calc(100%-7rem))] desk:left-[17rem]",
        )}
      >
        <div className="flex items-center gap-3">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-primary/15 text-primary">
            <FileIcon size={18} />
          </span>
          <div className="min-w-0 flex-1">
            <p className="truncate text-xs font-semibold">
              {selection.length} selected · {humanBytes(bytes)}
            </p>
            <p className="text-[10px] text-muted">
              {folders > 0 ? `${folders} folder${folders === 1 ? "" : "s"} · structure preserved` : "Ready to send"}
            </p>
          </div>
          <button type="button" onClick={clearSelection} className="grid size-10 place-items-center rounded-xl text-muted hover:text-danger" aria-label="Clear selection">
            <XIcon size={17} />
          </button>
          <Button size="sm" onClick={() => setChoosing(true)}>
            <SendIcon size={15} /> Send
          </Button>
        </div>
      </div>
      <Modal
        open={choosing}
        title="Send selection"
        onClose={() => setChoosing(false)}
      >
        <p className="mb-3 text-xs text-muted">
          Choose a nearby device. {selection.length} item{selection.length === 1 ? "" : "s"} · {humanBytes(bytes)}
        </p>
        {devices.length === 0 ? (
          <p className="rounded-xl bg-surface-2 p-4 text-sm text-muted">No devices nearby yet.</p>
        ) : (
          <ul className="space-y-2">
            {devices.map((device) => (
              <li key={device.id}>
                <button
                  type="button"
                  disabled={sendingTo !== null}
                  onClick={() => void send(device.id)}
                  className="flex min-h-14 w-full items-center justify-between gap-3 rounded-xl border border-line px-3 text-left hover:border-primary/50"
                >
                  <span className="min-w-0">
                    <span className="block truncate text-sm font-medium">{device.alias}</span>
                    <span className="block text-[11px] text-muted">{device.model ?? device.address}</span>
                  </span>
                  <span className="text-xs text-primary">{sendingTo === device.id ? "Sending…" : "Send"}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </Modal>
    </>
  );
}

export function FilePickerIcon() {
  return <FolderIcon size={18} />;
}

