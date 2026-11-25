import { useMemo, useState } from "react";
import { useAppStore } from "../store/appStore";
import type { TransferDirection } from "../types";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Input,
  Modal,
  ScreenHeader,
  Segmented,
  Stat,
} from "../components/ui";
import {
  HistoryIcon,
  ReceiveIcon,
  SearchIcon,
  SendIcon,
  TrashIcon,
} from "../components/Icons";
import { humanBytes, timeAgo } from "../lib/format";

type Filter = "all" | TransferDirection;

export function HistoryScreen() {
  const history = useAppStore((state) => state.history);
  const clearHistory = useAppStore((state) => state.clearHistory);
  const navigate = useAppStore((state) => state.navigate);

  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [confirming, setConfirming] = useState(false);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return history.filter((entry) => {
      if (filter !== "all" && entry.direction !== filter) return false;
      if (!needle) return true;
      return (
        entry.fileName.toLowerCase().includes(needle) ||
        entry.peerAlias.toLowerCase().includes(needle)
      );
    });
  }, [history, filter, query]);

  const received = history
    .filter((entry) => entry.direction === "receive")
    .reduce((sum, entry) => sum + entry.bytes, 0);
  const sent = history
    .filter((entry) => entry.direction === "send")
    .reduce((sum, entry) => sum + entry.bytes, 0);

  return (
    <div>
      <ScreenHeader
        title="History"
        subtitle="Metadata only — Fling never records file contents."
        actions={
          history.length > 0 ? (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setConfirming(true)}
              aria-label="Clear history"
            >
              <TrashIcon size={15} /> Clear
            </Button>
          ) : undefined
        }
      />

      <div className="mb-5 grid grid-cols-3 gap-2.5">
        <Stat label="Received" value={humanBytes(received)} />
        <Stat label="Sent" value={humanBytes(sent)} />
        <Stat label="Files" value={String(history.length)} />
      </div>

      <div className="mb-4 flex flex-col gap-2.5 sm:flex-row sm:items-center">
        <div className="relative flex-1">
          <SearchIcon
            size={16}
            className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
          />
          <Input
            className="pl-9"
            placeholder="Search files or devices"
            aria-label="Search history"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
        <Segmented
          label="Filter history"
          value={filter}
          onChange={setFilter}
          options={[
            { value: "all", label: "All" },
            { value: "send", label: "Sent" },
            { value: "receive", label: "Received" },
          ]}
        />
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          icon={<HistoryIcon size={24} />}
          title={history.length === 0 ? "Nothing here yet" : "No matching transfers"}
          body={
            history.length === 0
              ? "Files you send and receive will be listed with their size and device."
              : "Try another search or filter."
          }
          action={
            history.length === 0 ? (
              <Button onClick={() => navigate("send")}>Send a file</Button>
            ) : undefined
          }
        />
      ) : (
        <Card className="divide-y divide-line/60 overflow-hidden">
          {filtered.map((entry) => (
            <div key={entry.id} className="flex items-center gap-3 px-4 py-3">
              <span
                className={
                  entry.direction === "send"
                    ? "grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary"
                    : "grid size-9 shrink-0 place-items-center rounded-xl bg-accent/10 text-accent"
                }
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
                  {entry.direction === "send" ? "To" : "From"} {entry.peerAlias} ·{" "}
                  {timeAgo(entry.timestamp)}
                </p>
              </div>
              <div className="shrink-0 text-right">
                <p className="text-xs tabular-nums">{humanBytes(entry.bytes)}</p>
                {entry.status !== "completed" ? (
                  <Badge tone={entry.status === "failed" ? "danger" : "neutral"}>
                    {entry.status}
                  </Badge>
                ) : null}
              </div>
            </div>
          ))}
        </Card>
      )}

      <Modal
        open={confirming}
        title="Clear transfer history?"
        onClose={() => setConfirming(false)}
        footer={
          <div className="flex gap-2">
            <Button
              variant="secondary"
              className="flex-1"
              onClick={() => setConfirming(false)}
            >
              Keep
            </Button>
            <Button
              variant="danger"
              className="flex-1"
              onClick={() => {
                void clearHistory();
                setConfirming(false);
              }}
            >
              Clear all
            </Button>
          </div>
        }
      >
        This removes {history.length} entr{history.length === 1 ? "y" : "ies"} from this
        device. The files themselves are not touched.
      </Modal>
    </div>
  );
}
