#!/usr/bin/env bash
# Re-apply the Android Gradle/manifest edits Fling needs, idempotently.
#
# `gen/android` is tracked in git, so on a normal checkout there is nothing to
# do here. This script exists for the cases where the project is regenerated:
#
#   npx @tauri-apps/cli@^2 android init      # rewrites gen/android from scratch
#
# A regenerated project has no ML Kit dependency, no release signing config and
# no CAMERA/CHANGE_WIFI_MULTICAST_STATE permissions, which produced release APKs
# that crashed with NoClassDefFoundError the moment the scanner opened. Running
# this script (and the verify step it performs) restores the tracked state.
#
# Usage:
#   scripts/patch-android.sh            # patch + verify dependencies
#   scripts/patch-android.sh --no-verify
#
# Exit codes: 0 ok, 1 unpatched/verification failed.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT/apps/tauri/src-tauri/gen/android"
APP_DIR="$ANDROID_DIR/app"
GRADLE="$APP_DIR/build.gradle.kts"
MANIFEST="$APP_DIR/src/main/AndroidManifest.xml"
PROGUARD="$APP_DIR/proguard-rules.pro"
ACTIVITY="$APP_DIR/src/main/java/app/fling/desktop/MainActivity.kt"
VERIFY=1

for arg in "$@"; do
  case "$arg" in
    --no-verify) VERIFY=0 ;;
    -h | --help)
      sed -n '2,26p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "patch-android: unknown argument '$arg'" >&2
      exit 1
      ;;
  esac
done

if [[ ! -f "$GRADLE" ]]; then
  echo "patch-android: $GRADLE not found. Run 'npx @tauri-apps/cli@^2 android init' first." >&2
  exit 1
fi

changed=0
note() { echo "patch-android: $*"; }

# ---------------------------------------------------------------------------
# 1. build.gradle.kts: ML Kit barcode model + release signing with the debug key
# ---------------------------------------------------------------------------
if ! grep -q 'com.google.mlkit:barcode-scanning' "$GRADLE"; then
  if grep -q '^dependencies {' "$GRADLE"; then
    python3 - "$GRADLE" <<'PY'
import sys

path = sys.argv[1]
text = open(path).read()
dep = '''dependencies {
    // Bundled ML Kit model: without it scan() throws NoClassDefFoundError in a
    // release build (the model is not downloaded from Play services).
    implementation("com.google.mlkit:barcode-scanning:17.3.0")
'''
text = text.replace('dependencies {\n', dep, 1)
open(path, 'w').write(text)
PY
    note "added com.google.mlkit:barcode-scanning to $GRADLE"
    changed=1
  else
    echo "patch-android: no 'dependencies {' block in $GRADLE" >&2
    exit 1
  fi
else
  note "ML Kit barcode dependency already present"
fi

if ! grep -q 'signingConfig = signingConfigs.getByName("debug")' "$GRADLE"; then
  python3 - "$GRADLE" <<'PY'
import re
import sys

path = sys.argv[1]
text = open(path).read()
match = re.search(r'getByName\("release"\) \{', text)
if not match:
    sys.exit("patch-android: release build type not found")
insert_at = match.end()
block = '''
            // Signed with the debug key so release APKs install in place over
            // earlier builds. Replace with a real keystore for store
            // distribution.
            signingConfig = signingConfigs.getByName("debug")
'''
text = text[:insert_at] + block + text[insert_at:]
open(path, 'w').write(text)
PY
  note "added debug-key signing to the release build type"
  changed=1
else
  note "release signing config already present"
fi

# ---------------------------------------------------------------------------
# 2. Manifest: camera + multicast permissions
# ---------------------------------------------------------------------------
add_permission() {
  local name="$1" reason="$2"
  if grep -q "android:name=\"android.permission.$name\"" "$MANIFEST"; then
    note "permission $name already declared"
    return
  fi
  python3 - "$MANIFEST" "$name" "$reason" <<'PY'
import sys

path, name, reason = sys.argv[1:4]
text = open(path).read()
line = f'    <uses-permission android:name="android.permission.{name}" />\n'
anchor = '    <uses-permission android:name="android.permission.INTERNET" />\n'
if anchor in text:
    text = text.replace(anchor, anchor + line, 1)
else:
    text = text.replace('<manifest', '<manifest', 1)
    close = text.index('>') + 1
    text = text[:close] + '\n' + line + text[close:]
open(path, 'w').write(text)
PY
  note "declared $name ($reason)"
  changed=1
}

add_permission CAMERA "QR scanning"
add_permission ACCESS_WIFI_STATE "MulticastLock needs the Wi-Fi service"
add_permission CHANGE_WIFI_MULTICAST_STATE "receive announcements from peers (Android drops incoming broadcast without it)"
add_permission READ_EXTERNAL_STORAGE "read from the in-app file browser on Android 12 and older"
add_permission READ_MEDIA_IMAGES "browse photos on Android 13+"
add_permission READ_MEDIA_VIDEO "browse videos on Android 13+"
add_permission CHANGE_WIFI_STATE "create and join the private hotspot"
add_permission ACCESS_NETWORK_STATE "inspect the joined hotspot network"
add_permission CHANGE_NETWORK_STATE "route app traffic over the joined hotspot"
add_permission ACCESS_FINE_LOCATION "LocalOnlyHotspot on Android 12 and older"
add_permission NEARBY_WIFI_DEVICES "LocalOnlyHotspot and Wi-Fi join on Android 13+"

# Writing to public Download/Fling only needs storage permission up to Android 9.
if ! grep -q 'WRITE_EXTERNAL_STORAGE' "$MANIFEST"; then
  python3 - "$MANIFEST" <<'PYEOF'
import sys

path = sys.argv[1]
text = open(path).read()
line = (
    '    <uses-permission\n'
    '        android:name="android.permission.WRITE_EXTERNAL_STORAGE"\n'
    '        android:maxSdkVersion="28" />\n'
)
anchor = '    <uses-permission android:name="android.permission.INTERNET" />\n'
text = text.replace(anchor, anchor + line, 1)
open(path, 'w').write(text)
PYEOF
  note "declared WRITE_EXTERNAL_STORAGE (maxSdk 28)"
  changed=1
fi

# Direct file-path writes into Download need legacy storage on Android 10.
if ! grep -q 'requestLegacyExternalStorage' "$MANIFEST"; then
  python3 - "$MANIFEST" <<'PYEOF'
import sys

path = sys.argv[1]
text = open(path).read()
text = text.replace(
    '<application\n',
    '<application\n        android:requestLegacyExternalStorage="true"\n',
    1,
)
open(path, 'w').write(text)
PYEOF
  note "enabled requestLegacyExternalStorage for Android 10"
  changed=1
fi

# ---------------------------------------------------------------------------
# 3b. Kotlin plugin: hotspot + Wi-Fi join + media scan
# ---------------------------------------------------------------------------
PLUGIN_SRC="$ROOT/plugins/android/src/main/java/app/fling/plugin"
PLUGIN_DST="$APP_DIR/src/main/java/app/fling/plugin"
if [[ -d "$PLUGIN_SRC" ]]; then
  mkdir -p "$PLUGIN_DST"
  for file in FlingConnectionPlugin.kt HotspotManager.kt WifiJoiner.kt NetworkState.kt MediaIndex.kt; do
    if [[ -f "$PLUGIN_SRC/$file" ]] && ! cmp -s "$PLUGIN_SRC/$file" "$PLUGIN_DST/$file"; then
      cp "$PLUGIN_SRC/$file" "$PLUGIN_DST/$file"
      note "copied $file into the Android app"
      changed=1
    fi
  done
fi

# ---------------------------------------------------------------------------
# 3. MainActivity: hold WifiManager.MulticastLock while the app is foregrounded
# ---------------------------------------------------------------------------
if ! grep -q 'MulticastLock' "$ACTIVITY"; then
  python3 - "$ACTIVITY" <<'PY'
import sys

path = sys.argv[1]
text = open(path).read()
body = '''package app.fling.desktop

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  private var multicastLock: WifiManager.MulticastLock? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    requestStorageAccessOnce()
    requestHotspotAccessOnce()
  }

  /**
   * `LocalOnlyHotspot` and `WifiNetworkSpecifier` need fine location on
   * Android 12 and older, and nearby-Wi-Fi on 13+. Ask once per install; a
   * denial falls back to shared Wi-Fi instead of blocking receiving.
   */
  private fun requestHotspotAccessOnce() {
    val prefs = getSharedPreferences("fling", MODE_PRIVATE)
    if (prefs.getBoolean("asked_hotspot", false)) return
    prefs.edit().putBoolean("asked_hotspot", true).apply()
    val wanted =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        arrayOf(
          Manifest.permission.NEARBY_WIFI_DEVICES,
          Manifest.permission.ACCESS_FINE_LOCATION,
        )
      } else {
        arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
      }
    val missing = wanted.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
    if (missing.isNotEmpty()) requestPermissions(missing.toTypedArray(), 4343)
  }

  /**
   * The in-app file browser reads shared storage directly. Android 13+ splits
   * that into per-media-type permissions, and older releases use
   * READ_EXTERNAL_STORAGE; both must be granted at runtime (declaring them in
   * the manifest only is not enough), otherwise the Files screen finds no
   * photos or media at all. Ask once per install and let a denial stand.
   */
  private fun requestStorageAccessOnce() {
    val prefs = getSharedPreferences("fling", MODE_PRIVATE)
    if (prefs.getBoolean("asked_storage", false)) return
    prefs.edit().putBoolean("asked_storage", true).apply()
    val wanted =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        arrayOf(
          Manifest.permission.READ_MEDIA_IMAGES,
          Manifest.permission.READ_MEDIA_VIDEO,
          Manifest.permission.READ_MEDIA_AUDIO,
        )
      } else {
        arrayOf(
          Manifest.permission.READ_EXTERNAL_STORAGE,
          Manifest.permission.WRITE_EXTERNAL_STORAGE,
        )
      }
    val missing = wanted.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
    if (missing.isNotEmpty()) requestPermissions(missing.toTypedArray(), 4242)
  }

  /**
   * Android silently drops incoming broadcast/multicast packets unless the app
   * holds a MulticastLock, which is why two phones on the same Wi-Fi never saw
   * each other's discovery announcements while sending worked fine.
   */
  override fun onResume() {
    super.onResume()
    if (multicastLock == null) {
      val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
      multicastLock =
        wifi?.createMulticastLock("fling-discovery")?.apply {
          setReferenceCounted(false)
          acquire()
        }
    }
  }

  override fun onPause() {
    multicastLock?.let { lock ->
      if (lock.isHeld) lock.release()
    }
    multicastLock = null
    super.onPause()
  }
}
'''
open(path, 'w').write(body)
PY
  note "wrote MulticastLock into MainActivity.kt"
  changed=1
else
  note "MulticastLock already present in MainActivity.kt"
fi

# ---------------------------------------------------------------------------
# 4. ProGuard: keep the ML Kit / CameraX surface used through reflection
# ---------------------------------------------------------------------------
if ! grep -q 'mlkit' "$PROGUARD"; then
  cat >>"$PROGUARD" <<'EOF'

# --- Fling: ML Kit barcode scanning + CameraX ---------------------------------
# The scanner is invoked through reflection/JNI and the barcode model is loaded
# by class name, so R8 must not rename or strip any of it. Without these rules a
# minified release APK crashes with NoClassDefFoundError when scanning starts.
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.internal.mlkit_vision_barcode.** { *; }
-keep class com.google.android.gms.internal.mlkit_common.** { *; }
-keep class com.google.mlkit.vision.barcode.** { *; }
-keep class com.google.mlkit.common.** { *; }
-dontwarn com.google.mlkit.**
-dontwarn com.google.android.gms.internal.mlkit_**

-keep class androidx.camera.** { *; }
-dontwarn androidx.camera.**

-keep class app.tauri.barcodescanner.** { *; }
-dontwarn app.tauri.barcodescanner.**

# Fling's own mobile plugin is loaded by class name from Rust and its
# @Command methods are discovered by reflection, so R8 must not rename or
# remove any of it.
-keep class app.fling.plugin.** { *; }
-keepclassmembers class app.fling.plugin.** {
    @app.tauri.annotation.Command <methods>;
}
-dontwarn app.fling.plugin.**

# Native methods and annotations used by Tauri/Wry.
-keepclasseswithmembernames class * { native <methods>; }
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod
EOF
  note "appended ML Kit/CameraX keep rules to proguard-rules.pro"
  changed=1
else
  note "ML Kit keep rules already present"
fi

# ---------------------------------------------------------------------------
# 5. Verify the dependency actually resolves for the release variant
# ---------------------------------------------------------------------------
if [[ $VERIFY -eq 1 && $changed -eq 0 ]]; then
  note "already patched; verifying dependency resolution"
fi

if [[ $VERIFY -eq 1 ]]; then
  if [[ ! -x "$ANDROID_DIR/gradlew" ]]; then
    echo "patch-android: no gradle wrapper; skipping dependency verification" >&2
  else
    # The project splits release by ABI (arm64Release, x86Release, ...), so the
    # configuration name differs from a plain `releaseRuntimeClasspath`.
    config="arm64ReleaseRuntimeClasspath"
    if ! (cd "$ANDROID_DIR" && ./gradlew -q :app:dependencies --configuration "$config" >/tmp/fling-android-deps.txt 2>&1); then
      if grep -q "configuration '$config' not found" /tmp/fling-android-deps.txt; then
        config="releaseRuntimeClasspath"
        (cd "$ANDROID_DIR" && ./gradlew -q :app:dependencies --configuration "$config" >/tmp/fling-android-deps.txt 2>&1) || true
      fi
    fi
    if ! grep -q 'com.google.mlkit:barcode-scanning' /tmp/fling-android-deps.txt; then
      echo "patch-android: FAILED - com.google.mlkit:barcode-scanning is not in $config." >&2
      echo "patch-android: the release APK would crash on scan. Resolved dependencies:" >&2
      tail -40 /tmp/fling-android-deps.txt >&2 || true
      exit 1
    fi
    note "verified com.google.mlkit:barcode-scanning is in $config"
  fi
fi

if [[ $changed -eq 1 ]]; then
  note "patched; re-run with --no-verify to skip the dependency check"
else
  note "nothing to do"
fi
