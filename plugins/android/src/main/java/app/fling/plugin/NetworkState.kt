package app.fling.plugin

import android.content.Context
import android.content.Intent
import android.location.LocationManager
import android.net.wifi.WifiManager
import android.os.Build
import android.provider.Settings
import android.util.Log

/**
 * Checks the device states Fling depends on and, when asked, opens the exact
 * system panel the user must change.
 *
 * Android 12+ will not let an app toggle Wi-Fi or location, and Wi-Fi scanning
 * (including the hotspot scan behind `WifiNetworkSpecifier`) is disabled while
 * location services are off. The app can only send the user to the right panel.
 */
class NetworkState(private val context: Context, private val hotspot: HotspotManager) {

    data class Snapshot(
        val wifiEnabled: Boolean,
        val locationEnabled: Boolean,
        val hotspotActive: Boolean,
        val prompted: Boolean,
    )

    /**
     * `mode` is "send" (joining a receiver, so a device hotspot is in the way)
     * or "receive" (Fling may open its own hotspot, so only location matters).
     */
    fun check(mode: String, prompt: Boolean): Snapshot {
        val wifiEnabled = wifiEnabled()
        val locationEnabled = locationEnabled()
        val hotspotActive = hotspotActive()
        var prompted = false

        if (prompt) {
            // One panel per call: stacking intents means the user only ever
            // sees the last one, and the next tap re-checks the remaining state.
            val intent = when {
                mode == "receive" && !locationEnabled -> locationIntent()
                !wifiEnabled -> wifiIntent()
                mode != "receive" && hotspotActive -> internetIntent()
                !locationEnabled -> locationIntent()
                else -> null
            }
            if (intent != null) {
                runCatching { context.startActivity(intent) }
                    .onSuccess {
                        prompted = true
                        Log.i(TAG, "opened network settings panel for mode=$mode")
                    }
                    .onFailure { Log.w(TAG, "could not open network settings panel", it) }
            }
        }

        Log.i(
            TAG,
            "network state mode=$mode wifi=$wifiEnabled location=$locationEnabled " +
                "hotspot=$hotspotActive prompted=$prompted",
        )
        return Snapshot(wifiEnabled, locationEnabled, hotspotActive, prompted)
    }

    @Suppress("DEPRECATION")
    private fun wifiEnabled(): Boolean {
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE)
            as? WifiManager ?: return false
        return runCatching { wifi.isWifiEnabled }.getOrDefault(false)
    }

    private fun locationEnabled(): Boolean {
        val manager = context.applicationContext.getSystemService(Context.LOCATION_SERVICE)
            as? LocationManager ?: return false
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                manager.isLocationEnabled
            } else {
                manager.isProviderEnabled(LocationManager.GPS_PROVIDER) ||
                    manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)
            }
        }.getOrDefault(false)
    }

    /**
     * Our own LocalOnlyHotspot reservation plus the platform's hidden
     * `isWifiApEnabled` (still present on most OEM builds), so a hotspot the
     * user enabled from Quick Settings is detected too.
     */
    @Suppress("DEPRECATION")
    private fun hotspotActive(): Boolean {
        if (hotspot.isRunning()) return true
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE)
            as? WifiManager ?: return false
        return runCatching {
            val method = wifi.javaClass.getMethod("isWifiApEnabled")
            method.invoke(wifi) as? Boolean ?: false
        }.getOrDefault(false)
    }

    private fun wifiIntent(): Intent =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            Intent(Settings.Panel.ACTION_WIFI)
        } else {
            @Suppress("DEPRECATION")
            Intent(Settings.ACTION_WIFI_SETTINGS)
        }

    private fun internetIntent(): Intent =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            Intent(Settings.Panel.ACTION_INTERNET_CONNECTIVITY)
        } else {
            @Suppress("DEPRECATION")
            Intent(Settings.ACTION_WIRELESS_SETTINGS)
        }

    private fun locationIntent(): Intent = Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)

    private companion object {
        const val TAG = "FlingConnection"
    }
}
