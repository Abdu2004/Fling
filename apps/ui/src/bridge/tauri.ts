import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ConflictPolicy,
  ConnectionState,
  Device,
  HistoryEntry,
  IncomingRequest,
  Settings,
  SyncPlan,
  Transfer,
  TransferFile,
  TransferStatus,
} from "../types";
import type {
  DiscoveryDiagnostic,
  FileToSend,
  FlingBridge,
  ScanOutcome,
} from "./types";
import type { FsEntry, FsRoot, PickerTab } from "../files/types";

interface Bootstrap {
  device: Device;
  settings: Settings;
  connection: ConnectionState;
  history: HistoryEntry[];
  devices: Device[];
}

interface SendResult {
  sessionId: string;
  transfer: Transfer;
}

interface TransferSignal {
  kind: "state" | "progress" | "fileDone" | "done" | "failed";
  sessionId: string;
  peer?: string;
  state?: string;
  direction?: string;
  sentBytes?: number;
  totalBytes?: number;
  speedBps?: number;
  etaSecs?: number | null;
  fileName?: string;
  error?: string;
}

interface ReceiveProgress {
  sessionId: string;
  fileId: string;
  received: number;
  total: number;
}

const idle = (): ConnectionState => ({
  stage: "idle",
  ssid: "",
  password: "",
  qrPayload: "",
  peers: 0,
  timeLeftSecs: 0,
});

function mapStatus(state: string): TransferStatus {
  switch (state) {
    case "queued":
      return "preparing";
    case "waiting":
      return "waiting";
    case "active":
    case "resumed":
      return "active";
    case "paused":
      return "paused";
    case "done":
      return "done";
    case "failed":
      return "failed";
    case "cancelled":
      return "cancelled";
    default:
      return "active";
  }
}

/**
 * Real bridge: forwards to `apps/tauri/src-tauri/src/commands.rs` and rebuilds
 * UI snapshots from `fling://*` events. Selected automatically inside Tauri.
 */
export class TauriBridge implements FlingBridge {
  private devices: Device[] = [];
  private transfers = new Map<string, Transfer>();
  private historyEntries: HistoryEntry[] = [];
  private settingsCache: Settings | null = null;
  private connectionCache: ConnectionState = idle();
  private pendingIncoming: IncomingRequest | null = null;
  private unlisteners: UnlistenFn[] = [];
  private listening: Promise<void> | null = null;

  private deviceListeners = new Set<(devices: Device[]) => void>();
  private transferListeners = new Set<(transfers: Transfer[]) => void>();
  private connectionListeners = new Set<(state: ConnectionState) => void>();
  private incomingListeners = new Set<(request: IncomingRequest) => void>();
  private historyListeners = new Set<(entries: HistoryEntry[]) => void>();

  private ensureListening(): Promise<void> {
    this.listening ??= this.startListening();
    return this.listening;
  }

  private async startListening(): Promise<void> {
    this.unlisteners.push(
      await listen<Device[]>("fling://devices", (event) => {
        this.devices = event.payload;
        this.deviceListeners.forEach((listener) => listener([...this.devices]));
      }),
      await listen<ConnectionState>("fling://connection", (event) => {
        this.connectionCache = event.payload;
        this.connectionListeners.forEach((listener) =>
          listener(event.payload),
        );
      }),
      await listen<IncomingRequest>("fling://incoming", (event) => {
        this.pendingIncoming = event.payload;
        this.incomingListeners.forEach((listener) => listener(event.payload));
      }),
      await listen<string>("fling://incoming-resolved", () => {
        this.pendingIncoming = null;
      }),
      await listen<{ requestId: string; sessionId: string }>(
        "fling://incoming-accepted",
        (event) => {
          const transfer = this.transfers.get(event.payload.requestId);
          if (transfer) {
            this.transfers.delete(event.payload.requestId);
            transfer.id = event.payload.sessionId;
            this.transfers.set(event.payload.sessionId, transfer);
            this.emitTransfers();
          }
        },
      ),
      await listen<TransferSignal>("fling://transfer-event", (event) => {
        this.applyTransferSignal(event.payload);
      }),
      await listen<ReceiveProgress>("fling://receive-progress", (event) => {
        this.applyReceiveProgress(event.payload);
      }),
      await listen<HistoryEntry[]>("fling://history", (event) => {
        this.historyEntries = event.payload;
        this.historyListeners.forEach((listener) =>
          listener([...this.historyEntries]),
        );
      }),
      await listen<string>("fling://error", (event) => {
        console.warn("[fling]", event.payload);
      }),
    );
  }

  private emitTransfers(): void {
    const snapshot = [...this.transfers.values()];
    this.transferListeners.forEach((listener) => listener(snapshot));
  }

  private applyTransferSignal(signal: TransferSignal): void {
    const transfer = this.transfers.get(signal.sessionId);
    if (!transfer) return;
    switch (signal.kind) {
      case "state": {
        transfer.status = mapStatus(signal.state ?? "active");
        if (transfer.status === "done") {
          transfer.files = transfer.files.map((file) => ({
            ...file,
            transferred: file.size,
            status: "done",
          }));
        }
        break;
      }
      case "progress": {
        const sent = signal.sentBytes ?? 0;
        const speed = signal.speedBps ?? 0;
        transfer.bytesPerSecond = speed;
        transfer.status = "active";
        let remaining = sent;
        transfer.files = transfer.files.map((file) => {
          const moved = Math.max(0, Math.min(file.size, remaining));
          remaining -= moved;
          return {
            ...file,
            transferred: moved,
            status: moved >= file.size ? "done" : "active",
          };
        });
        break;
      }
      case "fileDone": {
        transfer.files = transfer.files.map((file) =>
          file.name === signal.fileName
            ? { ...file, transferred: file.size, status: "done" }
            : file,
        );
        break;
      }
      case "done": {
        transfer.status = "done";
        transfer.files = transfer.files.map((file) => ({
          ...file,
          transferred: file.size,
          status: "done",
        }));
        break;
      }
      case "failed": {
        transfer.status = "failed";
        transfer.error = signal.error;
        break;
      }
    }
    this.emitTransfers();
  }

  private applyReceiveProgress(progress: ReceiveProgress): void {
    const transfer = this.transfers.get(progress.sessionId);
    if (!transfer) return;
    transfer.status = "active";
    transfer.files = transfer.files.map((file) =>
      file.id === progress.fileId
        ? {
            ...file,
            transferred: progress.received,
            status: progress.received >= progress.total ? "done" : "active",
          }
        : file,
    );
    this.emitTransfers();
  }

  async discover(): Promise<Device[]> {
    await this.ensureListening();
    const boot = await invoke<Bootstrap>("bootstrap");
    this.devices = boot.devices;
    this.historyEntries = boot.history;
    this.settingsCache = boot.settings;
    this.connectionCache = boot.connection;
    this.deviceListeners.forEach((listener) => listener([...this.devices]));
    const devices = await invoke<Device[]>("discover");
    this.devices = devices;
    return devices;
  }

  onDevices(listener: (devices: Device[]) => void): () => void {
    void this.ensureListening();
    this.deviceListeners.add(listener);
    listener([...this.devices]);
    return () => this.deviceListeners.delete(listener);
  }

  async startReceiving(): Promise<ConnectionState> {
    await this.ensureListening();
    const state = await invoke<ConnectionState>("start_receiving");
    this.connectionCache = state;
    return state;
  }

  async stopReceiving(): Promise<void> {
    await invoke("stop_receiving");
    this.connectionCache = idle();
  }

  onConnection(listener: (state: ConnectionState) => void): () => void {
    void this.ensureListening();
    this.connectionListeners.add(listener);
    listener(this.connectionCache);
    return () => this.connectionListeners.delete(listener);
  }

  async pickFiles(): Promise<FileToSend[]> {
    const picked = await invoke<Array<{ name: string; size: number; path: string }>>(
      "pick_files",
    );
    return picked.map((file) => ({
      name: file.name,
      size: file.size,
      path: file.path,
    }));
  }

  async pickFolder(): Promise<string | null> {
    return invoke<string | null>("pick_folder");
  }

  async scanQr(): Promise<ScanOutcome> {
    const { checkPermissions, requestPermissions, scan } = await import(
      "@tauri-apps/plugin-barcode-scanner"
    );
    // Never open the camera without permission: on Android the native scanner
    // throws (and used to take the app down) instead of prompting.
    try {
      let permission = await checkPermissions();
      if (permission !== "granted") {
        permission = await requestPermissions();
      }
      if (permission !== "granted") {
        return { kind: "denied" };
      }
    } catch (error) {
      return {
        kind: "error",
        message: error instanceof Error ? error.message : String(error ?? ""),
      };
    }

    try {
      // `windowed` puts the camera *behind* the transparent webview so the
      // React overlay (scrim, cutout, brackets, scan line) draws on top of the
      // live feed. No format filter: the plugin mis-maps a QR-only list and
      // ML Kit then scans nothing at all — all formats includes QR_CODE.
      const result = await scan({ windowed: true });
      return { kind: "decoded", content: result.content };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error ?? "");
      if (/cancel/i.test(message)) return { kind: "cancelled" };
      return { kind: "error", message };
    }
  }

  async cancelQr(): Promise<void> {
    try {
      const { cancel } = await import("@tauri-apps/plugin-barcode-scanner");
      await cancel();
    } catch {
      // Nothing was scanning; the overlay still closes.
    }
  }

  async connectQr(content: string): Promise<Device> {
    // `connect_scanned` performs the pinned-TLS /register handshake. Bound it
    // here so the UI can show a retry instead of hanging on an unreachable IP.
    const timeout = new Promise<never>((_, reject) => {
      setTimeout(() => reject(new Error("timed out")), 10_000);
    });
    return Promise.race([
      invoke<Device>("connect_scanned", { payload: content }),
      timeout,
    ]);
  }

  async discoveryDiagnostics(): Promise<DiscoveryDiagnostic> {
    return invoke<DiscoveryDiagnostic>("discovery_diagnostics");
  }

  async listRoots(): Promise<FsRoot[]> {
    return invoke<FsRoot[]>("list_roots");
  }

  async listFiles(path: string): Promise<FsEntry[]> {
    return invoke<FsEntry[]>("list_directory", { path });
  }

  async listMedia(tab: Exclude<PickerTab, "files">): Promise<FsEntry[]> {
    return invoke<FsEntry[]>("list_media", { kind: tab });
  }

  async openPath(path: string): Promise<boolean> {
    return invoke<boolean>("open_path", { path });
  }

  fileUrl(path: string): string | null {
    try {
      return convertFileSrc(path);
    } catch {
      return null;
    }
  }

  async send(
    deviceId: string,
    files: FileToSend[],
    joinToken?: string,
  ): Promise<Transfer> {
    await this.ensureListening();
    const paths = files.map((file) => file.path ?? file.name);
    const result = await invoke<SendResult>("send", {
      peerId: deviceId,
      paths,
      joinToken,
    });
    this.transfers.set(result.sessionId, result.transfer);
    this.emitTransfers();
    return result.transfer;
  }

  async pauseTransfer(id: string): Promise<void> {
    await invoke<boolean>("pause_transfer", { id });
    const transfer = this.transfers.get(id);
    if (transfer) transfer.status = "paused";
    this.emitTransfers();
  }

  async resumeTransfer(id: string): Promise<void> {
    await invoke<boolean>("resume_transfer", { id });
    const transfer = this.transfers.get(id);
    if (transfer) transfer.status = "active";
    this.emitTransfers();
  }

  async cancelTransfer(id: string): Promise<void> {
    await invoke<boolean>("cancel_transfer", { id });
    const transfer = this.transfers.get(id);
    if (transfer) {
      transfer.status = "cancelled";
      transfer.files = transfer.files.map((file) =>
        file.status === "done" ? file : { ...file, status: "cancelled" },
      );
    }
    this.emitTransfers();
  }

  onTransfers(listener: (transfers: Transfer[]) => void): () => void {
    void this.ensureListening();
    this.transferListeners.add(listener);
    listener([...this.transfers.values()]);
    return () => this.transferListeners.delete(listener);
  }

  async respondToRequest(id: string, accept: boolean): Promise<void> {
    await this.ensureListening();
    const request = this.pendingIncoming;
    await invoke<boolean>("respond_to_request", { id, accept });
    if (accept && request) {
      const files: TransferFile[] = request.files.map((file, index) => ({
        id: `${id}-${index}`,
        name: file.name,
        size: file.size,
        transferred: 0,
        status: "queued",
      }));
      this.transfers.set(id, {
        id,
        direction: "receive",
        peer: request.peer,
        files,
        status: "active",
        bytesPerSecond: 0,
        startedAt: Date.now(),
      });
      this.emitTransfers();
    }
    this.pendingIncoming = null;
  }

  onIncoming(listener: (request: IncomingRequest) => void): () => void {
    void this.ensureListening();
    this.incomingListeners.add(listener);
    if (this.pendingIncoming) listener(this.pendingIncoming);
    return () => this.incomingListeners.delete(listener);
  }

  async history(): Promise<HistoryEntry[]> {
    this.historyEntries = await invoke<HistoryEntry[]>("history");
    return [...this.historyEntries];
  }

  async clearHistory(): Promise<void> {
    await invoke("clear_history");
    this.historyEntries = [];
    this.historyListeners.forEach((listener) => listener([]));
  }

  onHistory(listener: (entries: HistoryEntry[]) => void): () => void {
    void this.ensureListening();
    this.historyListeners.add(listener);
    listener([...this.historyEntries]);
    return () => this.historyListeners.delete(listener);
  }

  async getSettings(): Promise<Settings> {
    this.settingsCache = await invoke<Settings>("get_settings");
    return this.settingsCache;
  }

  async saveSettings(settings: Settings): Promise<Settings> {
    const result = await invoke<{
      settings: Settings;
      restartRequired: boolean;
    }>("save_settings", { settings });
    this.settingsCache = result.settings;
    return result.settings;
  }

  async planSync(
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<SyncPlan> {
    return invoke<SyncPlan>("plan_sync", { peerId, folder, policy, metered });
  }

  async startSync(
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<Transfer> {
    return invoke<Transfer>("start_sync", { peerId, folder, policy, metered });
  }

  dispose(): void {
    this.unlisteners.forEach((unlisten) => unlisten());
    this.unlisteners = [];
    this.listening = null;
    this.deviceListeners.clear();
    this.transferListeners.clear();
    this.connectionListeners.clear();
    this.incomingListeners.clear();
    this.historyListeners.clear();
  }
}
