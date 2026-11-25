package app.fling.plugin

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * Tauri v2 bridge for hotspot creation and joining.
 *
 * Commands:
 * * `startHotspot` → `{ ssid, password }` or `{ error }`
 * * `stopHotspot`
 * * `joinNetwork { ssid, password }`
 * * `connectionState` → `{ hotspot, joined }`
 *
 * Not compiled in this repository (no Android SDK available).
 */
@TauriPlugin
class FlingConnectionPlugin(private val activity: Activity) : Plugin(activity) {

    private val hotspot = HotspotManager(activity)
    private val joiner = WifiJoiner(activity)
    private var lastError: String? = null
    private var joinedSsid: String? = null

    @Command
    fun startHotspot(invoke: Invoke) {
        hotspot.start { result ->
            when (result) {
                is HotspotManager.Result.Started -> {
                    lastError = null
                    invoke.resolve(JSObject().apply {
                        put("ssid", result.ssid)
                        put("password", result.password)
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
}
