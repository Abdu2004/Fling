import { MockBridge } from "./mock";

export type { FlingBridge, FileToSend } from "./types";
export { MockBridge } from "./mock";

/**
 * Stage 6 replaces this with `new TauriBridge()` when `window.__TAURI_INTERNALS__`
 * exists. Until then the UI runs on an in-memory simulation so every screen and
 * flow can be exercised without native code.
 */
export function createBridge(): MockBridge {
  return new MockBridge({ demo: true });
}
