package app.fling.plugin

import android.app.Activity
import android.media.MediaScannerConnection
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * Tauri v2 bridge for hotspot creation, joining and media scanning.
 *
 * Commands:
 * * `startHotspot` → `{ ssid, password, hostIp }` or a rejection
 * * `stopHotspot`
 * * `joinNetwork { ssid, password }`
 * * `leaveNetwork`
 * * `scanMediaFile { path }`
 * * `connectionState` → `{ joinedSsid, lastError }`
 *
 * The Rust core owns the protocol; this plugin only touches platform APIs that
 * are unavailable from native code. File bytes never cross this bridge.
 */
@TauriPlugin
class FlingConnectionPlugin(private val activity: Activity) : Plugin(activity) {

    private val hotspot = HotspotManager(activity)
    private val joiner = WifiJoiner(activity)
    private val networkState = NetworkState(activity, hotspot)
    private var lastError: String? = null
    private var joinedSsid: String? = null

    @Command
    fun startHotspot(invoke: Invoke) {
        activity.runOnUiThread {
            hotspot.start { result ->
                when (result) {
                    is HotspotManager.Result.Started -> {
                        lastError = null
                        invoke.resolve(JSObject().apply {
                            put("ssid", result.ssid)
                            put("password", result.password)
                            put("hostIp", result.hostIp)
                        })
                    }

                    is HotspotManager.Result.Failed -> {
                        lastError = result.reason
                        invoke.reject(result.reason)
                    }

                    HotspotManager.Result.Unsupported -> {
                        lastError = "hotspot not supported on this device"
                        invoke.reject(lastError)
                    }
                }
            }
        }
    }

    @Command
    fun stopHotspot(invoke: Invoke) {
        hotspot.stop()
        joiner.leave()
        joinedSsid = null
        invoke.resolve()
    }

    @Command
    fun joinNetwork(invoke: Invoke) {
        val args = invoke.parseArgs(JoinArgs::class.java)
        val ssid = args.ssid
        val password = args.password ?: ""
        joiner.join(ssid, password) { result ->
            when (result) {
                is WifiJoiner.Result.Joined -> {
                    joinedSsid = ssid
                    lastError = null
                    invoke.resolve(JSObject().apply { put("ssid", ssid) })
                }

                is WifiJoiner.Result.Failed -> {
                    lastError = result.reason
                    invoke.reject(result.reason)
                }
            }
        }
    }

    @Command
    fun leaveNetwork(invoke: Invoke) {
        joiner.leave()
        joinedSsid = null
        invoke.resolve()
    }

    /**
     * Ask Android to index a file Fling just wrote. Without this a photo sits
     * in Download/Fling until the next media rescan, so the gallery looks empty.
     */
    @Command
    fun scanMediaFile(invoke: Invoke) {
        val args = invoke.parseArgs(ScanArgs::class.java)
        val path = args.path
        if (path.isNullOrBlank()) {
            invoke.reject("missing path")
            return
        }
        Log.i(TAG, "MediaScannerConnection.scanFile($path)")
        MediaScannerConnection.scanFile(activity, arrayOf(path), null) { _, uri ->
            Log.i(TAG, "MediaScanner indexed $path -> $uri")
        }
        invoke.resolve(JSObject().apply { put("path", path) })
    }

    /** Current access-point address, re-read after the AP interface settles. */
    @Command
    fun hotspotAddress(invoke: Invoke) {
        val ip = hotspot.address()
        Log.i(TAG, "hotspotAddress -> $ip")
        invoke.resolve(JSObject().apply {
            put("hostIp", ip)
            put("running", hotspot.isRunning())
        })
    }

    /** Gateway of the hotspot this phone joined, i.e. the receiver's address. */
    @Command
    fun networkGateway(invoke: Invoke) {
        val ip = joiner.gatewayIp()
        Log.i(TAG, "networkGateway -> $ip")
        invoke.resolve(JSObject().apply { put("hostIp", ip) })
    }

    /**
     * Android 12+ blocks programmatic Wi-Fi/location changes; report the state
     * and optionally open the matching system panel. `mode` is "send" or
     * "receive" because a hotspot is expected while receiving.
     */
    @Command
    fun checkNetworkState(invoke: Invoke) {
        val args = invoke.parseArgs(NetworkStateArgs::class.java)
        activity.runOnUiThread {
            val snapshot = networkState.check(args.mode ?: "send", args.prompt)
            invoke.resolve(JSObject().apply {
                put("wifiEnabled", snapshot.wifiEnabled)
                put("locationEnabled", snapshot.locationEnabled)
                put("hotspotActive", snapshot.hotspotActive)
                put("prompted", snapshot.prompted)
            })
        }
    }

    @Command
    fun connectionState(invoke: Invoke) {
        invoke.resolve(JSObject().apply {
            put("joinedSsid", joinedSsid ?: "")
            put("lastError", lastError ?: "")
        })
    }

    override fun onDestroy() {
        hotspot.stop()
        joiner.leave()
        super.onDestroy()
    }

    private class JoinArgs {
        var ssid: String = ""
        var password: String? = null
    }

    private class ScanArgs {
        var path: String? = null
    }

    private class NetworkStateArgs {
        var mode: String? = null
        var prompt: Boolean = true
    }

    private companion object {
        const val TAG = "FlingConnection"
    }
}
