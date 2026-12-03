import { useEffect, useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import type { ScanContext } from "./scanMachine";

export interface ScannerOverlayProps {
  scan: ScanContext;
  /** My own connection code, shown on the "My code" tab when available. */
  myCode?: string;
  onCancel: () => void;
  onRetry: () => void;
  onOpenSettings: () => void;
  /** Join the receiver's hotspot, then connect. */
  onJoinHotspot?: () => void;
}

type Tab = "scan" | "mine";

const FRAME = "min(72vw, 300px)";

/**
 * Xender-style scanner chrome rendered **over** the live camera.
 *
 * The camera itself comes from `scan({ windowed: true })`, which mounts the
 * preview behind a transparent webview, so everything here draws on top of the
 * feed: the scrim (a huge box-shadow around a clear cutout), the corner
 * brackets, the sweeping line and the state text.
 */
export function ScannerOverlay({
  scan,
  myCode,
  onCancel,
  onRetry,
  onOpenSettings,
  onJoinHotspot,
}: ScannerOverlayProps) {
  const [tab, setTab] = useState<Tab>("scan");
  const state = scan.state;
  const showCamera = state === "scanning" || state === "decoded";
  const confirmed = state === "decoded" || state === "connected";
  const failed = state === "error";

  // The webview must be transparent for the camera preview behind it to show.
  useEffect(() => {
    if (!showCamera) return;
    const root = document.documentElement;
    root.classList.add("fling-camera-underlay");
    return () => root.classList.remove("fling-camera-underlay");
  }, [showCamera]);

  const hint =
    state === "connecting"
      ? "Connecting…"
      : state === "connected"
        ? "Connected!"
        : state === "hotspot"
          ? "This device is on its own Hotspot"
          : failed
            ? (scan.error ??
              "Devices are not on the same network. Please connect to the same Wi-Fi or Hotspot.")
            : state === "scanning"
              ? "Align the QR code inside the frame"
              : "Getting the camera ready…";

  return (
    <div
      className="fixed inset-0 z-50 flex flex-col bg-black/85 text-white"
      role="dialog"
      aria-modal="true"
      aria-label="Scan QR code"
    >
      {/* Camera cutout: the shadow paints the scrim, the box stays clear. */}
      {showCamera ? (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
          <div
            className="relative rounded-3xl transition-shadow duration-300"
            style={{
              width: FRAME,
              height: FRAME,
              boxShadow: `0 0 0 100vmax rgba(0,0,0,${confirmed ? 0.55 : 0.7})`,
            }}
          >
            <Brackets tone={confirmed ? "success" : failed ? "danger" : "idle"} />
            {!confirmed && !failed ? <ScanLine /> : null}
          </div>
        </div>
      ) : null}

      <header className="relative z-10 flex items-center justify-between px-4 pt-[max(1rem,env(safe-area-inset-top))]">
        <button
          type="button"
          onClick={onCancel}
          aria-label="Close scanner"
          className="flex size-10 items-center justify-center rounded-full bg-white/10 text-white backdrop-blur transition-colors hover:bg-white/20"
        >
          <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
            <path
              d="M6 6l12 12M18 6L6 18"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
            />
          </svg>
        </button>
        <div className="flex rounded-full bg-white/10 p-1 backdrop-blur">
          <TabButton active={tab === "scan"} onClick={() => setTab("scan")}>
            Scan
          </TabButton>
          {myCode ? (
            <TabButton active={tab === "mine"} onClick={() => setTab("mine")}>
              My code
            </TabButton>
          ) : null}
        </div>
        {/* Keeps the tab pill centred when "My code" is unavailable. */}
        <span className="size-10" aria-hidden="true" />
      </header>

      {tab === "mine" && myCode ? (
        <div className="relative z-10 flex flex-1 flex-col items-center justify-center gap-4 px-6">
          <div className="rounded-3xl bg-white p-4">
            <QRCodeSVG value={myCode} size={220} />
          </div>
          <p className="max-w-xs text-center text-sm text-white/70">
            Let the other phone scan this from their Send screen.
          </p>
        </div>
      ) : (
        <div className="relative z-10 mt-auto flex flex-col items-center gap-3 px-6 pb-[max(2rem,env(safe-area-inset-bottom))]">
          <div
            className={`flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium backdrop-blur ${
              confirmed
                ? "bg-emerald-500/20 text-emerald-300"
                : failed
                  ? "bg-red-500/20 text-red-200"
                  : "bg-white/10 text-white/90"
            }`}
          >
            {state === "connecting" ? <Spinner /> : null}
            {confirmed ? <CheckIcon /> : null}
            <span className="text-center">{hint}</span>
          </div>

          {state === "hotspot" ? (
            <div
              role="alertdialog"
              aria-label="Join the receiver's hotspot"
              className="w-full max-w-xs rounded-2xl bg-white/10 p-4 text-center backdrop-blur"
            >
              <p className="text-sm font-semibold">
                This device is using a Hotspot.
              </p>
              <p className="mt-1 text-xs leading-relaxed text-white/70">
                Connect to “{scan.ssid}” to send files? Fling joins the
                receiver’s temporary hotspot directly, so no mobile data is
                used.
              </p>
              <div className="mt-3 flex flex-col gap-2">
                <button
                  type="button"
                  onClick={onJoinHotspot}
                  className="h-11 rounded-xl bg-white text-sm font-semibold text-black"
                >
                  Connect
                </button>
                <button
                  type="button"
                  onClick={onCancel}
                  className="h-11 rounded-xl border border-white/25 text-sm font-medium text-white/90"
                >
                  Cancel
                </button>
              </div>
            </div>
          ) : null}

          {failed ? (
            <div className="flex w-full max-w-xs flex-col gap-2">
              <button
                type="button"
                onClick={onRetry}
                className="h-11 rounded-xl bg-white text-sm font-semibold text-black"
              >
                Try again
              </button>
              <button
                type="button"
                onClick={onOpenSettings}
                className="h-11 rounded-xl border border-white/25 text-sm font-medium text-white/90"
              >
                Open app settings
              </button>
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}

function TabButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={active}
      className={`rounded-full px-4 py-1.5 text-xs font-semibold transition-colors ${
        active ? "bg-white text-black" : "text-white/70"
      }`}
    >
      {children}
    </button>
  );
}

function Brackets({ tone }: { tone: "idle" | "success" | "danger" }) {
  const color =
    tone === "success"
      ? "border-emerald-400"
      : tone === "danger"
        ? "border-red-400"
        : "border-white";
  const corners = [
    "top-0 left-0 border-t-4 border-l-4 rounded-tl-2xl",
    "top-0 right-0 border-t-4 border-r-4 rounded-tr-2xl",
    "bottom-0 left-0 border-b-4 border-l-4 rounded-bl-2xl",
    "bottom-0 right-0 border-b-4 border-r-4 rounded-br-2xl",
  ];
  return (
    <div className="absolute inset-0" aria-hidden="true">
      {corners.map((corner) => (
        <span
          key={corner}
          className={`absolute size-10 ${color} ${corner}`}
        />
      ))}
    </div>
  );
}

function ScanLine() {
  return (
    <div className="absolute inset-3 overflow-hidden rounded-2xl" aria-hidden="true">
      <div className="fling-scan-line h-0.5 w-full bg-gradient-to-r from-transparent via-emerald-400 to-transparent shadow-[0_0_12px_2px_rgba(52,211,153,0.6)]" />
    </div>
  );
}

function Spinner() {
  return (
    <span
      className="size-3.5 animate-spin rounded-full border-2 border-white/30 border-t-white"
      aria-hidden="true"
    />
  );
}

function CheckIcon() {
  return (
    <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
      <path
        d="M20 6L9 17l-5-5"
        fill="none"
        stroke="currentColor"
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}
