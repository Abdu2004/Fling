import { MockBridge } from "./mock";
import { TauriBridge } from "./tauri";
import type { FlingBridge } from "./types";

export type {
  DiscoveryDiagnostic,
  FlingBridge,
  FileToSend,
  ScanOutcome,
} from "./types";
export { TauriBridge } from "./tauri";

/**
 * Inside the Tauri webview the real command bridge is used. Development builds
 * in a plain browser use the simulator; release web builds have no mock data.
 */
export function createBridge(): FlingBridge {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return new TauriBridge();
  }
  if (import.meta.env.DEV) {
    return new MockBridge({ demo: true });
  }
  throw new Error(
    "Fling must run inside the desktop or Android shell; the browser simulator is development-only.",
  );
}
