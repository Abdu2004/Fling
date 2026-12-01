package app.fling.desktop

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  private var multicastLock: WifiManager.MulticastLock? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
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
