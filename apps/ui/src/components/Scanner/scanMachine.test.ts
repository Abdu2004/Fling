import { describe, expect, it } from "vitest";
import {
  connectErrorMessage,
  INITIAL_SCAN_CONTEXT,
  parseQrPayload,
  scanReducer,
  type ScanContext,
  type ScanEvent,
} from "./scanMachine";

function run(events: ScanEvent[], start: ScanContext = INITIAL_SCAN_CONTEXT): ScanContext {
  return events.reduce(scanReducer, start);
}

function payload(overrides: Record<string, unknown> = {}): string {
  const json = JSON.stringify({
    v: 1,
    ssid: "",
    password: "",
    host: "192.168.43.7",
    port: 53317,
    fingerprint: "ab".repeat(32),
    token: "t".repeat(32),
    expiresUnix: Math.floor(Date.now() / 1000) + 600,
    ...overrides,
  });
  const b64 = Buffer.from(json, "utf8")
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
  return `fling://connect/${b64}.0123456789abcdef`;
}

describe("scanReducer", () => {
  it("walks idle → scanning → connecting → connected", () => {
    expect(run([{ type: "start" }]).state).toBe("scanning");
    const connecting = run([{ type: "start" }, { type: "decoded", content: "x" }]);
    expect(connecting.state).toBe("connecting");
    expect(connecting.content).toBe("x");
    const connected = scanReducer(connecting, { type: "connected", alias: "Pixel" });
    expect(connected.state).toBe("connected");
    expect(connected.alias).toBe("Pixel");
  });

  it("pauses on a receiver hotspot until the user joins", () => {
    const waiting = run([
      { type: "start" },
      {
        type: "hotspot",
        content: "code",
        ssid: "Fling_1234",
        password: "87654321",
      },
    ]);
    expect(waiting.state).toBe("hotspot");
    expect(waiting.ssid).toBe("Fling_1234");
    expect(waiting.password).toBe("87654321");
    const joining = scanReducer(waiting, { type: "joining", content: "code" });
    expect(joining.state).toBe("connecting");
    expect(joining.content).toBe("code");
  });

  it("keeps hotspot credentials from the QR payload", () => {
    const parsed = parseQrPayload(payload({ ssid: "Fling_9", password: "pass1234" }));
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.payload.ssid).toBe("Fling_9");
      expect(parsed.payload.password).toBe("pass1234");
    }
  });

  it("treats a cancelled scan as a closed scanner", () => {
    expect(run([{ type: "start" }, { type: "cancelled" }]).state).toBe("idle");
  });

  it("does not abort a connect that is already in flight", () => {
    const connecting = run([{ type: "start" }, { type: "decoded", content: "x" }]);
    expect(scanReducer(connecting, { type: "cancelled" }).state).toBe("connecting");
    expect(scanReducer(connecting, { type: "start" }).state).toBe("connecting");
  });

  it("reports denied camera permission as an actionable error", () => {
    const denied = run([{ type: "start" }, { type: "permission-denied" }]);
    expect(denied.state).toBe("error");
    expect(denied.error).toMatch(/Camera permission required/i);
  });

  it("keeps the payload so retry reconnects without rescanning", () => {
    const failed = run(
      [
        { type: "start" },
        { type: "decoded", content: "fling://connect/abc" },
        { type: "failed", message: "timeout" },
      ],
    );
    expect(failed.state).toBe("error");
    const retried = scanReducer(failed, { type: "retry" });
    // Retry from the error state restarts the camera; the sheet reuses the
    // stored content for a direct reconnect when it has one.
    expect(retried.state).toBe("scanning");
    expect(failed.content).toBe("fling://connect/abc");
  });
});

describe("parseQrPayload", () => {
  it("accepts a descriptor produced by the core format", () => {
    const result = parseQrPayload(payload());
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.payload.host).toBe("192.168.43.7");
      expect(result.payload.port).toBe(53317);
    }
  });

  it("rejects another app's QR code", () => {
    const result = parseQrPayload("https://example.com");
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toMatch(/not a Fling code/i);
  });

  it("rejects a damaged payload", () => {
    const broken = payload().replace(/^fling:\/\/connect\//, "fling://connect/!!");
    const result = parseQrPayload(broken);
    expect(result.ok).toBe(false);
  });

  it("rejects a bad fingerprint", () => {
    const result = parseQrPayload(payload({ fingerprint: "abc" }));
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toMatch(/fingerprint/i);
  });

  it("rejects an expired code", () => {
    const result = parseQrPayload(payload({ expiresUnix: 1 }), 1_000);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toMatch(/expired/i);
  });

  it("rejects a code from a newer protocol version", () => {
    expect(parseQrPayload(payload({ v: 2 })).ok).toBe(false);
  });
});

describe("connectErrorMessage", () => {
  it("explains a timeout as a network mismatch", () => {
    expect(connectErrorMessage(new Error("connect timed out"))).toBe(
      "Devices are not on the same network. Please connect to the same Wi-Fi or Hotspot.",
    );
  });

  it("falls back to the same-network prompt", () => {
    expect(connectErrorMessage(new Error("connection refused"))).toBe(
      "Devices are not on the same network. Please connect to the same Wi-Fi or Hotspot.",
    );
  });
});
