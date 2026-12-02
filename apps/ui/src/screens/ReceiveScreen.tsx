import { useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import { useAppStore } from "../store/appStore";
import { Badge, Button, Card, ScreenHeader } from "../components/ui";
import {
  CopyIcon,
  QrIcon,
  ReceiveIcon,
  WifiIcon,
  XIcon,
} from "../components/Icons";
import { humanDuration } from "../lib/format";

function copyText(text: string): void {
  if (!text) return;
  void navigator.clipboard?.writeText(text).catch(() => undefined);
}

export function ReceiveScreen() {
  const connection = useAppStore((state) => state.connection);
  const start = useAppStore((state) => state.startReceiving);
  const stop = useAppStore((state) => state.stopReceiving);
  const checkNetwork = useAppStore((state) => state.checkNetwork);
  const toast = useAppStore((state) => state.toast);
  const [busy, setBusy] = useState(false);
  const [hotspot, setHotspot] = useState(true);

  const idle = connection.stage === "idle";
  const starting = connection.stage === "starting-hotspot";
  const waiting = connection.stage === "waiting";
  const joined = connection.stage === "peer-joined";
  const fallback = connection.stage === "same-wifi";
  const failed = connection.stage === "failed";

  return (
    <div>
      <ScreenHeader
        title="Receive"
        subtitle="Connect with a QR code. Files land in Download/Fling and appear in your gallery."
      />

      {idle || failed ? (
        <Card className="relative overflow-hidden px-6 py-12 text-center">
          <div className="pointer-events-none absolute inset-x-0 top-0 h-40 bg-linear-to-b from-primary/10 to-transparent" />
          <div className="relative mx-auto grid size-20 place-items-center rounded-3xl bg-primary/10 text-primary pulse-ring">
            <ReceiveIcon size={36} />
          </div>
          <h2 className="relative mt-6 text-xl font-semibold">
            {failed ? "Could not start receiving" : "Ready when you are"}
          </h2>
          <p className="relative mx-auto mt-2 max-w-sm text-sm leading-relaxed text-muted">
            Fling opens a private hotspot when it can, and falls back to this
            Wi-Fi. The other device scans your code — no typing, no pairing.
          </p>
          {failed && connection.note ? (
            <p className="relative mt-3 text-xs text-danger">{connection.note}</p>
          ) : null}
          <label className="relative mx-auto mt-6 flex max-w-sm cursor-pointer items-start gap-3 rounded-xl border border-line bg-bg/40 px-3.5 py-3 text-left">
            <input
              type="checkbox"
              checked={hotspot}
              onChange={(event) => setHotspot(event.target.checked)}
              className="mt-0.5 size-4 shrink-0 accent-[var(--color-primary)]"
            />
            <span>
              <span className="block text-sm font-medium">Use a private hotspot</span>
              <span className="mt-0.5 block text-[11px] leading-relaxed text-muted">
                Works even when the sender is on mobile data. Falls back to this
                Wi-Fi if Android refuses.
              </span>
            </span>
          </label>
          <div className="relative mt-4 flex justify-center">
            <Button
              size="lg"
              loading={busy}
              onClick={() => {
                setBusy(true);
                void (async () => {
                  // Android 12+ cannot enable location for us, and Wi-Fi
                  // scanning (the hotspot's client side) needs it. Open the
                  // right panel instead of failing with a generic error.
                  const prompted = await checkNetwork("receive");
                  if (prompted) {
                    toast(
                      "Enable the setting Fling opened, then start receiving again.",
                      "info",
                    );
                    setBusy(false);
                    return;
                  }
                  await start(hotspot);
                  setBusy(false);
                })();
              }}
            >
              <QrIcon size={19} /> Start receiving
            </Button>
          </div>
          <p className="relative mt-4 text-[11px] text-muted/80">
            Only devices that scan the code can send. You still approve the first transfer.
          </p>
        </Card>
      ) : null}

      {starting ? (
        <Card className="px-6 py-14 text-center">
          <span className="mx-auto block size-10 animate-spin rounded-full border-2 border-primary border-t-transparent" />
          <h2 className="mt-5 text-lg font-semibold">Starting a private hotspot…</h2>
          <p className="mt-1 text-sm text-muted">
            We will fall back to this Wi-Fi if the system says no.
          </p>
        </Card>
      ) : null}

      {waiting || joined || fallback ? (
        <div className="space-y-4">
          <Card className="overflow-hidden">
            <div className="flex items-center justify-between border-b border-line px-4 py-3">
              <div className="flex items-center gap-2">
                <span
                  className={
                    joined
                      ? "size-2 rounded-full bg-success"
                      : "size-2 animate-pulse rounded-full bg-primary"
                  }
                />
                <span className="text-sm font-medium">
                  {joined
                    ? `${connection.peers} device${connection.peers === 1 ? "" : "s"} connected`
                    : fallback
                      ? "Waiting on shared Wi-Fi"
                      : "Waiting for a device"}
                </span>
              </div>
              <Badge tone={fallback ? "warning" : "primary"}>
                {fallback ? "No hotspot" : "Live"}
              </Badge>
            </div>

            <div className="flex flex-col items-center px-5 py-6">
              <div className="rounded-2xl bg-[#eaf6ff] p-4 shadow-lg">
                {connection.qrPayload ? (
                  <QRCodeSVG
                    value={connection.qrPayload}
                    size={208}
                    bgColor="#eaf6ff"
                    fgColor="#00131d"
                    level="M"
                    title="Fling connection QR code"
                  />
                ) : (
                  <div className="grid size-52 place-items-center text-xs text-[#00131d]">
                    QR unavailable
                  </div>
                )}
              </div>
              <p className="mt-4 text-sm font-medium">Scan with Fling</p>
              <p className="mt-1 max-w-xs text-center text-xs leading-relaxed text-muted">
                Or enter the details manually. The code expires when the timer runs out.
              </p>

              <div className="mt-5 w-full max-w-sm space-y-2">
                {connection.ssid ? (
                  <SecretRow
                    label="Network"
                    value={connection.ssid}
                    onCopy={() => copyText(connection.ssid)}
                  />
                ) : null}
                {connection.password ? (
                  <SecretRow
                    label="Password"
                    value={connection.password}
                    onCopy={() => copyText(connection.password)}
                  />
                ) : null}
              </div>

              <div className="mt-5 flex w-full max-w-sm items-center justify-between rounded-xl bg-bg/50 px-3.5 py-2.5 text-xs">
                <span className="text-muted">
                  {joined ? "Ready for transfers" : "Join window"}
                </span>
                <span className="font-medium tabular-nums text-text">
                  {joined
                    ? "Open"
                    : connection.timeLeftSecs > 0
                      ? humanDuration(connection.timeLeftSecs)
                      : "Expired"}
                </span>
              </div>

              {connection.note ? (
                <p className="mt-3 rounded-xl border border-warning/25 bg-warning/10 px-3 py-2 text-center text-[11px] leading-relaxed text-warning">
                  {connection.note}
                </p>
              ) : null}
            </div>
          </Card>

          <div className="flex gap-2">
            <Button
              variant="secondary"
              className="flex-1"
              onClick={() => void stop()}
            >
              <XIcon size={16} /> Stop receiving
            </Button>
          </div>
        </div>
      ) : null}

      <section className="mt-8">
        <h2 className="mb-3 text-sm font-semibold">How it works</h2>
        <ol className="space-y-2">
          {[
            {
              icon: <QrIcon size={16} />,
              title: "Show the code",
              body: "The sender scans it or types the network details.",
            },
            {
              icon: <WifiIcon size={16} />,
              title: "Connect directly",
              body: "A private hotspot when possible, shared Wi-Fi otherwise.",
            },
            {
              icon: <ReceiveIcon size={16} />,
              title: "Approve and receive",
              body: "Accept the request; progress is visible on both devices.",
            },
          ].map((step, index) => (
            <li
              key={step.title}
              className="flex items-start gap-3 rounded-2xl border border-line bg-surface/60 p-3.5"
            >
              <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-surface-2 text-primary">
                {step.icon}
              </span>
              <div>
                <p className="text-sm font-medium">
                  {index + 1}. {step.title}
                </p>
                <p className="text-xs text-muted">{step.body}</p>
              </div>
            </li>
          ))}
        </ol>
      </section>
    </div>
  );
}

function SecretRow({
  label,
  value,
  onCopy,
}: {
  label: string;
  value: string;
  onCopy: () => void;
}) {
  return (
    <div className="flex items-center gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2">
      <span className="w-20 shrink-0 text-[11px] text-muted">{label}</span>
      <span className="min-w-0 flex-1 truncate font-mono text-xs text-text">{value}</span>
      <button
        type="button"
        onClick={onCopy}
        aria-label={`Copy ${label.toLowerCase()}`}
        className="shrink-0 rounded-lg p-1.5 text-muted hover:text-primary"
      >
        <CopyIcon size={14} />
      </button>
    </div>
  );
}
