package app.fling.desktop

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
