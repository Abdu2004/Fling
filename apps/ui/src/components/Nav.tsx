import { useAppStore } from "../store/appStore";
import type { Route } from "../types";
import { cx } from "./ui";
import {
  FileIcon,
  HistoryIcon,
  HomeIcon,
  ReceiveIcon,
  SendIcon,
  SettingsIcon,
  SyncIcon,
  TransferIcon,
} from "./Icons";

type Item = { route: Route; label: string; icon: typeof HomeIcon };

/** The four destinations that fit a phone bottom bar. */
const phoneItems: Item[] = [
  { route: "home", label: "Nearby", icon: HomeIcon },
  { route: "send", label: "Send", icon: SendIcon },
  { route: "transfers", label: "Transfers", icon: TransferIcon },
  { route: "settings", label: "Settings", icon: SettingsIcon },
];

const allItems: Item[] = [
  { route: "home", label: "Nearby", icon: HomeIcon },
  { route: "send", label: "Send", icon: SendIcon },
  { route: "receive", label: "Receive", icon: ReceiveIcon },
  { route: "files", label: "Files", icon: FileIcon },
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

  const badge = (target: Route) =>
    target === "transfers" && activeTransfers > 0 ? activeTransfers : 0;

  return (
    <>
      {/* Tablet rail and desktop sidebar share one column. */}
      <aside className="fixed inset-y-0 left-0 z-30 hidden w-20 flex-col border-r border-line bg-surface/60 px-2 py-5 backdrop-blur tab:flex desk:w-64 desk:px-4 desk:py-6">
        <button
          type="button"
          onClick={() => navigate("home")}
          className="mb-6 flex items-center justify-center gap-3 rounded-2xl text-left desk:mb-8 desk:justify-start desk:px-2"
          aria-label="Fling home"
        >
          <img src="/icon.png" alt="" className="size-10 rounded-xl" />
          <span className="hidden desk:block">
            <span className="block text-lg font-semibold tracking-tight">Fling</span>
            <span className="block text-[11px] tracking-[0.16em] text-muted uppercase">
              Local transfer
            </span>
          </span>
        </button>
        <nav className="flex flex-col gap-1" aria-label="Main">
          {allItems.map(({ route: target, label, icon: Icon }) => (
            <button
              key={target}
              type="button"
              onClick={() => navigate(target)}
              aria-current={route === target ? "page" : undefined}
              aria-label={label}
              className={cx(
                "relative flex min-h-12 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[10px] font-medium transition-colors desk:h-11 desk:flex-row desk:justify-start desk:gap-3 desk:px-3 desk:text-sm",
                route === target
                  ? "bg-primary/10 text-primary"
                  : "text-muted hover:bg-surface-2 hover:text-text",
              )}
            >
              <Icon size={19} />
              <span className="desk:flex-1 desk:text-left">{label}</span>
              {badge(target) > 0 ? (
                <span className="absolute top-1 right-1 rounded-full bg-primary px-1.5 text-[10px] font-bold text-[#00131d] desk:static desk:top-auto desk:right-auto">
                  {badge(target)}
                </span>
              ) : null}
            </button>
          ))}
        </nav>
        <p className="mt-auto hidden px-2 text-[11px] leading-relaxed text-muted/70 desk:block">
          Offline by design. No accounts, no cloud, no tracking.
        </p>
      </aside>

      <nav
        className="fixed inset-x-0 bottom-0 z-40 border-t border-line bg-surface/95 px-2 pt-1.5 pb-[max(0.5rem,env(safe-area-inset-bottom))] backdrop-blur tab:hidden"
        aria-label="Main"
      >
        <div className="mx-auto flex max-w-lg items-stretch justify-between">
          {phoneItems.map(({ route: target, label, icon: Icon }) => (
            <button
              key={target}
              type="button"
              onClick={() => navigate(target)}
              aria-current={route === target ? "page" : undefined}
              className={cx(
                "relative flex min-h-12 flex-1 flex-col items-center justify-center gap-0.5 rounded-xl py-1 text-[10px] font-medium transition-colors",
                route === target ? "text-primary" : "text-muted",
              )}
            >
              <span className="relative">
                <Icon size={22} />
                {badge(target) > 0 ? (
                  <span className="absolute -top-1 -right-2 grid size-4 place-items-center rounded-full bg-primary text-[9px] font-bold text-[#00131d]">
                    {badge(target)}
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
