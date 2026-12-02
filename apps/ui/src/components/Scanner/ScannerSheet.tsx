import { useCallback, useEffect, useReducer, useRef } from "react";
import { useAppStore } from "../../store/appStore";
import type { Device } from "../../types";
import { ScannerOverlay } from "./ScannerOverlay";
import {
  connectErrorMessage,
  INITIAL_SCAN_CONTEXT,
  parseQrPayload,
  scanReducer,
} from "./scanMachine";

export interface ScannerSheetProps {
  /** This device's own connection code, for the "My code" tab. */
  myCode?: string;
  onClose: () => void;
  onConnected: (device: Device) => void;
}

function haptic(): void {
  if (typeof navigator !== "undefined" && "vibrate" in navigator) {
    try {
      navigator.vibrate(30);
    } catch {
      // Haptics are a nicety; ignore devices without a vibrator.
    }
  }
}

async function openCameraSettings(): Promise<void> {
  try {
    const { openAppSettings } = await import(
      "@tauri-apps/plugin-barcode-scanner"
    );
    await openAppSettings();
  } catch {
    // Not running in the Tauri shell (or the plugin is missing).
  }
}

/**
 * Drives one QR scan: camera → payload validation → pinned-TLS connect →
 * send sheet. The camera is released as soon as a code decodes, and whenever
 * the app is backgrounded or the sheet closes.
 */
export function ScannerSheet({ myCode, onClose, onConnected }: ScannerSheetProps) {
  const [scan, dispatch] = useReducer(scanReducer, INITIAL_SCAN_CONTEXT);
  const scanQr = useAppStore((state) => state.scanQr);
  const cancelQr = useAppStore((state) => state.cancelQr);
  const connectQr = useAppStore((state) => state.connectQr);
  const joinHotspot = useAppStore((state) => state.joinHotspot);
  const leaveHotspot = useAppStore((state) => state.leaveHotspot);
  const toast = useAppStore((state) => state.toast);

  // Bumped on every new attempt so a late result from a cancelled camera is
  // dropped instead of reopening the scanner.
  const attempt = useRef(0);
  const alive = useRef(true);

  const releaseCamera = useCallback(async () => {
    attempt.current += 1;
    await cancelQr();
  }, [cancelQr]);

  const close = useCallback(() => {
    void releaseCamera();
    // A scan that never reached the transfer screen must not leave the phone
    // parked on the receiver's dead access point.
    void leaveHotspot();
    dispatch({ type: "close" });
    onClose();
  }, [leaveHotspot, onClose, releaseCamera]);

  const runConnect = useCallback(
    async (content: string) => {
      dispatch({ type: "decoded", content });
      haptic();
      // Release the camera before the network handshake: holding it through a
      // slow connect is what made the previous flow feel stuck.
      void releaseCamera();
      const current = ++attempt.current;
      try {
        const device = await connectQr(content);
        if (!alive.current || current !== attempt.current) return;
        if (!device) {
          dispatch({ type: "failed", message: connectErrorMessage(null) });
          return;
        }
        dispatch({ type: "connected", alias: device.alias });
        console.info("[fling] scanner connected", { alias: device.alias, id: device.id });
        // Navigate in the same turn instead of waiting on a JS timer. Android
        // throttles (or freezes) timers while a camera window or the app is
        // backgrounded, which used to leave the sheet stuck on "Connecting…"
        // even after the native connect had succeeded.
        onConnected(device);
      } catch (error) {
        if (!alive.current || current !== attempt.current) return;
        dispatch({ type: "failed", message: connectErrorMessage(error) });
      }
    },
    [connectQr, onConnected, releaseCamera],
  );

  /** Join the receiver's hotspot, then run the pinned-TLS connect. */
  const joinAndConnect = useCallback(async () => {
    const content = scan.content;
    const ssid = scan.ssid;
    if (!content || !ssid) return;
    dispatch({ type: "joining", content });
    const current = ++attempt.current;
    try {
      await joinHotspot(ssid, scan.password ?? "");
      if (!alive.current || current !== attempt.current) return;
      console.info("[fling] joined hotspot", { ssid });
      // runConnect starts a fresh attempt; the network is up at this point.
      void runConnect(content);
    } catch (error) {
      if (!alive.current) return;
      dispatch({ type: "failed", message: connectErrorMessage(error) });
    }
  }, [joinHotspot, runConnect, scan.content, scan.password, scan.ssid]);

  const startScan = useCallback(async () => {
    const current = ++attempt.current;
    dispatch({ type: "start" });
    // Loop instead of recursing: a code that is valid QR but not a Fling code
    // restarts the camera and keeps scanning (with a non-blocking toast).
    for (;;) {
      const outcome = await scanQr();
      if (!alive.current || current !== attempt.current) return;
      if (outcome.kind === "decoded") {
        const parsed = parseQrPayload(outcome.content);
        if (!parsed.ok) {
          toast(parsed.error, "danger");
          continue;
        }
        if (parsed.payload.ssid) {
          // The receiver made its own hotspot: stop the camera, explain, and
          // join only after the user agrees.
          void releaseCamera();
          dispatch({
            type: "hotspot",
            content: outcome.content,
            ssid: parsed.payload.ssid,
            password: parsed.payload.password,
          });
          return;
        }
        void runConnect(outcome.content);
        return;
      }
      if (outcome.kind === "cancelled") {
        dispatch({ type: "cancelled" });
        close();
        return;
      }
      if (outcome.kind === "denied") {
        dispatch({ type: "permission-denied" });
        return;
      }
      if (outcome.kind === "unavailable") {
        dispatch({
          type: "camera-unavailable",
          message: "QR scanning is only available in the Android app",
        });
        return;
      }
      dispatch({
        type: "camera-unavailable",
        message: connectErrorMessage(outcome.message),
      });
      return;
    }
  }, [close, releaseCamera, runConnect, scanQr, toast]);

  // Log every transition so a stuck scan is diagnosable from logcat.
  useEffect(() => {
    console.debug("[fling] scanner state", {
      state: scan.state,
      alias: scan.alias,
      error: scan.error,
    });
  }, [scan.state, scan.alias, scan.error]);

  // Kick off the first attempt.
  useEffect(() => {
    alive.current = true;
    void startScan();
    return () => {
      alive.current = false;
      void releaseCamera();
    };
  }, [releaseCamera, startScan]);

  // Backgrounding or locking the screen must release the camera: Android keeps
  // the device locked to whoever holds it, so leaving it open breaks every
  // later scan until the process restarts.
  useEffect(() => {
    const onHidden = () => {
      if (document.visibilityState !== "hidden") return;
      if (
        scan.state !== "scanning" &&
        scan.state !== "decoded" &&
        scan.state !== "hotspot"
      ) {
        return;
      }
      void releaseCamera();
      dispatch({ type: "cancelled" });
    };
    document.addEventListener("visibilitychange", onHidden);
    return () => document.removeEventListener("visibilitychange", onHidden);
  }, [releaseCamera, scan.state]);

  const retry = useCallback(() => {
    if (scan.content) {
      void runConnect(scan.content);
      return;
    }
    void startScan();
  }, [runConnect, scan.content, startScan]);

  return (
    <ScannerOverlay
      scan={scan}
      myCode={myCode}
      onCancel={() => void close()}
      onRetry={retry}
      onJoinHotspot={() => void joinAndConnect()}
      onOpenSettings={() => void openCameraSettings()}
    />
  );
}
