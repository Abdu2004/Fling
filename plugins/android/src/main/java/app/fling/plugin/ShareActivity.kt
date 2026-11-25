package app.fling.plugin

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.util.Log
import app.tauri.plugin.JSObject
import app.tauri.plugin.PluginManager

/**
 * Receives Android "Share" intents so other apps can hand files to Fling.
 *
 * URIs are forwarded as strings to the UI, which asks the core to stream them.
 * The activity never reads file bytes itself.
 *
 * Not compiled in this repository (no Android SDK available).
 */
class ShareActivity : Activity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val payload = JSObject()
        val uris = collectUris(intent)
        payload.put("uris", uris)
        payload.put("mimeType", intent.type ?: "*/*")

        if (uris.isEmpty()) {
            Log.w(TAG, "share intent with no file URIs")
        }
        // The Tauri shell exposes a static trigger for plugin events.
        PluginManager.trigger("fling://share", payload)

        finish()
    }

    private fun collectUris(intent: Intent?): List<String> {
        if (intent == null) return emptyList()
        val out = mutableListOf<String>()
        when (intent.action) {
            Intent.ACTION_SEND -> {
                @Suppress("DEPRECATION")
                intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)?.let { out += it.toString() }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                @Suppress("DEPRECATION")
                intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
                    ?.forEach { out += it.toString() }
            }
        }
        return out.filter { it.startsWith("content://") }
    }

    private companion object {
        const val TAG = "FlingShare"
    }
}
