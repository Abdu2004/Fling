/** Wire-level types shared by the UI and the Tauri bridge (Stage 6). */

export type DeviceType = "mobile" | "desktop" | "web" | "headless" | "server";

export interface Device {
  id: string;
  alias: string;
  model?: string;
  type: DeviceType;
  fingerprint: string;
  address: string;
  port: number;
  /** Peer advertises Fling fast mode (chunked, resumable). */
  fast: boolean;
}

export type TransferDirection = "send" | "receive";

export type FileStatus =
  | "queued"
  | "active"
  | "done"
  | "failed"
  | "cancelled";

export interface TransferFile {
  id: string;
  name: string;
  size: number;
  transferred: number;
  status: FileStatus;
}

export type TransferStatus =
  | "preparing"
  | "waiting"
  | "active"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export interface Transfer {
  id: string;
  direction: TransferDirection;
  peer: Device;
  files: TransferFile[];
  status: TransferStatus;
  bytesPerSecond: number;
  startedAt: number;
  finishedAt?: number;
  error?: string;
}

export type HistoryStatus = "completed" | "failed" | "cancelled";

export interface HistoryEntry {
  id: string;
  direction: TransferDirection;
  peerAlias: string;
  fileName: string;
  bytes: number;
  status: HistoryStatus;
  timestamp: number;
}

export type ThemeMode = "system" | "light" | "dark";
export type MeteredPolicy = "never" | "ask" | "always";

export interface Settings {
  alias: string;
  theme: ThemeMode;
  downloadDir: string;
  autoAccept: boolean;
  historyEnabled: boolean;
  historyLimit: number;
  syncEnabled: boolean;
  meteredPolicy: MeteredPolicy;
  saveToGallery: boolean;
  keepScreenAwake: boolean;
  trustedDevices: string[];
}

export type ConnectionStage =
  | "idle"
  | "starting-hotspot"
  | "waiting"
  | "peer-joined"
  | "same-wifi"
  | "failed";

export interface ConnectionState {
  stage: ConnectionStage;
  ssid: string;
  password: string;
  /** `fling://connect/...` payload to render as a QR code. */
  qrPayload: string;
  /** Human-readable fallback/error note, when any. */
  note?: string;
  peers: number;
  /** Seconds left in the join window; 0 when not waiting. */
  timeLeftSecs: number;
}

export interface IncomingRequest {
  id: string;
  peer: Device;
  /** `id` is the sender's file id; receive-progress events use the same id. */
  files: Array<{ id: string; name: string; size: number }>;
  expiresAt: number;
}

export type SyncStatus = "up-to-date" | "pending" | "blocked";
export type ConflictPolicy = "skip" | "overwrite" | "rename";

export interface SyncPlan {
  folder: string;
  status: SyncStatus;
  filesToSend: number;
  bytesToSend: number;
  unchanged: number;
  conflicts: number;
  blockedReason?: string;
}

export type Route =
  | "home"
  | "send"
  | "receive"
  | "transfers"
  | "history"
  | "files"
  | "sync"
  | "settings";

export interface Toast {
  id: string;
  message: string;
  tone: "success" | "danger" | "info";
}
