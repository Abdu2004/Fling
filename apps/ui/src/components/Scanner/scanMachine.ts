/**
 * Scanner state machine and QR payload validation.
 *
 * The QR format is owned by the Rust core (`core/src/qr.rs`):
 *
 *   fling://connect/<base64url(json)>.<tag>
 *
 * where the JSON carries `host`, `port`, `fingerprint`, `token`, `ssid`,
 * `password`, `expires_unix`. We validate the payload here so a malformed or
 * hostile code is rejected with a toast instead of being sent to the core's
 * `connect_scanned` command.
 */

export const QR_PREFIX = "fling://connect/";

export type ScanState =
  | "idle"
  | "scanning"
  | "decoded"
  | "hotspot"
  | "connecting"
  | "connected"
  | "error";

export type ScanEvent =
  | { type: "start" }
  | { type: "cancelled" }
  | { type: "permission-denied" }
  | { type: "decoded"; content: string }
  | {
      type: "hotspot";
      content: string;
      ssid: string;
      password: string;
    }
  | { type: "joining"; content: string }
  | { type: "camera-unavailable"; message: string }
  | { type: "connected"; alias: string }
  | { type: "failed"; message: string }
  | { type: "retry" }
  | { type: "close" };

export interface ScanContext {
  state: ScanState;
  /** Raw QR content, kept so Retry can reconnect without rescanning. */
  content?: string;
  alias?: string;
  error?: string;
  /** Receiver hotspot advertised by the code, waiting for the user's OK. */
  ssid?: string;
  password?: string;
}

export const INITIAL_SCAN_CONTEXT: ScanContext = { state: "idle" };

/**
 * Pure reducer. Every transition the UI can show is listed here so it can be
 * tested without a camera.
 */
export function scanReducer(
  context: ScanContext,
  event: ScanEvent,
): ScanContext {
  switch (event.type) {
    case "start":
    case "retry":
      if (context.state === "connecting") return context;
      return { state: "scanning" };
    case "cancelled":
      // Cancelling while connecting must not abort the connect attempt.
      if (context.state === "connecting") return context;
      return { state: "idle" };
    case "permission-denied":
      return {
        state: "error",
        error: "Camera permission required to scan QR",
      };
    case "camera-unavailable":
      return { state: "error", error: event.message };
    case "decoded":
      return { state: "connecting", content: event.content };
    case "hotspot":
      return {
        state: "hotspot",
        content: event.content,
        ssid: event.ssid,
        password: event.password,
      };
    case "joining":
      return { state: "connecting", content: event.content };
    case "connected":
      return { ...context, state: "connected", alias: event.alias };
    case "failed":
      return { ...context, state: "error", error: event.message };
    case "close":
      return { state: "idle" };
    default:
      return context;
  }
}

export interface QrPayload {
  host: string;
  port: number;
  fingerprint: string;
  token: string;
  ssid: string;
  password: string;
  expiresUnix: number;
}

export type QrParseResult =
  | { ok: true; payload: QrPayload }
  | { ok: false; error: string };

function decodeBase64Url(input: string): string | null {
  if (!/^[A-Za-z0-9_-]+$/.test(input)) return null;
  const normalised = input.replace(/-/g, "+").replace(/_/g, "/");
  const padded = normalised.padEnd(
    normalised.length + ((4 - (normalised.length % 4)) % 4),
    "=",
  );
  try {
    return atob(padded);
  } catch {
    return null;
  }
}

function readString(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/**
 * Parse and validate a scanned code. Anything that is not a well-formed Fling
 * descriptor is rejected with a user-facing reason.
 */
export function parseQrPayload(content: string, nowSeconds?: number): QrParseResult {
  const trimmed = content.trim();
  if (!trimmed.toLowerCase().startsWith(QR_PREFIX)) {
    return { ok: false, error: "That QR code is not a Fling code" };
  }
  const body = trimmed.slice(QR_PREFIX.length);
  const dot = body.lastIndexOf(".");
  if (dot <= 0 || dot === body.length - 1) {
    return { ok: false, error: "That Fling code is incomplete" };
  }
  const json = decodeBase64Url(body.slice(0, dot));
  if (!json) return { ok: false, error: "That Fling code is damaged" };

  let raw: unknown;
  try {
    raw = JSON.parse(json);
  } catch {
    return { ok: false, error: "That Fling code is damaged" };
  }
  if (typeof raw !== "object" || raw === null) {
    return { ok: false, error: "That Fling code is damaged" };
  }
  const record = raw as Record<string, unknown>;

  if (record.v !== 1) return { ok: false, error: "That code needs a newer Fling" };

  const host = readString(record.host).trim();
  if (!host || /[\s/]/.test(host)) {
    return { ok: false, error: "That code has no valid address" };
  }
  const port = typeof record.port === "number" ? record.port : Number.NaN;
  if (!Number.isInteger(port) || port <= 0 || port > 65535) {
    return { ok: false, error: "That code has no valid port" };
  }
  const fingerprint = readString(record.fingerprint).toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(fingerprint)) {
    return { ok: false, error: "That code is missing its security fingerprint" };
  }
  const token = readString(record.token);
  if (token.length < 32) {
    return { ok: false, error: "That code has expired — show a fresh QR" };
  }
  const expiresUnix =
    typeof record.expiresUnix === "number" ? record.expiresUnix : 0;
  const now = nowSeconds ?? Math.floor(Date.now() / 1000);
  if (expiresUnix > 0 && now >= expiresUnix) {
    return { ok: false, error: "That code has expired — show a fresh QR" };
  }

  return {
    ok: true,
    payload: {
      host,
      port,
      fingerprint,
      token,
      ssid: readString(record.ssid),
      password: readString(record.password),
      expiresUnix,
    },
  };
}

/** Human-readable reason for a failed connect attempt. */
export function connectErrorMessage(error: unknown): string {
  const raw = error instanceof Error ? error.message : String(error ?? "");
  if (/permission|camera/i.test(raw)) {
    return "Camera permission required to scan QR";
  }
  // Keep the two actionable core messages instead of flattening them into a
  // generic failure: a wrong-device fingerprint is a security warning, and a
  // rejected join token needs a fresh QR.
  if (/different device answered/i.test(raw)) {
    return "A different device answered. Show a fresh QR code and scan it again.";
  }
  if (/join token|expired|unauthori[sz]ed|rejected/i.test(raw)) {
    return "That code is no longer valid. Show a fresh QR code and try again.";
  }
  // Scanning is allowed on any network. When the pinned-TLS handshake cannot
  // reach the advertised host, the actionable cause is almost always that the
  // receiver is on a different Wi-Fi/hotspot, or its own access point was not
  // joined. Keep one clear message for every reachability failure.
  return "Devices are not on the same network. Please connect to the same Wi-Fi or Hotspot.";
}
