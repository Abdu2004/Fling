import { useMemo } from "react";
import { useAppStore } from "../store/appStore";
import type { Transfer } from "../types";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  ProgressBar,
  ScreenHeader,
} from "../components/ui";
import { DeviceAvatar } from "../components/DeviceAvatar";
import {
  PauseIcon,
  PlayIcon,
  ReceiveIcon,
  SendIcon,
  TransferIcon,
  XIcon,
} from "../components/Icons";
import { humanBytes, humanDuration, humanSpeed, percent } from "../lib/format";

const statusTone: Record<
  Transfer["status"],
  "primary" | "success" | "warning" | "danger" | "neutral"
> = {
  preparing: "neutral",
  waiting: "warning",
  active: "primary",
  paused: "warning",
  done: "success",
  failed: "danger",
  cancelled: "neutral",
};

export function TransfersScreen() {
  const transfers = useAppStore((state) => state.transfers);
  const navigate = useAppStore((state) => state.navigate);

  const ordered = useMemo(() => {
    const weight = (transfer: Transfer) =>
      transfer.status === "active" || transfer.status === "paused" ? 0 : 1;
    return [...transfers].sort(
      (a, b) => weight(a) - weight(b) || b.startedAt - a.startedAt,
    );
  }, [transfers]);

  const active = ordered.filter(
    (transfer) =>
      transfer.status === "active" ||
      transfer.status === "paused" ||
      transfer.status === "waiting",
  );
  const speed = active.reduce((sum, transfer) => sum + transfer.bytesPerSecond, 0);

  return (
    <div>
      <ScreenHeader
        title="Transfers"
        subtitle={
          active.length > 0
            ? `${active.length} active · ${humanSpeed(speed)}`
            : "Live progress and recent sessions."
        }
      />

      {ordered.length === 0 ? (
        <EmptyState
          icon={<TransferIcon size={24} />}
          title="No transfers yet"
          body="Send a file or start receiving to see live progress here. Transfers survive network drops in fast mode."
          action={<Button onClick={() => navigate("send")}>Send a file</Button>}
        />
      ) : (
        <ul className="space-y-3">
          {ordered.map((transfer) => (
            <li key={transfer.id}>
              <TransferCard transfer={transfer} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TransferCard({ transfer }: { transfer: Transfer }) {
  const pause = useAppStore((state) => state.pauseTransfer);
  const resume = useAppStore((state) => state.resumeTransfer);
  const cancel = useAppStore((state) => state.cancelTransfer);

  const total = transfer.files.reduce((sum, file) => sum + file.size, 0);
  const done = transfer.files.reduce((sum, file) => sum + file.transferred, 0);
  const progress = percent(done, total);
  const remaining = transfer.bytesPerSecond
    ? (total - done) / transfer.bytesPerSecond
    : 0;
  const running = transfer.status === "active" || transfer.status === "waiting";
  const paused = transfer.status === "paused";
  const finished = transfer.status === "done";

  return (
    <Card className="p-4">
      <div className="flex items-center gap-3">
        <DeviceAvatar device={transfer.peer} size="sm" showBadge={false} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="text-muted">
              {transfer.direction === "send" ? (
                <SendIcon size={13} />
              ) : (
                <ReceiveIcon size={13} />
              )}
            </span>
            <p className="truncate text-sm font-semibold">{transfer.peer.alias}</p>
          </div>
          <p className="text-[11px] text-muted">
            {transfer.direction === "send" ? "Sending" : "Receiving"} ·{" "}
            {transfer.files.length} file{transfer.files.length === 1 ? "" : "s"} ·{" "}
            {humanBytes(total)}
          </p>
        </div>
        <Badge tone={statusTone[transfer.status]}>
          {transfer.status === "active" ? "Live" : transfer.status}
        </Badge>
      </div>

      <div className="mt-3">
        <ProgressBar
          value={progress}
          label={`${transfer.peer.alias} transfer progress`}
          tone={finished ? "success" : transfer.status === "failed" ? "danger" : "primary"}
        />
        <div className="mt-1.5 flex items-center justify-between text-[11px] text-muted tabular-nums">
          <span>
            {humanBytes(done)} / {humanBytes(total)}
          </span>
          <span>
            {transfer.status === "active"
              ? `${humanSpeed(transfer.bytesPerSecond)} · ${remaining > 0 ? `${humanDuration(remaining)} left` : "finishing"}`
              : transfer.status === "paused"
                ? "Paused"
                : finished
                  ? "Complete"
                  : transfer.status}
          </span>
        </div>
      </div>

      <ul className="mt-3 space-y-1">
        {transfer.files.map((file) => (
          <li
            key={file.id}
            className="flex items-center gap-2 rounded-lg px-2 py-1 text-[11px]"
          >
            <span
              className={
                file.status === "done"
                  ? "size-1.5 shrink-0 rounded-full bg-success"
                  : file.status === "failed" || file.status === "cancelled"
                    ? "size-1.5 shrink-0 rounded-full bg-danger"
                    : "size-1.5 shrink-0 rounded-full bg-primary"
              }
            />
            <span className="min-w-0 flex-1 truncate text-text/90">{file.name}</span>
            <span className="shrink-0 text-muted tabular-nums">
              {file.status === "done"
                ? humanBytes(file.size)
                : `${Math.round(percent(file.transferred, file.size))}%`}
            </span>
          </li>
        ))}
      </ul>

      {transfer.error ? (
        <p className="mt-2 rounded-lg bg-danger/10 px-2.5 py-1.5 text-[11px] text-danger">
          {transfer.error}
        </p>
      ) : null}

      {running || paused ? (
        <div className="mt-3 flex gap-2">
          {running ? (
            <Button
              variant="secondary"
              size="sm"
              className="flex-1"
              onClick={() => void pause(transfer.id)}
            >
              <PauseIcon size={14} /> Pause
            </Button>
          ) : (
            <Button
              size="sm"
              className="flex-1"
              onClick={() => void resume(transfer.id)}
            >
              <PlayIcon size={14} /> Resume
            </Button>
          )}
          <Button
            variant="danger"
            size="sm"
            className="flex-1"
            onClick={() => void cancel(transfer.id)}
          >
            <XIcon size={14} /> Cancel
          </Button>
        </div>
      ) : null}
    </Card>
  );
}
