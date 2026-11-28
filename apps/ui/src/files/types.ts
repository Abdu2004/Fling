/** Metadata-only file model. File bytes never cross the bridge. */

export type FileKind =
  | "folder"
  | "image"
  | "video"
  | "audio"
  | "pdf"
  | "doc"
  | "sheet"
  | "slide"
  | "text"
  | "archive"
  | "apk"
  | "code"
  | "other";

export interface FsEntry {
  id: string;
  name: string;
  /** Absolute native path, content URI, or virtual mock path. */
  path: string;
  kind: FileKind;
  size: number;
  /** Unix milliseconds. */
  modified: number;
  hidden?: boolean;
  /** Optional thumbnail/data URL. Real shells may supply an asset URL. */
  thumb?: string;
  previewText?: string;
  childCount?: number;
  durationSecs?: number;
}

export interface FsRoot {
  id: string;
  label: string;
  path: string;
  storage: "internal" | "sd" | "quick";
}

export type PickerTab = "apps" | "photos" | "videos" | "music" | "files";

export type SortKey = "name" | "date" | "size" | "type";
export type SortDirection = "asc" | "desc";
export type ViewMode = "list" | "grid";

export interface FileSort {
  key: SortKey;
  direction: SortDirection;
}

export interface Breadcrumb {
  label: string;
  path: string;
}

export function isFolder(entry: FsEntry): boolean {
  return entry.kind === "folder";
}
