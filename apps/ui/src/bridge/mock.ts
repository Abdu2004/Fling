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
} from "../types";
import type { FileToSend, FlingBridge, NetworkStatus } from "./types";
import type { FsEntry, FsRoot, PickerTab } from "../files/types";
import { MOCK_ROOTS, mockEntries, mockMedia } from "../files/mockData";

export interface MockOptions {
  /** Resolve every action immediately and schedule no timers (tests). */
  instant?: boolean;
  /** Simulate discovery waves, hotspot join and an incoming request. */
  demo?: boolean;
}

const DEVICES: Device[] = [
  {
    id: "dev-pixel",
    alias: "Pixel 9 Pro",
    model: "Google Pixel 9 Pro",
    type: "mobile",
    fingerprint: "a1".repeat(32),
    address: "192.168.43.24",
    port: 53317,
    fast: true,
  },
  {
    id: "dev-studio",
    alias: "Studio PC",
    model: "Windows 11 · Ryzen 7",
    type: "desktop",
    fingerprint: "b2".repeat(32),
    address: "192.168.43.10",
    port: 53317,
    fast: true,
  },
  {
    id: "dev-mac",
    alias: "MacBook Air",
    model: "macOS 15",
    type: "desktop",
    fingerprint: "c3".repeat(32),
    address: "192.168.43.18",
    port: 53317,
    fast: false,
  },
  {
    id: "dev-tv",
    alias: "Living Room TV",
    model: "Android TV",
    type: "headless",
    fingerprint: "d4".repeat(32),
    address: "192.168.43.31",
    port: 53317,
    fast: false,
  },
  {
    id: "dev-riya",
    alias: "Riya's Phone",
    model: "Galaxy S24",
    type: "mobile",
    fingerprint: "e5".repeat(32),
    address: "192.168.43.27",
    port: 53317,
    fast: true,
  },
];

const SETTINGS: Settings = {
  alias: "Swift Falcon",
  theme: "dark",
  downloadDir: "~/Downloads/Fling",
  autoAccept: false,
  historyEnabled: true,
  historyLimit: 500,
  syncEnabled: false,
  meteredPolicy: "ask",
  saveToGallery: true,
  keepScreenAwake: false,
  trustedDevices: ["f6".repeat(32)],
};

function seedHistory(): HistoryEntry[] {
  const now = Date.now();
  const rows: Array<[HistoryEntry["direction"], string, string, number, number]> = [
    ["receive", "Pixel 9 Pro", "IMG_20261124_1832.jpg", 4_812_331, 12],
    ["send", "Studio PC", "Q4-report.pdf", 2_204_009, 95],
    ["receive", "Riya's Phone", "voice-note.m4a", 1_048_576, 240],
    ["send", "MacBook Air", "design-export.zip", 48_234_112, 1_500],
    ["receive", "Pixel 9 Pro", "IMG_20261120_0911.jpg", 3_992_004, 2_900],
    ["send", "Living Room TV", "holiday.mp4", 322_122_547, 5_400],
    ["receive", "Studio PC", "fonts.zip", 12_884_901, 8_700],
    ["receive", "Riya's Phone", "IMG_20261118_2044.jpg", 5_112_887, 26_000],
    ["send", "Pixel 9 Pro", "playlist.m3u", 4_096, 50_000],
    ["receive", "MacBook Air", "notes.md", 18_442, 90_000],
  ];
  return rows.map(([direction, peerAlias, fileName, bytes, secondsAgo], i) => ({
    id: `hist-${i + 1}`,
    direction,
    peerAlias,
    fileName,
    bytes,
    status: "completed",
    timestamp: now - secondsAgo * 1000,
  }));
}

function qrPayload(): string {
  const json = JSON.stringify({
    v: 1,
    ssid: "Fling-SwiftFalcon",
    password: "sunset-otter-42",
    host: "192.168.43.1",
    port: 53317,
    fingerprint: "a1".repeat(32),
    token: "5f0c2a4d8b1e7f90a3c6d2e8b4f1a7c9",
    expiresUnix: Math.floor(Date.now() / 1000) + 600,
  });
  // The real payload is base64url(json) + "." + tag; visual only in the mock.
  const body = btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return `fling://connect/${body}.3fa9c2d1e4b7a806`;
}

function emptyConnection(): ConnectionState {
  return {
    stage: "idle",
    ssid: "",
    password: "",
    qrPayload: "",
    peers: 0,
    timeLeftSecs: 0,
  };
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function hash(text: string): number {
  let value = 0;
  for (let i = 0; i < text.length; i += 1) {
    value = (value * 31 + text.charCodeAt(i)) >>> 0;
  }
  return value;
}

/** In-memory bridge used by `vite dev` and the test suite. */
export class MockBridge implements FlingBridge {
  private devices: Device[] = [];
  private transfers: Transfer[] = [];
  private historyEntries: HistoryEntry[] = seedHistory();
  private settings: Settings = { ...SETTINGS };
  private connection: ConnectionState = emptyConnection();
  private incoming: IncomingRequest | null = null;
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private intervals = new Set<ReturnType<typeof setInterval>>();
  private ticker: ReturnType<typeof setInterval> | null = null;
  private disposed = false;
  private readonly options: Required<MockOptions>;

  private deviceListeners = new Set<(devices: Device[]) => void>();
  private transferListeners = new Set<(transfers: Transfer[]) => void>();
  private connectionListeners = new Set<(state: ConnectionState) => void>();
  private incomingListeners = new Set<(request: IncomingRequest) => void>();
  private historyListeners = new Set<(entries: HistoryEntry[]) => void>();

  constructor(options: MockOptions = {}) {
    this.options = {
      instant: options.instant ?? false,
      demo: options.demo ?? false,
    };
  }

  private later(fn: () => void, ms: number): void {
    if (this.options.instant || this.disposed) return;
    const handle = setTimeout(() => {
      this.timers.delete(handle);
      fn();
    }, ms);
    this.timers.add(handle);
  }

  private every(fn: () => void, ms: number): void {
    if (this.options.instant || this.disposed) return;
    const handle = setInterval(fn, ms);
    this.intervals.add(handle);
  }

  async discover(): Promise<Device[]> {
    if (this.options.instant) {
      this.devices = [...DEVICES];
      return this.devices;
    }
    if (this.options.demo) {
      this.later(() => this.publishDevices(DEVICES.slice(0, 2)), 350);
      this.later(() => this.publishDevices(DEVICES), 1_200);
      return this.devices;
    }
    this.publishDevices(DEVICES);
    return this.devices;
  }

  private publishDevices(devices: Device[]): void {
    this.devices = devices;
    this.deviceListeners.forEach((listener) => listener([...devices]));
  }

  onDevices(listener: (devices: Device[]) => void): () => void {
    this.deviceListeners.add(listener);
    if (this.devices.length > 0) listener([...this.devices]);
    return () => this.deviceListeners.delete(listener);
  }

  async startReceiving(): Promise<ConnectionState> {
    const waiting: ConnectionState = {
      stage: "waiting",
      ssid: "Fling-SwiftFalcon",
      password: "sunset-otter-42",
      qrPayload: qrPayload(),
      peers: 0,
      timeLeftSecs: 180,
    };
    if (this.options.instant) {
      this.setConnection(waiting);
      return waiting;
    }
    const starting: ConnectionState = {
      ...emptyConnection(),
      stage: "starting-hotspot",
    };
    this.setConnection(starting);
    await sleep(700);
    if (this.connection.stage !== "starting-hotspot" || this.disposed) {
      return this.connection;
    }
    this.setConnection(waiting);
    this.every(() => {
      if (this.connection.stage !== "waiting") return;
      const next = Math.max(0, this.connection.timeLeftSecs - 1);
      this.setConnection({ ...this.connection, timeLeftSecs: next });
      if (next === 0) {
        this.setConnection({
          ...this.connection,
          stage: "same-wifi",
          ssid: "",
          password: "",
          timeLeftSecs: 0,
          note: "No device joined in time. The QR still works on this Wi-Fi.",
        });
      }
    }, 1_000);
    if (this.options.demo) {
      this.later(() => {
        if (this.connection.stage !== "waiting") return;
        this.setConnection({
          ...this.connection,
          stage: "peer-joined",
          peers: 1,
          note: "Pixel 9 Pro connected",
        });
      }, 7_000);
    }
    return this.connection;
  }

  async stopReceiving(): Promise<void> {
    this.setConnection(emptyConnection());
  }

  onConnection(listener: (state: ConnectionState) => void): () => void {
    this.connectionListeners.add(listener);
    listener(this.connection);
    return () => this.connectionListeners.delete(listener);
  }

  private setConnection(state: ConnectionState): void {
    this.connection = state;
    this.connectionListeners.forEach((listener) => listener(state));
  }

  async pickFiles(): Promise<FileToSend[]> {
    // The browser cannot hand out absolute paths; give the preview realistic
    // metadata instead of pretending a picker opened.
    return [
      { name: "holiday-photo.jpg", size: 4_812_331, path: "/demo/holiday-photo.jpg" },
      { name: "Q4-report.pdf", size: 2_204_009, path: "/demo/Q4-report.pdf" },
    ];
  }

  async pickFolder(): Promise<string | null> {
    return "~/Pictures/Fling Sync";
  }

  async listRoots(): Promise<FsRoot[]> {
    return MOCK_ROOTS;
  }

  async listFiles(path: string): Promise<FsEntry[]> {
    return mockEntries(path);
  }

  async listMedia(tab: Exclude<PickerTab, "files">): Promise<FsEntry[]> {
    return mockMedia(tab);
  }

  async openPath(_path: string): Promise<boolean> {
    return true;
  }

  async checkNetworkState(): Promise<NetworkStatus> {
    return {
      wifiEnabled: true,
      locationEnabled: true,
      hotspotActive: false,
      prompted: false,
    };
  }

  fileUrl(_path: string): string | null {
    return null;
  }

  async send(deviceId: string, files: FileToSend[]): Promise<Transfer> {
    const peer = this.devices.find((d) => d.id === deviceId);
    if (!peer) throw new Error("device is no longer nearby");
    if (files.length === 0) throw new Error("choose at least one file");

    const transferFiles: TransferFile[] = files.map((file, index) => ({
      id: `file-${index + 1}`,
      name: file.name,
      size: file.size,
      transferred: 0,
      status: "queued",
    }));
    const transfer: Transfer = {
      id: `tx-${Date.now()}-${Math.random().toString(16).slice(2, 8)}`,
      direction: "send",
      peer,
      files: transferFiles,
      status: "active",
      bytesPerSecond: 0,
      startedAt: Date.now(),
    };
    this.transfers = [transfer, ...this.transfers];
    this.emitTransfers();

    if (this.options.instant) {
      this.completeTransfer(transfer.id);
      return this.findTransfer(transfer.id)!;
    }
    this.startTicker();
    return transfer;
  }

  private findTransfer(id: string): Transfer | undefined {
    return this.transfers.find((t) => t.id === id);
  }

  private startTicker(): void {
    if (this.ticker) return;
    this.ticker = setInterval(() => this.tick(), 250);
    this.intervals.add(this.ticker);
  }

  private tick(): void {
    let changed = false;
    const now = Date.now();
    this.transfers = this.transfers.map((transfer) => {
      if (transfer.status !== "active") return transfer;
      const bytes = transfer.files.reduce((sum, f) => sum + f.size, 0);
      const done = transfer.files.reduce((sum, f) => sum + f.transferred, 0);
      if (done >= bytes) return transfer;

      // ~48 MB/s aggregate, distributed across queued files.
      const step = 12 * 1024 * 1024;
      let budget = step;
      const files = transfer.files.map((file) => {
        if (budget <= 0) return file;
        if (file.status === "done" || file.status === "cancelled") return file;
        const remaining = file.size - file.transferred;
        if (remaining <= 0) return { ...file, status: "done" as const, transferred: file.size };
        const take = Math.min(remaining, budget);
        budget -= take;
        const transferred = file.transferred + take;
        return {
          ...file,
          transferred,
          status: (transferred >= file.size ? "done" : "active") as TransferFile["status"],
        };
      });
      const moved = files.reduce((sum, f) => sum + f.transferred, 0);
      const seconds = Math.max(0.25, (now - transfer.startedAt) / 1000);
      const next: Transfer = {
        ...transfer,
        files,
        bytesPerSecond: Math.round(moved / seconds),
      };
      if (files.every((f) => f.status === "done")) {
        next.status = "done";
        next.finishedAt = now;
        this.recordHistory(next);
      }
      changed = true;
      return next;
    });
    if (changed) this.emitTransfers();
    if (this.transfers.every((t) => t.status !== "active")) {
      if (this.ticker) {
        clearInterval(this.ticker);
        this.intervals.delete(this.ticker);
        this.ticker = null;
      }
    }
  }

  private completeTransfer(id: string): void {
    this.transfers = this.transfers.map((transfer) => {
      if (transfer.id !== id) return transfer;
      const done: Transfer = {
        ...transfer,
        files: transfer.files.map((file) => ({
          ...file,
          transferred: file.size,
          status: "done",
        })),
        status: "done",
        finishedAt: Date.now(),
        bytesPerSecond: transfer.files.reduce((sum, f) => sum + f.size, 0),
      };
      this.recordHistory(done);
      return done;
    });
    this.emitTransfers();
  }

  private recordHistory(transfer: Transfer): void {
    if (!this.settings.historyEnabled) return;
    const entries: HistoryEntry[] = transfer.files.map((file, index) => ({
      id: `${transfer.id}-${index}`,
      direction: transfer.direction,
      peerAlias: transfer.peer.alias,
      fileName: file.name,
      bytes: file.size,
      status: transfer.status === "cancelled" ? "cancelled" : "completed",
      timestamp: Date.now(),
    }));
    this.historyEntries = [...entries, ...this.historyEntries].slice(0, this.settings.historyLimit);
    this.historyListeners.forEach((listener) => listener([...this.historyEntries]));
  }

  async pauseTransfer(id: string): Promise<void> {
    this.mutateTransfer(id, (transfer) =>
      transfer.status === "active" ? { ...transfer, status: "paused" } : transfer,
    );
  }

  async resumeTransfer(id: string): Promise<void> {
    this.mutateTransfer(id, (transfer) =>
      transfer.status === "paused" ? { ...transfer, status: "active" } : transfer,
    );
  }

  async cancelTransfer(id: string): Promise<void> {
    this.mutateTransfer(id, (transfer) => {
      if (transfer.status === "done" || transfer.status === "cancelled") return transfer;
      const cancelled = {
        ...transfer,
        status: "cancelled" as const,
        finishedAt: Date.now(),
        files: transfer.files.map((file) =>
          file.status === "done"
            ? file
            : { ...file, status: "cancelled" as const },
        ),
      };
      this.recordHistory(cancelled);
      return cancelled;
    });
  }

  private mutateTransfer(id: string, update: (transfer: Transfer) => Transfer): void {
    this.transfers = this.transfers.map((transfer) =>
      transfer.id === id ? update(transfer) : transfer,
    );
    this.emitTransfers();
  }

  onTransfers(listener: (transfers: Transfer[]) => void): () => void {
    this.transferListeners.add(listener);
    listener([...this.transfers]);
    return () => this.transferListeners.delete(listener);
  }

  private emitTransfers(): void {
    const snapshot = [...this.transfers];
    this.transferListeners.forEach((listener) => listener(snapshot));
  }

  async respondToRequest(id: string, accept: boolean): Promise<void> {
    if (!this.incoming || this.incoming.id !== id) return;
    const request = this.incoming;
    this.incoming = null;
    if (!accept) return;
    const transfer: Transfer = {
      id: `tx-in-${Date.now()}`,
      direction: "receive",
      peer: request.peer,
      files: request.files.map((file, index) => ({
        id: `in-${index + 1}`,
        name: file.name,
        size: file.size,
        transferred: 0,
        status: "queued",
      })),
      status: "active",
      bytesPerSecond: 0,
      startedAt: Date.now(),
    };
    this.transfers = [transfer, ...this.transfers];
    this.emitTransfers();
    if (this.options.instant) {
      this.completeTransfer(transfer.id);
    } else {
      this.startTicker();
    }
  }

  onIncoming(listener: (request: IncomingRequest) => void): () => void {
    this.incomingListeners.add(listener);
    if (this.incoming) listener(this.incoming);
    return () => this.incomingListeners.delete(listener);
  }

  /** Demo-only: make a device ask to send files. */
  simulateIncoming(): void {
    this.incoming = {
      id: `req-${Date.now()}`,
      peer: DEVICES[0]!,
      files: [
        { id: "mock-file-1", name: "IMG_20261125_1204.jpg", size: 4_812_331 },
        { id: "mock-file-2", name: "IMG_20261125_1205.jpg", size: 5_112_887 },
      ],
      expiresAt: Date.now() + 45_000,
    };
    const request = this.incoming;
    this.incomingListeners.forEach((listener) => listener(request));
  }

  async history(): Promise<HistoryEntry[]> {
    return [...this.historyEntries];
  }

  async clearHistory(): Promise<void> {
    this.historyEntries = [];
    this.historyListeners.forEach((listener) => listener([]));
  }

  onHistory(listener: (entries: HistoryEntry[]) => void): () => void {
    this.historyListeners.add(listener);
    listener([...this.historyEntries]);
    return () => this.historyListeners.delete(listener);
  }

  async getSettings(): Promise<Settings> {
    return { ...this.settings };
  }

  async saveSettings(settings: Settings): Promise<Settings> {
    const alias = settings.alias.trim();
    if (alias.length < 1 || alias.length > 32) {
      throw new Error("Device name must be 1–32 characters");
    }
    if (settings.historyLimit < 1 || settings.historyLimit > 10_000) {
      throw new Error("History limit must be between 1 and 10,000");
    }
    this.settings = { ...settings, alias };
    return { ...this.settings };
  }

  async planSync(
    _peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<SyncPlan> {
    const seed = hash(folder);
    const filesToSend = 12 + (seed % 84);
    const conflicts = seed % 6;
    const unchanged = 8 + (seed % 20);
    const bytesToSend = filesToSend * (1_500_000 + (seed % 9_000_000));
    const blocked = metered && this.settings.meteredPolicy !== "always";
    return {
      folder,
      status: blocked ? "blocked" : "pending",
      filesToSend,
      bytesToSend,
      unchanged,
      conflicts: policy === "skip" ? conflicts : 0,
      blockedReason: blocked
        ? "This network looks metered. Allow sync in Settings to continue."
        : undefined,
    };
  }

  async startSync(
    _peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ): Promise<Transfer> {
    const plan = await this.planSync(_peerId, folder, policy, metered);
    if (plan.status === "blocked") {
      throw new Error(plan.blockedReason ?? "sync is blocked");
    }
    const host: Device = {
      id: "sync-target",
      alias: "Fling Sync",
      type: "desktop",
      fingerprint: "f6".repeat(32),
      address: "local",
      port: 0,
      fast: true,
    };
    const files: FileToSend[] = Array.from({ length: Math.min(plan.filesToSend, 6) }, (_, i) => ({
      name: `${folder.replace(/\/+$/, "").split("/").pop() || "folder"}-${i + 1}.bak`,
      size: Math.round(plan.bytesToSend / Math.min(plan.filesToSend, 6)),
    }));
    return this.send(host.id, files).catch(() => {
      // The fake sync target is not in the discovery list; make the transfer
      // directly instead of failing on peer lookup.
      return this.startSyntheticSend(host, files);
    });
  }

  private startSyntheticSend(peer: Device, files: FileToSend[]): Transfer {
    const transfer: Transfer = {
      id: `sync-${Date.now()}`,
      direction: "send",
      peer,
      files: files.map((file, index) => ({
        id: `sync-file-${index}`,
        name: file.name,
        size: file.size,
        transferred: this.options.instant ? file.size : 0,
        status: this.options.instant ? "done" : "active",
      })),
      status: this.options.instant ? "done" : "active",
      bytesPerSecond: 0,
      startedAt: Date.now(),
    };
    this.transfers = [transfer, ...this.transfers];
    this.emitTransfers();
    if (this.options.instant) {
      this.recordHistory(transfer);
    } else {
      this.startTicker();
    }
    return transfer;
  }

  dispose(): void {
    this.disposed = true;
    this.timers.forEach(clearTimeout);
    this.intervals.forEach(clearInterval);
    this.timers.clear();
    this.intervals.clear();
    this.ticker = null;
    this.deviceListeners.clear();
    this.transferListeners.clear();
    this.connectionListeners.clear();
    this.incomingListeners.clear();
    this.historyListeners.clear();
  }
}

export { DEVICES as mockDevices, SETTINGS as defaultSettings };
