import { useMemo, useState } from "react";
import { useAppStore } from "../store/appStore";
import type { Device } from "../types";
import type { FileToSend } from "../bridge";
import { ScannerSheet } from "../components/Scanner/ScannerSheet";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  IconButton,
  Input,
  Modal,
  ScreenHeader,
} from "../components/ui";
import { DeviceAvatar } from "../components/DeviceAvatar";
import {
  ChevronRightIcon,
  PlusIcon,
  QrIcon,
  SearchIcon,
  SendIcon,
  WifiIcon,
  XIcon,
} from "../components/Icons";
import { humanBytes } from "../lib/format";
import { kindForName, kindLabel } from "../files/browser";
import { FileThumb } from "../files/FileVisual";

export function SendScreen() {
  const devices = useAppStore((state) => state.devices);
  const refresh = useAppStore((state) => state.refreshDevices);
  const sendTo = useAppStore((state) => state.sendTo);
  const pickFiles = useAppStore((state) => state.pickFiles);
  const openPicker = useAppStore((state) => state.openPicker);
  const myCode = useAppStore((state) => state.connection.qrPayload);

  const [query, setQuery] = useState("");
  const [target, setTarget] = useState<Device | null>(null);
  const [files, setFiles] = useState<FileToSend[]>([]);
  const [sending, setSending] = useState(false);
  const [picking, setPicking] = useState(false);
  const [scannerOpen, setScannerOpen] = useState(false);
  const isAndroid =
    typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return devices;
    return devices.filter(
      (device) =>
        device.alias.toLowerCase().includes(needle) ||
        (device.model ?? "").toLowerCase().includes(needle),
    );
  }, [devices, query]);

  const total = files.reduce((sum, file) => sum + file.size, 0);
  const fastPeers = devices.filter((d) => d.fast).length;

  function addFiles(picked: FileToSend[]): void {
    setFiles((current) => {
      const seen = new Set(current.map((file) => file.path ?? file.name));
      return [
        ...current,
        ...picked.filter((file) => !seen.has(file.path ?? file.name)),
      ];
    });
  }

  async function chooseFiles(): Promise<void> {
    setPicking(true);
    const picked = await pickFiles();
    setPicking(false);
    addFiles(picked);
  }

  function scanCode(): void {
    // Never gate the camera on the current network. The QR code carries the
    // receiver's hotspot credentials, so scanning works even when the two
    // devices share no network; a failed connect is explained afterwards.
    setScannerOpen(true);
  }

  async function submit(): Promise<void> {
    if (!target || files.length === 0) return;
    setSending(true);
    const started = await sendTo(target.id, files);
    setSending(false);
    if (started) {
      setTarget(null);
      setFiles([]);
    }
  }

  return (
    <div>
      <ScreenHeader
        title="Send files"
        subtitle="Pick a device on this network, then choose what to send."
        actions={
          <div className="flex gap-2">
            {isAndroid ? (
              <Button size="sm" onClick={() => scanCode()}>
                <QrIcon size={15} /> Scan QR
              </Button>
            ) : null}
            <Button variant="ghost" size="sm" onClick={() => void refresh()}>
              Refresh
            </Button>
          </div>
        }
      />

      <div className="relative mb-4">
        <SearchIcon
          size={17}
          className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
        />
        <Input
          className="pl-10"
          placeholder="Search devices"
          aria-label="Search devices"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </div>

      <div className="mb-3 flex items-center justify-between text-xs text-muted">
        <span className="flex items-center gap-1.5">
          <WifiIcon size={13} />
          {" "}
          {devices.length} device{devices.length === 1 ? "" : "s"} nearby
        </span>
        <span>{fastPeers} with fast mode</span>
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          icon={<WifiIcon size={24} />}
          title={devices.length === 0 ? "No devices yet" : "No matches"}
          body={
            devices.length === 0
              ? "Make sure the other device has Fling open and both devices are on the same Wi-Fi or hotspot."
              : "Try a different name or model."
          }
          action={
            isAndroid ? (
              <Button onClick={() => scanCode()}>
                <QrIcon size={16} /> Scan QR
              </Button>
            ) : (
              <Button variant="secondary" onClick={() => void refresh()}>
                Scan again
              </Button>
            )
          }
        />
      ) : (
        <ul className="grid gap-2 tab:grid-cols-2">
          {filtered.map((device) => (
            <li key={device.id}>
              <button
                type="button"
                onClick={() => setTarget(device)}
                className="w-full text-left"
              >
                <Card className="flex items-center gap-3 p-3.5 transition-colors hover:border-primary/40">
                  <DeviceAvatar device={device} />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <p className="truncate text-sm font-semibold">{device.alias}</p>
                      {device.fast ? <Badge tone="success">Fast</Badge> : null}
                    </div>
                    <p className="truncate text-xs text-muted">
                      {device.model ?? "Unknown device"} · {device.address}
                    </p>
                  </div>
                  <ChevronRightIcon size={18} className="shrink-0 text-muted" />
                </Card>
              </button>
            </li>
          ))}
        </ul>
      )}

      <Modal
        open={target !== null}
        title={target ? `Send to ${target.alias}` : "Send"}
        onClose={() => {
          if (!sending) setTarget(null);
        }}
        footer={
          <Button
            className="w-full"
            size="lg"
            loading={sending}
            disabled={files.length === 0}
            onClick={() => void submit()}
          >
            <SendIcon size={18} />
            {files.length === 0
              ? "Choose files first"
              : `Send ${files.length} file${files.length === 1 ? "" : "s"} · ${humanBytes(total)}`}
          </Button>
        }
      >
        {target ? (
          <div className="mb-4 flex items-center gap-3 rounded-2xl border border-line bg-bg/40 p-3">
            <DeviceAvatar device={target} size="sm" showBadge={false} />
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium text-text">{target.alias}</p>
              <p className="text-[11px]">
                {target.fast
                  ? "Fast mode: chunked, resumable"
                  : "Standard mode: one stream"}
              </p>
            </div>
            <Badge tone={target.fast ? "success" : "neutral"}>
              {target.port > 0 ? `:${target.port}` : "local"}
            </Badge>
          </div>
        ) : null}

        <div className="flex flex-col gap-2 sm:flex-row">
          <Button
            className="flex-1"
            onClick={() => {
              setTarget(null);
              openPicker("files");
            }}
          >
            <PlusIcon size={16} /> Browse files
          </Button>
          <Button
            variant="secondary"
            className="flex-1"
            loading={picking}
            onClick={() => void chooseFiles()}
          >
            System picker
          </Button>
        </div>

        {files.length === 0 ? (
          <p className="mt-3 text-center text-xs text-muted">
            Photos, videos, documents — anything. Bytes go straight to the device.
          </p>
        ) : (
          <ul className="mt-3 grid max-h-72 grid-cols-3 gap-2 overflow-y-auto pr-1 tab:grid-cols-4">
            {files.map((file) => {
              const kind = kindForName(file.name);
              return (
                <li
                  key={file.path ?? file.name}
                  className="relative overflow-hidden rounded-xl border border-line bg-surface-2"
                >
                  <div className="relative aspect-square w-full overflow-hidden bg-bg/40">
                    <FileThumb
                      entry={{
                        kind,
                        path: file.path ?? file.name,
                        name: file.name,
                      }}
                      fill
                      rounded="rounded-none"
                    />
                    <IconButton
                      label={`Remove ${file.name}`}
                      className="absolute top-1.5 right-1.5 size-7 bg-black/55 text-white backdrop-blur hover:bg-black/70"
                      onClick={() =>
                        setFiles((current) =>
                          current.filter(
                            (candidate) =>
                              (candidate.path ?? candidate.name) !==
                              (file.path ?? file.name),
                          ),
                        )
                      }
                    >
                      <XIcon size={13} />
                    </IconButton>
                  </div>
                  <div className="px-1.5 py-1.5">
                    <p className="truncate text-[10px] font-medium text-text">
                      {file.name}
                    </p>
                    <p className="mt-0.5 truncate text-[9px] text-muted">
                      {humanBytes(file.size)} · {kindLabel(kind)}
                    </p>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </Modal>

      {scannerOpen ? (
        <ScannerSheet
          myCode={myCode || undefined}
          onClose={() => setScannerOpen(false)}
          onConnected={(device) => {
            setScannerOpen(false);
            setQuery("");
            setTarget(device);
          }}
        />
      ) : null}
    </div>
  );
}
