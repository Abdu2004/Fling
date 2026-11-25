# Fling Android plugin

Kotlin scaffolding for hotspot creation, QR joining, media indexing, share
intents and the foreground transfer service.

> **Build status: not compiled.** This repository was developed on a Linux
> host without `ANDROID_HOME`, the Android SDK, the NDK, Gradle or a Tauri
> Android shell. The code below is reviewed for API correctness but has never
> been through `gradle assembleDebug` or a device. Treat it as a starting
> point, not a shipped plugin.

## Modules

| File | Purpose |
| --- | --- |
| `FlingConnectionPlugin.kt` | Tauri v2 `Plugin` exposing `startHotspot`, `stopHotspot`, `joinNetwork`, `connectionState`. |
| `HotspotManager.kt` | `LocalOnlyHotspot` reservation → SSID/password, plus teardown. |
| `WifiJoiner.kt` | `WifiNetworkSpecifier` request to join a Fling hotspot, with timeout. |
| `MediaIndex.kt` | `MediaStore` query for images/video/audio, paged and permission-gated. |
| `ShareActivity.kt` | Receives `ACTION_SEND`/`ACTION_SEND_MULTIPLE` and hands URIs to the Rust core. |
| `TransferService.kt` | Foreground service (`dataSync`) keeping receives alive when the app is backgrounded. |

## Required host wiring

The Tauri Android project must register the plugin in `MainActivity`:

```kotlin
override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    registerPlugin(FlingConnectionPlugin::class.java)
}
```

and merge the library manifest. The manifest declares:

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
