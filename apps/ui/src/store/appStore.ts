import { create } from "zustand";
import type {
  DiscoveryDiagnostic,
  FlingBridge,
  FileToSend,
  ScanOutcome,
} from "../bridge";
import { createBridge } from "../bridge";
import type { FsEntry, PickerTab } from "../files/types";
import { toggleSelection as toggleEntryIn } from "../files/browser";
import type {
  ConflictPolicy,
  ConnectionState,
  Device,
  HistoryEntry,
  IncomingRequest,
  Route,
  Settings,
  SyncPlan,
  Toast,
  Transfer,
} from "../types";

export interface AppState {
  ready: boolean;
  route: Route;
  devices: Device[];
  transfers: Transfer[];
  history: HistoryEntry[];
  settings: Settings | null;
  connection: ConnectionState;
  incoming: IncomingRequest | null;
  toasts: Toast[];
  syncPlan: SyncPlan | null;
  syncBusy: boolean;
  syncError: string | null;
  selection: FsEntry[];
  pickerOpen: boolean;
  pickerTab: PickerTab;

  init: () => Promise<void>;
  dispose: () => void;
  navigate: (route: Route) => void;
  refreshDevices: () => Promise<void>;
  startReceiving: (hotspot?: boolean) => Promise<void>;
  stopReceiving: () => Promise<void>;
  joinHotspot: (ssid: string, password: string) => Promise<void>;
  leaveHotspot: () => Promise<void>;
  /** Ensure Wi-Fi/location are usable, opening Android Settings when needed. */
  checkNetwork: (mode: "send" | "receive") => Promise<boolean>;
  pickFiles: () => Promise<FileToSend[]>;
  scanQr: () => Promise<ScanOutcome>;
  cancelQr: () => Promise<void>;
  connectQr: (content: string) => Promise<Device | null>;
  diagnostics: DiscoveryDiagnostic | null;
  loadDiagnostics: () => Promise<void>;
  pickFolder: () => Promise<string | null>;
  openPicker: (tab?: PickerTab) => void;
  closePicker: () => void;
  setPickerTab: (tab: PickerTab) => void;
  toggleSelected: (entry: FsEntry) => void;
  replaceSelection: (entries: FsEntry[]) => void;
  clearSelection: () => void;
  fileUrl: (path: string) => string | null;
  listRoots: () => Promise<import("../files/types").FsRoot[]>;
  listFiles: (path: string) => Promise<FsEntry[]>;
  listMedia: (tab: Exclude<PickerTab, "files">) => Promise<FsEntry[]>;
  openPath: (path: string) => Promise<boolean>;
  sendTo: (
    deviceId: string,
    files: FileToSend[],
    joinToken?: string,
  ) => Promise<boolean>;
  pauseTransfer: (id: string) => Promise<void>;
  resumeTransfer: (id: string) => Promise<void>;
  cancelTransfer: (id: string) => Promise<void>;
  respondToRequest: (accept: boolean) => Promise<void>;
  simulateIncoming: () => void;
  saveSettings: (settings: Settings) => Promise<boolean>;
  clearHistory: () => Promise<void>;
  planSync: (
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ) => Promise<void>;
  startSync: (
    peerId: string,
    folder: string,
    policy: ConflictPolicy,
    metered: boolean,
  ) => Promise<void>;
  toast: (message: string, tone?: Toast["tone"]) => void;
  dismissToast: (id: string) => void;
}

const idleConnection: ConnectionState = {
  stage: "idle",
  ssid: "",
  password: "",
  qrPayload: "",
  peers: 0,
  timeLeftSecs: 0,
};

let toastCounter = 0;

const ROUTES: Route[] = [
  "home",
  "send",
  "receive",
  "transfers",
  "history",
  "files",
  "sync",
  "settings",
];

export function routeFromHash(): Route {
  if (typeof window === "undefined") return "home";
  const candidate = window.location.hash.replace(/^#\/?/, "");
  return ROUTES.includes(candidate as Route) ? (candidate as Route) : "home";
}

export function createAppStore(bridge: FlingBridge) {
  let initialized = false;
  const unsubscribers: Array<() => void> = [];

  return create<AppState>()((set, get) => ({
    ready: false,
    route: routeFromHash(),
    devices: [],
    transfers: [],
    history: [],
    settings: null,
    connection: idleConnection,
    incoming: null,
    toasts: [],
    syncPlan: null,
    syncBusy: false,
    syncError: null,
    selection: [],
    pickerOpen: false,
    pickerTab: "files",

    init: async () => {
      if (initialized) return;
      initialized = true;
      unsubscribers.push(
        bridge.onDevices((devices) => set({ devices })),
        bridge.onTransfers((transfers) => set({ transfers })),
        bridge.onHistory((history) => set({ history })),
        bridge.onConnection((connection) => set({ connection })),
        bridge.onIncoming((incoming) => set({ incoming })),
      );
      try {
        const [devices, history, settings] = await Promise.all([
          bridge.discover(),
          bridge.history(),
          bridge.getSettings(),
        ]);
        set({
          ready: true,
          devices: get().devices.length > 0 ? get().devices : devices,
          history,
          settings,
        });
      } catch (error) {
        set({ ready: true });
        get().toast(errorMessage(error, "Could not start Fling"), "danger");
      }
    },

    dispose: () => {
      unsubscribers.forEach((fn) => fn());
      unsubscribers.length = 0;
      // Keep the bridge alive: React StrictMode mounts effects twice in
      // development, and disposing discovery timers would leave the app with
      // zero devices forever. Re-init re-subscribes to the same bridge.
      initialized = false;
    },

    navigate: (route) => {
      if (typeof window !== "undefined") {
        window.history.replaceState(null, "", `#${route}`);
      }
      set({ route, pickerOpen: false });
    },

    refreshDevices: async () => {
      try {
        const devices = await bridge.discover();
        set({ devices });
      } catch (error) {
        get().toast(errorMessage(error, "Discovery failed"), "danger");
      }
    },

    startReceiving: async (hotspot = true) => {
      try {
        const connection = await bridge.startReceiving(hotspot);
        set({ connection });
      } catch (error) {
        get().toast(errorMessage(error, "Could not start receiving"), "danger");
      }
    },

    stopReceiving: async () => {
      await bridge.stopReceiving();
      set({ connection: idleConnection });
    },

    joinHotspot: async (ssid, password) => {
      if (!bridge.joinHotspot) {
        throw new Error("Joining a hotspot is only available in the Android app");
      }
      await bridge.joinHotspot(ssid, password);
    },

    leaveHotspot: async () => {
      await bridge.leaveHotspot?.();
    },

    checkNetwork: async (mode) => {
      try {
        const status = await bridge.checkNetworkState?.(mode, true);
        return status?.prompted ?? false;
      } catch (error) {
        // A settings check must never block sending or receiving.
        console.warn("[fling] network state check failed", error);
        return false;
      }
    },

    pickFiles: async () => {
      try {
        return await bridge.pickFiles();
      } catch (error) {
        get().toast(errorMessage(error, "Could not open the file picker"), "danger");
        return [];
      }
    },

    scanQr: async () => {
      if (!bridge.scanQr) {
        return { kind: "unavailable" };
      }
      try {
        return await bridge.scanQr();
      } catch (error) {
        return {
          kind: "error",
          message: errorMessage(error, "Could not open the camera"),
        };
      }
    },

    cancelQr: async () => {
      await bridge.cancelQr?.();
    },

    diagnostics: null,
    loadDiagnostics: async () => {
      if (!bridge.discoveryDiagnostics) return;
      try {
        set({ diagnostics: await bridge.discoveryDiagnostics() });
      } catch (error) {
        set({
          diagnostics: {
            available: false,
            error: errorMessage(error, "Could not read discovery diagnostics"),
          },
        });
      }
    },

    connectQr: async (content: string) => {
      if (!bridge.connectQr) {
        get().toast("QR connecting is only available on Android", "danger");
        return null;
      }
      // Connection failures are thrown so the scanner can render its retry
      // state; a toast alone leaves the user staring at a dead camera frame.
      const device = await bridge.connectQr(content);
      set((state) => ({
        devices: state.devices.some((item) => item.id === device.id)
          ? state.devices.map((item) => (item.id === device.id ? device : item))
          : [...state.devices, device],
      }));
      get().toast(`Connected to ${device.alias}`, "success");
      return device;
    },

    pickFolder: async () => {
      try {
        return await bridge.pickFolder();
      } catch (error) {
        get().toast(errorMessage(error, "Could not open the folder picker"), "danger");
        return null;
      }
    },

    openPicker: (tab = "files") => set({ pickerOpen: true, pickerTab: tab }),
    closePicker: () => set({ pickerOpen: false }),
    setPickerTab: (pickerTab) => set({ pickerTab }),
    toggleSelected: (entry) =>
      set((state) => ({ selection: toggleEntryIn(state.selection, entry) })),
    replaceSelection: (selection) => set({ selection }),
    clearSelection: () => set({ selection: [] }),
    fileUrl: (path) => bridge.fileUrl(path),
    listRoots: () => bridge.listRoots(),
    listFiles: (path) => bridge.listFiles(path),
    listMedia: (tab) => bridge.listMedia(tab),
    openPath: (path) => bridge.openPath(path),

    sendTo: async (deviceId, files, joinToken) => {
      try {
        await bridge.send(deviceId, files, joinToken);
        set({ route: "transfers" });
        return true;
      } catch (error) {
        get().toast(errorMessage(error, "Transfer could not start"), "danger");
        return false;
      }
    },

    pauseTransfer: async (id) => {
      await bridge.pauseTransfer(id);
    },

    resumeTransfer: async (id) => {
      await bridge.resumeTransfer(id);
    },

    cancelTransfer: async (id) => {
      await bridge.cancelTransfer(id);
      get().toast("Transfer cancelled", "info");
    },

    respondToRequest: async (accept) => {
      const request = get().incoming;
      if (!request) return;
      await bridge.respondToRequest(request.id, accept);
      set({ incoming: null });
      if (accept) {
        set({ route: "transfers" });
        get().toast(`Receiving from ${request.peer.alias}`, "info");
      } else {
        get().toast("Request declined", "info");
      }
    },

    simulateIncoming: () => {
      bridge.simulateIncoming?.();
    },

    saveSettings: async (settings) => {
      try {
        const saved = await bridge.saveSettings(settings);
        set({ settings: saved });
        get().toast("Settings saved", "success");
        return true;
      } catch (error) {
        get().toast(errorMessage(error, "Could not save settings"), "danger");
        return false;
      }
    },

    clearHistory: async () => {
      await bridge.clearHistory();
      get().toast("History cleared", "info");
    },

    planSync: async (peerId, folder, policy, metered) => {
      set({ syncBusy: true, syncError: null });
      try {
        const plan = await bridge.planSync(peerId, folder, policy, metered);
        set({ syncPlan: plan });
      } catch (error) {
        set({ syncPlan: null, syncError: errorMessage(error, "Could not scan folder") });
      } finally {
        set({ syncBusy: false });
      }
    },

    startSync: async (peerId, folder, policy, metered) => {
      set({ syncBusy: true, syncError: null });
      try {
        await bridge.startSync(peerId, folder, policy, metered);
        set({ route: "transfers" });
      } catch (error) {
        set({ syncError: errorMessage(error, "Sync could not start") });
      } finally {
        set({ syncBusy: false });
      }
    },

    toast: (message, tone = "info") => {
      toastCounter += 1;
      const toast: Toast = { id: `toast-${toastCounter}`, message, tone };
      set((state) => ({ toasts: [...state.toasts, toast] }));
      if (typeof setTimeout === "function") {
        setTimeout(() => get().dismissToast(toast.id), 4_000);
      }
    },

    dismissToast: (id) =>
      set((state) => ({ toasts: state.toasts.filter((t) => t.id !== id) })),
  }));
}

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === "string" && error) return error;
  return fallback;
}

/**
 * The running app's store. Tests build their own with `createAppStore` so
 * timers and listeners never leak between cases.
 */
export const appBridge = createBridge();
export const useAppStore = createAppStore(appBridge);
