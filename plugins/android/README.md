# Fling Android plugin

Kotlin plugin for hotspot creation, QR joining, media scanning, media indexing,
share intents and the foreground transfer service.

> **Build status: compiled into the app.** `FlingConnectionPlugin`,
> `HotspotManager`, `WifiJoiner` and `MediaIndex` are copied into
> `apps/tauri/src-tauri/gen/android/app/src/main/java/app/fling/plugin/` by
> `scripts/patch-android.sh` and are built by `:app:assembleRelease`. Rust
> registers the plugin through Tauri's mobile plugin handle. On-device flows
> (hotspot creation, joining, the gallery scan) are still **not verified on
> hardware** in this repository.

## Modules

| File | Purpose |
| --- | --- |
| `FlingConnectionPlugin.kt` | Tauri v2 `Plugin` exposing `startHotspot`, `stopHotspot`, `joinNetwork`, `leaveNetwork`, `scanMediaFile`, `connectionState`. |
| `HotspotManager.kt` | `LocalOnlyHotspot` reservation → SSID/password, plus teardown. |
| `WifiJoiner.kt` | `WifiNetworkSpecifier` request to join a Fling hotspot, with timeout. |
| `MediaIndex.kt` | `MediaStore` query for images/video/audio, paged and permission-gated. |
| `ShareActivity.kt` | Receives `ACTION_SEND`/`ACTION_SEND_MULTIPLE` and hands URIs to the Rust core. |
| `TransferService.kt` | Foreground service (`dataSync`) keeping receives alive when the app is backgrounded. |

## Host wiring

Rust registers the plugin, so `MainActivity` does not need a `registerPlugin`
call:

```rust
app.handle().plugin(android::plugin())?;
// → api.register_android_plugin("app.fling.plugin", "FlingConnectionPlugin")
```

The app manifest declares:

* `ACCESS_FINE_LOCATION` (LocalOnlyHotspot on API < 33 needs it)
* `NEARBY_WIFI_DEVICES` (API 33+, `neverForLocation` is **not** set: the
  hotspot API needs location on some OEM builds)
* `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE`, `ACCESS_NETWORK_STATE`, `INTERNET`
* `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC`, `POST_NOTIFICATIONS`
* `READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`, `READ_MEDIA_AUDIO` (API 33+),
  `READ_EXTERNAL_STORAGE` capped at API 32

No location is ever read for its own sake; Fling does not use location
services, analytics or the network beyond the local subnet.

## LocalOnlyHotspot caveats

* The OS owns the access point: SSID and password are generated each start and
  the reservation must be closed to free the radio.
* Starting a hotspot can fail with `ERROR_GENERIC` if tethering is off, another
  hotspot is active, or the carrier forbids it. The Rust `ConnectionFlow`
  handles this by falling back to shared Wi-Fi.
* On Android 13+ `startLocalOnlyHotspot` is deprecated in favour of
  `SoftApConfiguration`; keep the callback path for now and add the new API
  when the minimum SDK is raised.

## Verifying on a device

```bash
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell dumpsys wifi | grep -i "local only"
adb logcat -s FlingConnection
```

Not run here. See `docs/reports/stage-3-report.md` for the honest status.
