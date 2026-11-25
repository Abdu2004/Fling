import { useAppStore } from "../store/appStore";
import type { Route } from "../types";
import { cx } from "./ui";
import {
  HistoryIcon,
  HomeIcon,
  ReceiveIcon,
  SendIcon,
  SettingsIcon,
  SyncIcon,
  TransferIcon,
} from "./Icons";

const items: Array<{ route: Route; label: string; icon: typeof HomeIcon }> = [
  { route: "home", label: "Home", icon: HomeIcon },
  { route: "send", label: "Send", icon: SendIcon },
  { route: "receive", label: "Receive", icon: ReceiveIcon },
  { route: "transfers", label: "Transfers", icon: TransferIcon },
  { route: "history", label: "History", icon: HistoryIcon },
  { route: "sync", label: "Sync", icon: SyncIcon },
  { route: "settings", label: "Settings", icon: SettingsIcon },
];

export function Nav() {
  const route = useAppStore((state) => state.route);
  const navigate = useAppStore((state) => state.navigate);
  const activeTransfers = useAppStore(
    (state) =>
      state.transfers.filter(
        (t) => t.status === "active" || t.status === "paused" || t.status === "waiting",
      ).length,
  );

  return (
    <>
      <aside className="fixed inset-y-0 left-0 z-30 hidden w-64 flex-col border-r border-line bg-surface/60 px-4 py-6 backdrop-blur lg:flex">
        <button
          type="button"
          onClick={() => navigate("home")}
          className="mb-8 flex items-center gap-3 rounded-2xl px-2 text-left"
          aria-label="Fling home"
        >
          <img src="/icon.png" alt="" className="size-10 rounded-xl" />
          <span>
            <span className="block text-lg font-semibold tracking-tight">Fling</span>
            <span className="block text-[11px] uppercase tracking-[0.16em] text-muted">
              Local transfer
            </span>
          </span>
        </button>
        <nav className="flex flex-col gap-1" aria-label="Main">
          {items.map(({ route: target, label, icon: Icon }) => (
            <button
              key={target}
              type="button"
              onClick={() => navigate(target)}
              aria-current={route === target ? "page" : undefined}
              className={cx(
                "flex h-11 items-center gap-3 rounded-xl px-3 text-sm font-medium transition-colors",
                route === target
                  ? "bg-primary/10 text-primary"
                  : "text-muted hover:bg-surface-2 hover:text-text",
              )}
            >
              <Icon size={19} />
              <span className="flex-1 text-left">{label}</span>
              {target === "transfers" && activeTransfers > 0 ? (
                <span className="rounded-full bg-primary px-1.5 text-[10px] font-bold text-[#00131d]">
                  {activeTransfers}
                </span>
              ) : null}
            </button>
          ))}
        </nav>
        <p className="mt-auto px-2 text-[11px] leading-relaxed text-muted/70">
          Offline by design. No accounts, no cloud, no tracking.
        </p>
      </aside>

      <nav
        className="fixed inset-x-0 bottom-0 z-30 border-t border-line bg-surface/90 px-2 pt-1.5 pb-[max(0.5rem,env(safe-area-inset-bottom))] backdrop-blur lg:hidden"
        aria-label="Main"
      >
        <div className="mx-auto flex max-w-lg items-stretch justify-between">
          {items.slice(0, 5).map(({ route: target, label, icon: Icon }) => (
            <button
              key={target}
              type="button"
              onClick={() => navigate(target)}
              aria-current={route === target ? "page" : undefined}
              className={cx(
                "relative flex flex-1 flex-col items-center gap-0.5 rounded-xl py-1.5 text-[10px] font-medium transition-colors",
                route === target ? "text-primary" : "text-muted",
              )}
            >
              <span className="relative">
                <Icon size={21} />
                {target === "transfers" && activeTransfers > 0 ? (
                  <span className="absolute -top-1 -right-2 grid size-4 place-items-center rounded-full bg-primary text-[9px] font-bold text-[#00131d]">
                    {activeTransfers}
                  </span>
                ) : null}
              </span>
              {label}
            </button>
          ))}
        </div>
      </nav>
    </>
  );
}
