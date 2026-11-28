import type { FileToSend } from "../bridge";
import type {
  Breadcrumb,
  FileKind,
  FileSort,
  FsEntry,
} from "./types";
import { isFolder } from "./types";

const EXTENSION_KINDS: Record<string, FileKind> = {
  jpg: "image",
  jpeg: "image",
  png: "image",
  gif: "image",
  webp: "image",
  heic: "image",
  svg: "image",
  mp4: "video",
  mkv: "video",
  mov: "video",
  webm: "video",
  avi: "video",
  mp3: "audio",
  wav: "audio",
  flac: "audio",
  m4a: "audio",
  ogg: "audio",
  pdf: "pdf",
  doc: "doc",
  docx: "doc",
  xls: "sheet",
  xlsx: "sheet",
  ppt: "slide",
  pptx: "slide",
  txt: "text",
  md: "text",
  rtf: "text",
  zip: "archive",
  rar: "archive",
  "7z": "archive",
  tar: "archive",
  gz: "archive",
  apk: "apk",
  js: "code",
  ts: "code",
  tsx: "code",
  rust: "code",
  rs: "code",
  py: "code",
  json: "code",
  html: "code",
  css: "code",
  sh: "code",
};

export function kindForName(name: string): FileKind {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "other";
  return EXTENSION_KINDS[name.slice(dot + 1).toLowerCase()] ?? "other";
}

export function kindLabel(kind: FileKind): string {
  switch (kind) {
    case "folder":
      return "Folder";
    case "image":
      return "Image";
    case "video":
      return "Video";
    case "audio":
      return "Audio";
    case "pdf":
      return "PDF";
    case "doc":
      return "Document";
    case "sheet":
      return "Spreadsheet";
    case "slide":
      return "Presentation";
    case "text":
      return "Text";
    case "archive":
      return "Archive";
    case "apk":
      return "Android app";
    case "code":
      return "Code";
    default:
      return "File";
  }
}

/** File-extension label used in compact rows. */
export function extensionLabel(name: string): string {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "FILE";
  return name.slice(dot + 1).toUpperCase().slice(0, 5);
}

const collator = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: "base",
});

export function sortEntries(
  entries: readonly FsEntry[],
  sort: FileSort,
): FsEntry[] {
  const direction = sort.direction === "asc" ? 1 : -1;
  return [...entries].sort((a, b) => {
    // Folders stay grouped above files for name/type sorts.
    if (isFolder(a) !== isFolder(b)) return isFolder(a) ? -1 : 1;
    let comparison = 0;
    switch (sort.key) {
      case "date":
        comparison = a.modified - b.modified;
        break;
      case "size":
        comparison = a.size - b.size;
        break;
      case "type":
        comparison =
          a.kind.localeCompare(b.kind) || collator.compare(a.name, b.name);
        break;
      default:
        comparison = collator.compare(a.name, b.name);
    }
    return comparison * direction;
  });
}

export function filterEntries(
  entries: readonly FsEntry[],
  query: string,
  showHidden: boolean,
): FsEntry[] {
  const needle = query.trim().toLowerCase();
  return entries.filter((entry) => {
    if (!showHidden && entry.hidden) return false;
    if (!needle) return true;
    return entry.name.toLowerCase().includes(needle);
  });
}

export function breadcrumbsFor(path: string, rootLabel = "Internal Storage"): Breadcrumb[] {
  const parts = path.split("/").filter(Boolean);
  if (parts.length === 0) return [];
  const crumbs: Breadcrumb[] = [];
  for (let index = 0; index < parts.length; index += 1) {
    const subPath = parts.slice(0, index + 1).join("/");
    const label =
      index === 0 && (parts[0] === "internal" || path.startsWith("/"))
        ? rootLabel
        : (parts[index] ?? "");
    crumbs.push({ label, path: subPath });
  }
  return crumbs;
}

export function parentPath(path: string): string | null {
  const normalised = path.replace(/\/+$/, "");
  const cut = normalised.lastIndexOf("/");
  if (cut <= 0) return normalised === "internal" || normalised === "sd" ? null : "";
  return normalised.slice(0, cut);
}

export function toggleSelection(
  selection: readonly FsEntry[],
  entry: FsEntry,
): FsEntry[] {
  const exists = selection.some((item) => item.path === entry.path);
  if (exists) return selection.filter((item) => item.path !== entry.path);
  return [...selection, entry];
}

export function selectAll(entries: readonly FsEntry[]): FsEntry[] {
  const unique = new Map<string, FsEntry>();
  for (const entry of entries) unique.set(entry.path, entry);
  return [...unique.values()];
}

export function invertSelection(
  selection: readonly FsEntry[],
  entries: readonly FsEntry[],
): FsEntry[] {
  const selected = new Set(selection.map((item) => item.path));
  return entries.filter((entry) => !selected.has(entry.path));
}

export function isSelected(selection: readonly FsEntry[], path: string): boolean {
  return selection.some((entry) => entry.path === path);
}

export function selectionBytes(selection: readonly FsEntry[]): number {
  return selection.reduce((sum, entry) => sum + entry.size, 0);
}

export function isPreviewable(entry: FsEntry): boolean {
  return (
    entry.kind === "image" ||
    entry.kind === "video" ||
    entry.kind === "audio" ||
    entry.kind === "pdf" ||
    entry.kind === "text" ||
    entry.kind === "code"
  );
}

export function selectionToSend(selection: readonly FsEntry[]): FileToSend[] {
  return selection.map((entry) => ({
    name: entry.name,
    size: entry.size,
    path: entry.path,
  }));
}

export function formatFileDate(ms: number): string {
  if (!ms) return "Unknown date";
  return new Intl.DateTimeFormat(undefined, {
    day: "2-digit",
    month: "short",
    year: "numeric",
  }).format(new Date(ms));
}

/** Best-effort vibration; ignored on desktop and unsupported browsers. */
export function haptic(pattern: number | number[] = 12): void {
  try {
    navigator.vibrate?.(pattern);
  } catch {
    // Haptics are optional.
  }
}
