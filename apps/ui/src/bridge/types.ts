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

export interface FileToSend {
  name: string;
  size: number;
  /** Local path or content URI; never file contents. */
  path?: string;
}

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

  startReceiving(): Promise<ConnectionState>;
  stopReceiving(): Promise<void>;
  onConnection(listener: (state: ConnectionState) => void): () => void;

  /** Native file picker; returns real paths when available. */
  pickFiles(): Promise<FileToSend[]>;
  /** Native folder picker for sync. */
  pickFolder(): Promise<string | null>;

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
