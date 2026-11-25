import { useEffect } from "react";
import { Nav } from "./components/Nav";
import { IncomingRequest } from "./components/IncomingRequest";
import { Toasts } from "./components/Toasts";
import { useAppStore } from "./store/appStore";
import { HomeScreen } from "./screens/HomeScreen";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { TransfersScreen } from "./screens/TransfersScreen";
import { HistoryScreen } from "./screens/HistoryScreen";
import { SyncScreen } from "./screens/SyncScreen";
import { SettingsScreen } from "./screens/SettingsScreen";

function useTheme(): void {
  const theme = useAppStore((state) => state.settings?.theme ?? "dark");
  useEffect(() => {
    const media = window.matchMedia?.("(prefers-color-scheme: light)");
    const apply = () => {
      const resolved =
        theme === "system" ? (media?.matches ? "light" : "dark") : theme;
      document.documentElement.dataset.theme = resolved;
    };
    apply();
    media?.addEventListener?.("change", apply);
    return () => media?.removeEventListener?.("change", apply);
  }, [theme]);
}

export default function App() {
  const route = useAppStore((state) => state.route);
  const ready = useAppStore((state) => state.ready);
  const init = useAppStore((state) => state.init);
  const dispose = useAppStore((state) => state.dispose);

  useTheme();

  useEffect(() => {
    void init();
    return () => dispose();
  }, [init, dispose]);

  return (
    <div className="min-h-dvh">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-70 focus:rounded-lg focus:bg-primary focus:px-3 focus:py-2 focus:text-[#00131d]"
      >
        Skip to content
      </a>
      <Nav />
      <div className="lg:pl-64">
        <main
          id="main"
          className="mx-auto w-full max-w-4xl px-4 pt-6 pb-28 sm:px-6 lg:pt-10 lg:pb-14"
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
              {route === "sync" && <SyncScreen />}
              {route === "settings" && <SettingsScreen />}
            </div>
          )}
        </main>
      </div>
      <IncomingRequest />
      <Toasts />
    </div>
  );
}
