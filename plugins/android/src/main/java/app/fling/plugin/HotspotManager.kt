package app.fling.plugin

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import androidx.core.content.ContextCompat
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Wraps [WifiManager.LocalOnlyHotspotReservation].
 *
 * Not compiled in this repository (no Android SDK available) — see
 * `plugins/android/README.md`.
 */
class HotspotManager(private val context: Context) {

    sealed class Result {
        data class Started(val ssid: String, val password: String) : Result()
        data class Failed(val reason: String) : Result()
        object Unsupported : Result()
    }

    private var reservation: WifiManager.LocalOnlyHotspotReservation? = null
    private val starting = AtomicBoolean(false)

    private val wifi: WifiManager?
        get() = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager

    fun hasPermission(): Boolean {
        val fine = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.ACCESS_FINE_LOCATION,
        ) == PackageManager.PERMISSION_GRANTED
        val nearby = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.NEARBY_WIFI_DEVICES,
            ) == PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
        return fine && nearby
    }

    /** Must be called on the main thread. Callback receives [Result]. */
    @SuppressLint("MissingPermission")
    fun start(onResult: (Result) -> Unit) {
        val manager = wifi ?: return onResult(Result.Unsupported)
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI)) {
            return onResult(Result.Unsupported)
        }
        if (!hasPermission()) {
            return onResult(Result.Failed("missing nearby-wifi permission"))
        }
        if (reservation != null) {
            return onResult(Result.Failed("hotspot already running"))
        }
        if (!starting.compareAndSet(false, true)) {
            return onResult(Result.Failed("hotspot start already in progress"))
        }
        runCatching {
            manager.startLocalOnlyHotspot(
                object : WifiManager.LocalOnlyHotspotCallback() {
                    override fun onStarted(active: WifiManager.LocalOnlyHotspotReservation) {
                        starting.set(false)
                        reservation = active
                        val config = active.wifiConfiguration
                        val ssid = config?.SSID?.trim('"') ?: ""
                        val password = config?.preSharedKey?.trim('"') ?: ""
                        if (ssid.isEmpty()) {
                            active.close()
                            reservation = null
                            onResult(Result.Failed("OS returned no SSID"))
                        } else {
                            onResult(Result.Started(ssid, password))
                        }
                    }

                    override fun onStopped() {
                        starting.set(false)
                        reservation = null
                    }

                    override fun onFailed(reason: Int) {
                        starting.set(false)
                        reservation = null
                        onResult(Result.Failed("LocalOnlyHotspot error $reason"))
                    }
                },
                null,
            )
        }.onFailure { err ->
            starting.set(false)
            onResult(Result.Failed(err.message ?: err.javaClass.simpleName))
        }
    }

    /** Always call when the QR sheet closes: the OS keeps the AP otherwise. */
    fun stop() {
        runCatching { reservation?.close() }
        reservation = null
        starting.set(false)
    }
}
