package app.fling.plugin

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSpecifier
import android.os.Handler
import android.os.Looper

/**
 * Joins a Fling hotspot with [WifiNetworkSpecifier].
 *
 * `bindProcessToNetwork` is intentionally *not* used: the core binds its own
 * sockets, and a process-wide bind would break the user's other apps.
 *
 * Not compiled in this repository (no Android SDK available).
 */
class WifiJoiner(private val context: Context) {

    sealed class Result {
        data class Joined(val network: Network) : Result()
        data class Failed(val reason: String) : Result()
    }

    private val connectivity =
        context.applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE)
            as? ConnectivityManager

    private var callback: ConnectivityManager.NetworkCallback? = null

    /** Requests a network matching [ssid]/[password]; replaces any previous request. */
    fun join(ssid: String, password: String, timeoutMs: Long = 30_000, onResult: (Result) -> Unit) {
        leave()
        val manager = connectivity ?: return onResult(Result.Failed("no connectivity service"))
        if (ssid.isBlank()) return onResult(Result.Failed("empty SSID"))

        val specifier = WifiNetworkSpecifier.Builder()
            .setSsid(ssid)
            .apply { if (password.isNotEmpty()) setWpa2Passphrase(password) }
            .build()

        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .setNetworkSpecifier(specifier)
            .build()

        val main = Handler(Looper.getMainLooper())
        val timedOut = booleanArrayOf(false)

        val networkCallback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                main.removeCallbacksAndMessages(null)
                onResult(Result.Joined(network))
            }

            override fun onUnavailable() {
                main.removeCallbacksAndMessages(null)
                onResult(Result.Failed("device rejected the connection"))
            }

            override fun onLost(network: Network) {
                if (!timedOut[0]) {
                    onResult(Result.Failed("connection lost"))
                }
            }
        }

        callback = networkCallback
        runCatching { manager.requestNetwork(request, networkCallback, timeoutMs.toInt()) }
            .onFailure { err ->
                callback = null
                return@onFailure onResult(Result.Failed(err.message ?: "request failed"))
            }

        main.postDelayed({
            if (callback === networkCallback) {
                timedOut[0] = true
                leave()
                onResult(Result.Failed("timed out joining $ssid"))
            }
        }, timeoutMs)
    }

    /** Release the request; Android may then rejoin the user's normal network. */
    fun leave() {
        val cb = callback ?: return
        callback = null
        runCatching { connectivity?.unregisterNetworkCallback(cb) }
    }
}
