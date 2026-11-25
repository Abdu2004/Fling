import { MockBridge } from "./mock";
import { TauriBridge } from "./tauri";
import type { FlingBridge } from "./types";

export type { FlingBridge, FileToSend } from "./types";
export { MockBridge } from "./mock";
export { TauriBridge } from "./tauri";

/**
 * Inside the Tauri webview the real command bridge is used. `vite dev` in a
 * plain browser (and the test suite) falls back to the simulator.
 */
export function createBridge(): FlingBridge {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return new TauriBridge();
  }
  return new MockBridge({ demo: true });
}
