import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Transfer } from "../types";

const { handlers, invokeMock } = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  convertFileSrc: (path: string) => path,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, callback: (event: { payload: unknown }) => void) => {
    handlers.set(name, callback);
    return () => undefined;
  },
}));

import { TauriBridge } from "./tauri";

const device = {
  id: "fp-peer",
  alias: "Pixel",
  type: "mobile" as const,
  fingerprint: "fp-peer",
  address: "192.168.1.5",
  port: 53317,
  fast: true,
};

const request = {
  id: "req-1",
  peer: device,
  files: [{ id: "file-7", name: "holiday.jpg", size: 10 }],
  expiresAt: Date.now() + 30_000,
};

function emit(name: string, payload: unknown): void {
  handlers.get(name)?.({ payload });
}

function last(snapshots: Transfer[][]): Transfer {
  const latest = snapshots[snapshots.length - 1];
  if (!latest) throw new Error("no transfer snapshot was emitted");
  const transfer = latest[0];
  if (!transfer) throw new Error("no transfer in the snapshot");
  return transfer;
}

describe("TauriBridge receive events", () => {
  let bridge: TauriBridge;
  let snapshots: Transfer[][];

  beforeEach(async () => {
    handlers.clear();
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "bootstrap") {
        return {
          device,
          settings: {},
          connection: { stage: "idle" },
          history: [],
          devices: [],
        };
      }
      if (command === "discover") return [];
      if (command === "respond_to_request") return true;
      return null;
    });
    bridge = new TauriBridge();
    snapshots = [];
    bridge.onTransfers((transfers) => snapshots.push(transfers));
    await bridge.discover();
    emit("fling://incoming", request);
  });

  it("matches progress by the sender's file id and completes the row", async () => {
    await bridge.respondToRequest("req-1", true);
    emit("fling://incoming-accepted", { requestId: "req-1", sessionId: "sess-1" });
    emit("fling://receive-progress", {
      sessionId: "sess-1",
      fileId: "file-7",
      received: 4,
      total: 10,
    });

    const active = last(snapshots);
    expect(active.status).toBe("active");
    expect(active.files[0]?.transferred).toBe(4);

    emit("fling://receive-progress", {
      sessionId: "sess-1",
      fileId: "file-7",
      received: 10,
      total: 10,
    });
    emit("fling://receive-complete", { sessionId: "sess-1" });

    const done = last(snapshots);
    expect(done.status).toBe("done");
    expect(done.files[0]?.status).toBe("done");
    expect(done.files[0]?.transferred).toBe(10);
  });

  it("still tracks progress when the accept event arrives before the UI row", async () => {
    // Native emits `incoming-accepted` before the command reply resolves.
    emit("fling://incoming-accepted", { requestId: "req-1", sessionId: "sess-2" });
    await bridge.respondToRequest("req-1", true);
    emit("fling://receive-progress", {
      sessionId: "sess-2",
      fileId: "file-7",
      received: 6,
      total: 10,
    });

    const transfer = last(snapshots);
    expect(transfer.id).toBe("sess-2");
    expect(transfer.files[0]?.transferred).toBe(6);
  });

  it("surfaces a checksum failure on the receiver", async () => {
    await bridge.respondToRequest("req-1", true);
    emit("fling://incoming-accepted", { requestId: "req-1", sessionId: "sess-3" });
    emit("fling://receive-failed", {
      sessionId: "sess-3",
      fileId: "file-7",
      error: "checksum mismatch",
    });

    const failed = last(snapshots);
    expect(failed.status).toBe("failed");
    expect(failed.error).toBe("checksum mismatch");
    expect(failed.files[0]?.status).toBe("failed");
  });
});
