import { useEffect, useRef } from "react";
import { Nav } from "./components/Nav";
import { IncomingRequest } from "./components/IncomingRequest";
import { Toasts } from "./components/Toasts";
import { DropZone } from "./components/DropZone";
import { routeFromHash, useAppStore } from "./store/appStore";
import type { Transfer } from "./types";
import { haptic } from "./files/browser";
import { HomeScreen } from "./screens/HomeScreen";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { TransfersScreen } from "./screens/TransfersScreen";
import { HistoryScreen } from "./screens/HistoryScreen";
import { SyncScreen } from "./screens/SyncScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import {
  FileExplorerScreen,
  FilePickerOverlay,
  SelectionTray,
} from "./files/FileExplorer";

function useTheme(): void {
  const theme = useAppStore((state) => state.settings?.theme ?? "dark");
  useEffect(() => {
    const media = window.matchMedia?.("(prefers-color-scheme: light)");
    const apply = () => {
      const preview =
        typeof window !== "undefined"
          ? new URLSearchParams(window.location.search).get("theme")
          : null;
      const resolved =
        preview === "light" || preview === "dark"
          ? preview
          : theme === "system"
            ? media?.matches
              ? "light"
              : "dark"
            : theme;
      document.documentElement.dataset.theme = resolved;
    };
    apply();
    media?.addEventListener?.("change", apply);
    return () => media?.removeEventListener?.("change", apply);
  }, [theme]);
}

interface WakeLockSentinelLike {
  release: () => Promise<void>;
  addEventListener?: (type: "release", listener: () => void) => void;
}

/**
 * Xender-style transfer feedback: a short vibration on success, a triple
 * pattern on failure, and a screen wake lock for as long as a transfer runs.
 */
function useTransferFeedback(): void {
  const transfers = useAppStore((state) => state.transfers);
  const previous = useRef<Map<string, Transfer["status"]>>(new Map());

  useEffect(() => {
    const seen = previous.current;
    for (const transfer of transfers) {
      const before = seen.get(transfer.id);
      // Only react to a transition observed in this session; transfers loaded
      // already finished must not vibrate on startup.
      if (before && before !== transfer.status) {
        if (transfer.status === "done") {
          haptic(50);
        } else if (transfer.status === "failed") {
          haptic([100, 50, 100]);
        }
      }
      seen.set(transfer.id, transfer.status);
    }
  }, [transfers]);

  const busy = transfers.some(
    (transfer) =>
      transfer.status === "active" ||
      transfer.status === "waiting" ||
      transfer.status === "preparing",
  );

  useEffect(() => {
    if (!busy || typeof navigator === "undefined") return;
    const wakeLock = (
      navigator as Navigator & {
        wakeLock?: {
          request: (type: "screen") => Promise<WakeLockSentinelLike>;
        };
      }
    ).wakeLock;
    if (!wakeLock) return;

    let disposed = false;
    let sentinel: WakeLockSentinelLike | null = null;

    const acquire = async () => {
      if (disposed || document.visibilityState !== "visible") return;
      try {
        sentinel = await wakeLock.request("screen");
        sentinel.addEventListener?.("release", () => {
          sentinel = null;
        });
      } catch {
        // The system may refuse the lock; the transfer keeps running.
      }
    };

    void acquire();
    // Android releases the lock when the app is backgrounded, so take it back
    // as soon as the transfer screen is visible again.
    const onVisibility = () => {
      if (document.visibilityState === "visible" && !sentinel) void acquire();
    };
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      disposed = true;
      document.removeEventListener("visibilitychange", onVisibility);
      void sentinel?.release().catch(() => undefined);
    };
  }, [busy]);
}

function useShortcuts(): void {
  const navigate = useAppStore((state) => state.navigate);
  const openPicker = useAppStore((state) => state.openPicker);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.tagName === "SELECT" ||
        target?.isContentEditable;
      if (event.key === "Escape") {
        useAppStore.getState().closePicker();
        return;
      }
      if (!(event.metaKey || event.ctrlKey)) return;
      if (event.key === "k") {
        event.preventDefault();
        openPicker("files");
        return;
      }
      if (event.key === "f" && !typing) {
        event.preventDefault();
        const search = document.querySelector<HTMLInputElement>(
          'input[aria-label="Search files"], input[aria-label="Search devices"]',
        );
        search?.focus();
        return;
      }
      const routes = ["home", "send", "transfers", "settings"] as const;
      const index = Number(event.key) - 1;
      const destination =
        index >= 0 && index < routes.length ? routes[index] : undefined;
      if (destination) {
        event.preventDefault();
        navigate(destination);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, openPicker]);
}

export default function App() {
  const route = useAppStore((state) => state.route);
  const ready = useAppStore((state) => state.ready);
  const init = useAppStore((state) => state.init);
  const dispose = useAppStore((state) => state.dispose);
  const pickerOpen = useAppStore((state) => state.pickerOpen);

  useTheme();
  useShortcuts();
  useTransferFeedback();

  useEffect(() => {
    void init();
    return () => dispose();
  }, [init, dispose]);

  useEffect(() => {
    const onHashChange = () => {
      useAppStore.getState().navigate(routeFromHash());
    };
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  return (
    <div className="min-h-dvh">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-70 focus:rounded-lg focus:bg-primary focus:px-3 focus:py-2 focus:text-[#00131d]"
      >
        Skip to content
      </a>
      <Nav />
      <div className="tab:pl-20 desk:pl-64">
        <main
          id="main"
          className="mx-auto w-full max-w-4xl px-4 pt-6 pb-28 sm:px-6 tab:pt-8 tab:pb-14 desk:max-w-[1400px] desk:px-8 desk:pt-10"
        >
          {!ready ? (
            <div className="flex min-h-[60vh] items-center justify-center gap-3 text-sm text-muted">
              <span className="size-4 animate-spin rounded-full border-2 border-primary border-t-transparent" />
              Starting Fling…
            </div>
          ) : (
            <div key={route} className="rise">
              {route === "home" && <HomeScreen />}
              {route === "send" && <SendScreen />}
              {route === "receive" && <ReceiveScreen />}
              {route === "transfers" && <TransfersScreen />}
              {route === "history" && <HistoryScreen />}
              {route === "files" && <FileExplorerScreen />}
              {route === "sync" && <SyncScreen />}
              {route === "settings" && <SettingsScreen />}
            </div>
          )}
        </main>
      </div>
      <FilePickerOverlay />
      {!pickerOpen ? <SelectionTray /> : null}
      <DropZone />
      <IncomingRequest />
      <Toasts />
    </div>
  );
}
