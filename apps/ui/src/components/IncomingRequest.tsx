import { useEffect, useState } from "react";
import { useAppStore } from "../store/appStore";
import { humanBytes } from "../lib/format";
import { Badge, Button, Modal } from "./ui";
import { DeviceAvatar } from "./DeviceAvatar";
import { FileIcon } from "./Icons";

function useCountdown(expiresAt: number | undefined): number {
  const [left, setLeft] = useState(0);
  useEffect(() => {
    if (!expiresAt) return;
    const update = () =>
      setLeft(Math.max(0, Math.ceil((expiresAt - Date.now()) / 1000)));
    update();
    const handle = setInterval(update, 500);
    return () => clearInterval(handle);
  }, [expiresAt]);
  return left;
}

export function IncomingRequest() {
  const incoming = useAppStore((state) => state.incoming);
  const respond = useAppStore((state) => state.respondToRequest);
  const left = useCountdown(incoming?.expiresAt);

  if (!incoming) return null;
  const total = incoming.files.reduce((sum, file) => sum + file.size, 0);

  return (
    <Modal
      open
      title="Incoming files"
      footer={
        <div className="flex gap-2">
          <Button
            variant="secondary"
            className="flex-1"
            onClick={() => void respond(false)}
          >
            Decline
          </Button>
          <Button className="flex-1" onClick={() => void respond(true)}>
            Accept
          </Button>
        </div>
      }
    >
      <div className="flex items-center gap-3">
        <DeviceAvatar device={incoming.peer} size="lg" showBadge={false} />
        <div className="min-w-0">
          <p className="text-base font-semibold text-text">{incoming.peer.alias}</p>
          <p className="text-xs">
            {incoming.peer.model ?? incoming.peer.address} ·{" "}
            {incoming.peer.fast ? "fast mode" : "standard mode"}
          </p>
          <div className="mt-2 flex items-center gap-2">
            <Badge tone="primary">
              {incoming.files.length} file{incoming.files.length === 1 ? "" : "s"}
            </Badge>
            <span className="text-xs">{humanBytes(total)}</span>
            {left > 0 ? <span className="text-xs">{left}s</span> : null}
          </div>
        </div>
      </div>

      <ul className="mt-4 max-h-40 space-y-1.5 overflow-y-auto">
        {incoming.files.map((file) => (
          <li
            key={file.name}
            className="flex items-center gap-2 rounded-xl bg-bg/40 px-3 py-2"
          >
            <FileIcon size={15} className="shrink-0 text-primary" />
            <span className="min-w-0 flex-1 truncate text-xs text-text">{file.name}</span>
            <span className="shrink-0 text-[11px]">{humanBytes(file.size)}</span>
          </li>
        ))}
      </ul>
      <p className="mt-3 text-[11px] leading-relaxed">
        Files are saved to your download folder. Nothing leaves this network.
      </p>
    </Modal>
  );
}
