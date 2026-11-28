import { useMemo } from "react";
import type { ReactNode } from "react";
import { useAppStore } from "../store/appStore";
import { Badge, Card, Stat, cx } from "../components/ui";
import { DeviceAvatar } from "../components/DeviceAvatar";
import {
  ChevronRightIcon,
  FileIcon,
  HistoryIcon,
  ReceiveIcon,
  SendIcon,
  SyncIcon,
  WifiIcon,
} from "../components/Icons";
import { humanBytes, percent, timeAgo } from "../lib/format";

export function HomeScreen() {
  const navigate = useAppStore((state) => state.navigate);
  const alias = useAppStore((state) => state.settings?.alias ?? "This device");
  const devices = useAppStore((state) => state.devices);
  const history = useAppStore((state) => state.history);
  const transfers = useAppStore((state) => state.transfers);
  const connection = useAppStore((state) => state.connection);

  const active = useMemo(() => {
    const running = transfers.filter(
      (t) => t.status === "active" || t.status === "paused" || t.status === "waiting",
    );
    return running[0];
  }, [transfers]);

  const recent = history.slice(0, 3);
  const received = history
    .filter((h) => h.direction === "receive")
    .reduce((sum, h) => sum + h.bytes, 0);
  const sent = history
    .filter((h) => h.direction === "send")
    .reduce((sum, h) => sum + h.bytes, 0);

  const receiving =
    connection.stage === "waiting" ||
    connection.stage === "starting-hotspot" ||
    connection.stage === "peer-joined";

  return (
    <div className="space-y-7">
      <header className="flex items-start justify-between gap-4">
        <div>
          <p className="text-xs font-medium tracking-[0.18em] text-muted uppercase">
            {greeting()}
          </p>
          <h1 className="mt-1 text-3xl font-semibold tracking-tight">
            {alias.split(" ")[0]}, ready to <span className="gradient-text">fling</span>.
          </h1>
          <p className="mt-1.5 text-sm text-muted">
            Direct device-to-device transfer. Nothing goes to a server.
          </p>
        </div>
        <img
          src="/icon.png"
          alt="Fling"
          className="size-12 rounded-2xl border border-line lg:hidden"
        />
      </header>

      {active ? (
        <button
          type="button"
          onClick={() => navigate("transfers")}
          className="block w-full text-left"
        >
          <Card className="glow border-primary/25 p-4 transition-colors hover:border-primary/50">
            <div className="flex items-center gap-3">
              <DeviceAvatar device={active.peer} size="sm" showBadge={false} />
              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-2">
                  <p className="truncate text-sm font-medium">
                    {active.direction === "send" ? "Sending to" : "Receiving from"}{" "}
                    {active.peer.alias}
                  </p>
                  <span className="shrink-0 text-xs text-muted tabular-nums">
                    {Math.round(
                      percent(
                        active.files.reduce((s, f) => s + f.transferred, 0),
                        active.files.reduce((s, f) => s + f.size, 0),
                      ),
                    )}
                    %
                  </span>
                </div>
                <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-surface-2">
                  <div
                    className="h-full rounded-full bg-linear-to-r from-primary-strong to-accent"
                    style={{
                      width: `${percent(
                        active.files.reduce((s, f) => s + f.transferred, 0),
                        active.files.reduce((s, f) => s + f.size, 0),
                      )}%`,
                    }}
                  />
                </div>
              </div>
              <ChevronRightIcon size={18} className="shrink-0 text-muted" />
            </div>
          </Card>
        </button>
      ) : null}

      <div className="grid gap-3 sm:grid-cols-2">
        <ActionCard
          tone="primary"
          icon={<SendIcon size={26} />}
          title="Send"
          body="Pick files, choose a nearby device."
          onClick={() => navigate("send")}
        />
        <ActionCard
          tone="blue"
          icon={<ReceiveIcon size={26} />}
          title="Receive"
          body={receiving ? "Waiting for a device to join." : "Show a QR code to connect."}
          onClick={() => navigate("receive")}
          badge={receiving ? "Live" : undefined}
        />
      </div>

      <div className="grid grid-cols-2 gap-3">
        <button
          type="button"
          onClick={() => navigate("files")}
          className="flex min-h-14 items-center gap-2.5 rounded-2xl border border-line bg-surface/80 px-4 text-left text-sm font-medium transition-colors hover:border-primary/40"
        >
          <FileIcon size={19} className="text-primary" /> Files
        </button>
        <button
          type="button"
          onClick={() => navigate("sync")}
          className="flex min-h-14 items-center gap-2.5 rounded-2xl border border-line bg-surface/80 px-4 text-left text-sm font-medium transition-colors hover:border-primary/40"
        >
          <SyncIcon size={19} className="text-primary" /> Folder sync
        </button>
      </div>

      <section>
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-semibold tracking-wide">Nearby devices</h2>
          <button
            type="button"
            onClick={() => navigate("send")}
            className="flex items-center gap-1 text-xs font-medium text-primary"
          >
            See all <ChevronRightIcon size={14} />
          </button>
        </div>
        {devices.length === 0 ? (
          <Card className="flex items-center gap-3 p-4 text-sm text-muted">
            <span className="grid size-9 place-items-center rounded-xl bg-surface-2 text-primary">
              <WifiIcon size={18} />
            </span>
            Looking for devices on this network…
          </Card>
        ) : (
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
            {devices.slice(0, 3).map((device) => (
              <button
                key={device.id}
                type="button"
                onClick={() => navigate("send")}
                className="min-w-0 text-left"
              >
                <Card className="h-full p-4 transition-colors hover:border-primary/40">
                  <DeviceAvatar device={device} />
                  <p className="mt-3 truncate text-sm font-medium">{device.alias}</p>
                  <p className="truncate text-[11px] text-muted">
                    {device.model ?? device.address}
                  </p>
                  <div className="mt-2">
                    <Badge tone={device.fast ? "success" : "neutral"}>
                      {device.fast ? "Fast mode" : "Standard"}
                    </Badge>
                  </div>
                </Card>
              </button>
            ))}
          </div>
        )}
      </section>

      <section>
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-semibold tracking-wide">Recent</h2>
          <button
            type="button"
            onClick={() => navigate("history")}
            className="flex items-center gap-1 text-xs font-medium text-primary"
          >
            History <ChevronRightIcon size={14} />
          </button>
        </div>
        {recent.length === 0 ? (
          <Card className="flex items-center gap-3 p-4 text-sm text-muted">
            <HistoryIcon size={18} className="text-primary" />
            Transfers you send or receive will appear here.
          </Card>
        ) : (
          <Card className="divide-y divide-line/70">
            {recent.map((entry) => (
              <div key={entry.id} className="flex items-center gap-3 px-4 py-3">
                <span
                  className={cx(
                    "grid size-9 shrink-0 place-items-center rounded-xl",
                    entry.direction === "send"
                      ? "bg-primary/10 text-primary"
                      : "bg-accent/10 text-accent",
                  )}
                >
                  {entry.direction === "send" ? (
                    <SendIcon size={16} />
                  ) : (
                    <ReceiveIcon size={16} />
                  )}
                </span>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{entry.fileName}</p>
                  <p className="truncate text-[11px] text-muted">
                    {entry.peerAlias} · {timeAgo(entry.timestamp)}
                  </p>
                </div>
                <span className="shrink-0 text-xs text-muted tabular-nums">
                  {humanBytes(entry.bytes)}
                </span>
              </div>
            ))}
          </Card>
        )}
      </section>

      <div className="grid grid-cols-3 gap-2.5">
        <Stat label="Received" value={humanBytes(received)} />
        <Stat label="Sent" value={humanBytes(sent)} />
        <Stat label="Transfers" value={String(history.length)} />
      </div>

      <p className="flex items-center justify-center gap-1.5 pb-2 text-center text-[11px] text-muted/80">
        <WifiIcon size={13} /> Works without internet. No accounts. No tracking.
      </p>
    </div>
  );
}

function greeting(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

function ActionCard({
  icon,
  title,
  body,
  onClick,
  tone,
  badge,
}: {
  icon: ReactNode;
  title: string;
  body: string;
  onClick: () => void;
  tone: "primary" | "blue";
  badge?: string;
}) {
  return (
    <button type="button" onClick={onClick} className="group text-left">
      <Card className="relative h-full overflow-hidden p-5 transition-all group-hover:-translate-y-0.5 group-hover:border-primary/40">
        <div
          className={cx(
            "pointer-events-none absolute -top-10 -right-10 size-32 rounded-full blur-2xl",
            tone === "primary" ? "bg-primary/15" : "bg-accent/20",
          )}
        />
        <div className="flex items-start justify-between">
          <span
            className={cx(
              "grid size-12 place-items-center rounded-2xl",
              tone === "primary"
                ? "bg-primary/12 text-primary"
                : "bg-accent/12 text-accent",
            )}
          >
            {icon}
          </span>
          {badge ? <Badge tone="success">{badge}</Badge> : null}
        </div>
        <h2 className="mt-4 text-lg font-semibold">{title}</h2>
        <p className="mt-0.5 text-sm text-muted">{body}</p>
      </Card>
    </button>
  );
}
