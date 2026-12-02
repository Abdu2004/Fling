import type {
  ConflictPolicy,
  ConnectionState,
  Device,
  HistoryEntry,
  IncomingRequest,
  Settings,
  SyncPlan,
  Transfer,
} from "../types";
import type { FsEntry, FsRoot, PickerTab } from "../files/types";

export interface FileToSend {
  name: string;
  size: number;
  /** Local path or content URI; never file contents. */
  path?: string;
}

/**
 * Result of opening the camera to scan a QR code.
 *
 * `decoded` deliberately does not connect: the UI validates the payload first,
 * then asks for a connection so it can show "Connecting…" while the TLS
 * handshake runs.
 */
/** Shape of the `discovery_diagnostics` command, shown on Settings → Debug. */
export interface DiscoveryDiagnostic {
  available: boolean;
  error?: string;
  bound?: string | null;
  port?: number;
  joinedMulticast?: boolean;
  interfaces?: string[];
  broadcastTargets?: string[];
  packetsReceived?: number;
  packetsSent?: number;
  lastError?: string | null;
}

/** Android 12+ prerequisites reported by the native shell. */
export interface NetworkStatus {
  wifiEnabled: boolean;
  locationEnabled: boolean;
  hotspotActive: boolean;
  /** True when Fling opened a system settings panel for the user. */
  prompted: boolean;
}

export type ScanOutcome =
  | { kind: "decoded"; content: string }
  | { kind: "cancelled" }
  | { kind: "denied" }
  | { kind: "unavailable" }
  | { kind: "error"; message: string };

/**
 * Everything the UI is allowed to ask the native core to do.
 *
 * Implemented by `MockBridge` for development/tests. Stage 6 adds a
 * `TauriBridge` that forwards these calls to `fling-core` commands and
 * converts its events into the same listener callbacks. The interface is
 * deliberately small and serialisable: paths and metadata cross it, never
 * file bytes.
 */
export interface FlingBridge {
  discover(): Promise<Device[]>;
  onDevices(listener: (devices: Device[]) => void): () => void;

  startReceiving(hotspot?: boolean): Promise<ConnectionState>;
  stopReceiving(): Promise<void>;
  /** Join the receiver's hotspot before connecting (Android only). */
  joinHotspot?: (ssid: string, password: string) => Promise<void>;
  /** Leave a joined hotspot and return to the normal network. */
  leaveHotspot?: () => Promise<void>;
  /**
   * Check Wi-Fi/location/hotspot state before sending or receiving. With
   * `prompt`, Android opens the matching system panel when something is off.
   */
  checkNetworkState?: (mode: "send" | "receive", prompt?: boolean) => Promise<NetworkStatus>;
  onConnection(listener: (state: ConnectionState) => void): () => void;

  /** Native file picker; returns real paths when available. */
  pickFiles(): Promise<FileToSend[]>;
  /** Open the camera and scan a QR code. Never connects on its own. */
  scanQr?: () => Promise<ScanOutcome>;
  /** Stop the camera without decoding anything. */
  cancelQr?: () => Promise<void>;
  /** Connect to the device described by a scanned Fling QR payload. */
  connectQr?: (content: string) => Promise<Device>;
  /** Discovery state for the Settings → Debug panel. */
  discoveryDiagnostics?: () => Promise<DiscoveryDiagnostic>;
  /** Native folder picker for sync. */
  pickFolder(): Promise<string | null>;

  /** Metadata-only file browsing; file bytes never cross this bridge. */
  listRoots(): Promise<FsRoot[]>;
  listFiles(path: string): Promise<FsEntry[]>;
  listMedia(tab: Exclude<PickerTab, "files">): Promise<FsEntry[]>;
  openPath(path: string): Promise<boolean>;
  /** Asset URL for thumbnails/previews, when the shell supports it. */
  fileUrl(path: string): string | null;

  send(
    deviceId: string,
    files: FileToSend[],
    joinToken?: string,
  ): Promise<Transfer>;
  pauseTransfer(id: string): Promise<void>;
  resumeTransfer(id: string): Promise<void>;
  cancelTransfer(id: string): Promise<void>;
  onTransfers(listener: (transfers: Transfer[]) => void): () => void;

  respondToRequest(id: string, accept: boolean): Promise<void>;
  onIncoming(listener: (request: IncomingRequest) => void): () => void;
  /** Demo/test hooks; absent on the real bridge. */
  simulateIncoming?: () => void;

  history(): Promise<HistoryEntry[]>;
  clearHistory(): Promise<void>;
  onHistory(listener: (entries: HistoryEntry[]) => void): () => void;

  getSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<Settings>;

  planSync(
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<SyncPlan>;
  startSync(
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<Transfer>;

  dispose(): void;
}
