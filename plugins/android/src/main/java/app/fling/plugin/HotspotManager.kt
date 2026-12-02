package app.fling.plugin

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Wraps [WifiManager.LocalOnlyHotspotReservation].
 *
 * The OS owns the access point: SSID and password are regenerated every start
 * and the reservation must be closed to free the radio.
 */
class HotspotManager(private val context: Context) {

    sealed class Result {
        data class Started(
            val ssid: String,
            val password: String,
            val hostIp: String,
        ) : Result()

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
        Log.i(TAG, "startLocalOnlyHotspot requested")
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
                            Log.w(TAG, "hotspot started without an SSID")
                            onResult(Result.Failed("OS returned no SSID"))
                        } else {
                            val hostIp = localHotspotIp()
                            Log.i(TAG, "hotspot started ssid=$ssid ip=$hostIp")
                            if (hostIp.isEmpty()) {
                                // The AP interface can take a moment to get its
                                // 192.168.43.1 address. Resolve it shortly so
                                // the QR never carries the old Wi-Fi IP.
                                retryHostIp(ssid, 0) { resolved ->
                                    onResult(Result.Started(ssid, password, resolved))
                                }
                            } else {
                                onResult(Result.Started(ssid, password, hostIp))
                            }
                        }
                    }

                    override fun onStopped() {
                        Log.i(TAG, "hotspot stopped by the OS")
                        starting.set(false)
                        reservation = null
                    }

                    override fun onFailed(reason: Int) {
                        Log.w(TAG, "LocalOnlyHotspot failed reason=$reason")
                        starting.set(false)
                        reservation = null
                        onResult(Result.Failed("LocalOnlyHotspot error $reason"))
                    }
                },
                null,
            )
        }.onFailure { err ->
            Log.e(TAG, "startLocalOnlyHotspot threw", err)
            starting.set(false)
            onResult(Result.Failed(err.message ?: err.javaClass.simpleName))
        }
    }

    /**
     * Re-read the access-point address a few times. Starting the hotspot and
     * assigning ap0's IPv4 are not atomic, and an empty address would make the
     * QR fall back to the stale Wi-Fi IP (the client -> host failure).
     */
    private fun retryHostIp(ssid: String, attempt: Int, onResolved: (String) -> Unit) {
        if (attempt >= 10) {
            Log.w(TAG, "hotspot ssid=$ssid has no IPv4 after retries")
            onResolved("")
            return
        }
        android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
            val ip = localHotspotIp()
            if (ip.isNotEmpty()) {
                Log.i(TAG, "hotspot ssid=$ssid resolved ip=$ip after ${attempt + 1} retries")
                onResolved(ip)
            } else {
                retryHostIp(ssid, attempt + 1, onResolved)
            }
        }, 150L)
    }

    /** The access-point address, or an empty string when no hotspot is up. */
    fun address(): String = if (reservation == null) "" else localHotspotIp()

    fun isRunning(): Boolean = reservation != null

    /**
     * The AP address is not exposed by the API. Pick the site-local IPv4 on a
     * Wi-Fi interface; Android's local-only hotspot uses 192.168.43.1.
     */
    private fun localHotspotIp(): String {
        val apCandidates = ArrayList<String>()
        runCatching {
            for (iface in NetworkInterface.getNetworkInterfaces()) {
                if (!iface.isUp || iface.isLoopback) continue
                val name = iface.name.lowercase()
                // Do not accept a generic 192.168.x address here: on devices
                // that keep the Wi-Fi client up while the AP starts, that is
                // the *old* network's IP, and putting it in the QR is what
                // stopped the client from reaching this host.
                val apLike = name.startsWith("ap") ||
                    name.startsWith("swlan") ||
                    name.startsWith("softap") ||
                    name.matches(Regex("wlan[1-9].*"))
                for (address in iface.inetAddresses) {
                    val ip = address as? Inet4Address ?: continue
                    if (!ip.isSiteLocalAddress) continue
                    val text = ip.hostAddress ?: continue
                    if (text.startsWith("192.168.43.")) return text
                    if (apLike) apCandidates += text
                }
            }
        }
        // Empty is a valid answer: the caller retries, and the Rust side falls
        // back to its own interface detection rather than trusting a stale IP.
        return apCandidates.firstOrNull() ?: ""
    }

    /** Always call when the QR sheet closes: the OS keeps the AP otherwise. */
    fun stop() {
        runCatching { reservation?.close() }
        if (reservation != null) Log.i(TAG, "hotspot reservation released")
        reservation = null
        starting.set(false)
    }

    private companion object {
        const val TAG = "FlingConnection"
    }
}
