import { useEffect } from "react";
import { Nav } from "./components/Nav";
import { IncomingRequest } from "./components/IncomingRequest";
import { Toasts } from "./components/Toasts";
import { DropZone } from "./components/DropZone";
import { routeFromHash, useAppStore } from "./store/appStore";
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
