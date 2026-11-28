import { describe, expect, it, beforeEach, afterEach } from "vitest";
import { MockBridge } from "../bridge/mock";
import { createAppStore } from "./appStore";
import type { AppState } from "./appStore";

function makeStore(instant = true) {
  const bridge = new MockBridge({ instant, demo: false });
  const store = createAppStore(bridge);
  return { bridge, store };
}

describe("app store", () => {
  let current: ReturnType<typeof makeStore> | undefined;

  beforeEach(() => {
    current = makeStore(true);
  });

  afterEach(() => {
    current?.store.getState().dispose();
    current = undefined;
  });

  it("loads devices, history and settings on init", async () => {
    const store = current!.store;
    await store.getState().init();
    const state = store.getState();
    expect(state.ready).toBe(true);
    expect(state.devices).toHaveLength(5);
    expect(state.settings?.alias).toBe("Swift Falcon");
    expect(state.history.length).toBeGreaterThan(5);
  });

  it("sends files and records history", async () => {
    const store = current!.store;
    await store.getState().init();
    const peer = store.getState().devices[0]!;
    const before = store.getState().history.length;

    const started = await store.getState().sendTo(peer.id, [
      { name: "report.pdf", size: 2_000_000 },
    ]);

    const state = store.getState();
    expect(started).toBe(true);
    expect(state.route).toBe("transfers");
    expect(state.transfers[0]?.status).toBe("done");
    expect(state.history.length).toBe(before + 1);
    expect(state.history[0]?.fileName).toBe("report.pdf");
  });

  it("exposes the native pickers with metadata", async () => {
    const store = current!.store;
    await store.getState().init();
    const files = await store.getState().pickFiles();
    expect(files.length).toBeGreaterThan(0);
    expect(files[0]?.name).toBeTruthy();
    expect(files[0]?.size).toBeGreaterThan(0);
    expect(files[0]?.path).toBeTruthy();
    expect(await store.getState().pickFolder()).toBe("~/Pictures/Fling Sync");
  });

  it("surfaces a send failure as a toast", async () => {
    const store = current!.store;
    await store.getState().init();
    const started = await store.getState().sendTo("missing-device", [
      { name: "a.bin", size: 1 },
    ]);
    const state = store.getState();
    expect(started).toBe(false);
    expect(state.toasts.at(-1)?.tone).toBe("danger");
    expect(state.toasts.at(-1)?.message).toMatch(/no longer nearby/);
  });

  it("pauses, resumes and cancels a live transfer", async () => {
    const { store } = makeStore(false);
    await store.getState().init();
    const peer = store.getState().devices[0]!;
    await store.getState().sendTo(peer.id, [{ name: "big.iso", size: 10_000_000 }]);
    const id = store.getState().transfers[0]!.id;

    await store.getState().pauseTransfer(id);
    expect(store.getState().transfers[0]?.status).toBe("paused");
    await store.getState().resumeTransfer(id);
    expect(store.getState().transfers[0]?.status).toBe("active");
    await store.getState().cancelTransfer(id);
    expect(store.getState().transfers[0]?.status).toBe("cancelled");
    expect(store.getState().toasts.at(-1)?.message).toBe("Transfer cancelled");
    store.getState().dispose();
  });

  it("accepts an incoming request and shows the transfer", async () => {
    const store = current!.store;
    await store.getState().init();
    store.getState().simulateIncoming();
    const request = store.getState().incoming;
    expect(request?.peer.alias).toBe("Pixel 9 Pro");
    expect(request?.files).toHaveLength(2);

    await store.getState().respondToRequest(true);
    const state = store.getState();
    expect(state.incoming).toBeNull();
    expect(state.route).toBe("transfers");
    expect(state.transfers[0]?.direction).toBe("receive");
    expect(state.transfers[0]?.status).toBe("done");
  });

  it("declines an incoming request without transferring", async () => {
    const store = current!.store;
    await store.getState().init();
    const transfersBefore = store.getState().transfers.length;
    store.getState().simulateIncoming();
    await store.getState().respondToRequest(false);
    expect(store.getState().incoming).toBeNull();
    expect(store.getState().transfers.length).toBe(transfersBefore);
    expect(store.getState().toasts.at(-1)?.message).toBe("Request declined");
  });

  it("validates settings before saving", async () => {
    const store = current!.store;
    await store.getState().init();
    const settings = store.getState().settings!;

    const badAlias = await store.getState().saveSettings({ ...settings, alias: "  " });
    expect(badAlias).toBe(false);
    expect(store.getState().toasts.at(-1)?.tone).toBe("danger");

    const saved = await store.getState().saveSettings({
      ...settings,
      alias: "  Desk Falcon  ",
      theme: "light",
    });
    expect(saved).toBe(true);
    expect(store.getState().settings?.alias).toBe("Desk Falcon");
    expect(store.getState().settings?.theme).toBe("light");
  });

  it("blocks sync on a metered network and reports it", async () => {
    const store = current!.store;
    await store.getState().init();
    await store.getState().planSync(
      store.getState().devices[0]?.id ?? "device",
      "~/Pictures",
      "skip",
      true,
    );
    expect(store.getState().syncPlan?.status).toBe("blocked");
    expect(store.getState().syncError).toBeNull();

    await store.getState().startSync(
      store.getState().devices[0]?.id ?? "device",
      "~/Pictures",
      "skip",
      true,
    );
    expect(store.getState().syncError).toMatch(/metered/i);
  });

  it("starts a sync when the network is allowed", async () => {
    const store = current!.store;
    await store.getState().init();
    await store.getState().planSync(
      store.getState().devices[0]?.id ?? "device",
      "~/Pictures",
      "rename",
      false,
    );
    expect(store.getState().syncPlan?.status).toBe("pending");
    await store.getState().startSync(
      store.getState().devices[0]?.id ?? "device",
      "~/Pictures",
      "rename",
      false,
    );
    expect(store.getState().route).toBe("transfers");
    expect(store.getState().transfers[0]?.peer.alias).toBe("Fling Sync");
  });

  it("clears history", async () => {
    const store = current!.store;
    await store.getState().init();
    await store.getState().clearHistory();
    expect(store.getState().history).toEqual([]);
  });

  it("resets receiving state", async () => {
    const store = current!.store;
    await store.getState().init();
    await store.getState().startReceiving();
    expect(store.getState().connection.stage).toBe("waiting");
    expect(store.getState().connection.qrPayload).toMatch(/^fling:\/\/connect\//);
    await store.getState().stopReceiving();
    expect(store.getState().connection.stage).toBe("idle");
  });
});

// Keep the type import meaningful for editors that do not infer it.
export type { AppState };
