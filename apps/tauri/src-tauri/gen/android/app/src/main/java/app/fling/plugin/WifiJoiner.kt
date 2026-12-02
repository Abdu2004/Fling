package app.fling.plugin

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSpecifier
import android.os.Handler
import android.os.Looper
import android.util.Log

/**
 * Joins a Fling hotspot with [WifiNetworkSpecifier].
 *
 * The app process is bound to the joined network while the request is alive:
 * Android otherwise keeps routing sockets over mobile data, which is exactly
 * the cross-network case this exists for. [leave] unbinds and returns the
 * process to the user's normal network.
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
    private var settled = false

    /** Requests a network matching [ssid]/[password]; replaces any previous request. */
    fun join(ssid: String, password: String, timeoutMs: Long = 30_000, onResult: (Result) -> Unit) {
        leave()
        val manager = connectivity ?: return onResult(Result.Failed("no connectivity service"))
        if (ssid.isBlank()) return onResult(Result.Failed("empty SSID"))
        settled = false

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

        val networkCallback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                main.removeCallbacksAndMessages(null)
                if (settled) return
                settled = true
                // Route this app's sockets over the hotspot so the Rust core
                // can reach 192.168.43.1 while mobile data is still up.
                val bound = manager.bindProcessToNetwork(network)
                Log.i(TAG, "joined hotspot ssid=$ssid bound=$bound")
                onResult(Result.Joined(network))
            }

            override fun onUnavailable() {
                main.removeCallbacksAndMessages(null)
                if (settled) return
                settled = true
                Log.w(TAG, "hotspot rejected the join for ssid=$ssid")
                onResult(Result.Failed("device rejected the connection"))
            }

            override fun onLost(network: Network) {
                if (!settled) {
                    Log.w(TAG, "hotspot network lost while joining ssid=$ssid")
                    onResult(Result.Failed("connection lost"))
                } else {
                    Log.i(TAG, "hotspot network lost ssid=$ssid")
                }
            }
        }

        callback = networkCallback
        Log.i(TAG, "requesting hotspot join ssid=$ssid")
        runCatching { manager.requestNetwork(request, networkCallback, timeoutMs.toInt()) }
            .onFailure { err ->
                Log.e(TAG, "requestNetwork threw", err)
                callback = null
                settled = true
                return@onFailure onResult(Result.Failed(err.message ?: "request failed"))
            }

        main.postDelayed({
            if (callback === networkCallback && !settled) {
                settled = true
                Log.w(TAG, "timed out joining hotspot ssid=$ssid")
                leave()
                onResult(Result.Failed("timed out joining $ssid"))
            }
        }, timeoutMs)
    }

    /** Release the request and unbind, so normal networking resumes. */
    fun leave() {
        val cb = callback ?: run {
            connectivity?.bindProcessToNetwork(null)
            return
        }
        callback = null
        settled = true
        runCatching { connectivity?.unregisterNetworkCallback(cb) }
        runCatching { connectivity?.bindProcessToNetwork(null) }
        Log.i(TAG, "left hotspot network")
    }

    private companion object {
        const val TAG = "FlingConnection"
    }
}
