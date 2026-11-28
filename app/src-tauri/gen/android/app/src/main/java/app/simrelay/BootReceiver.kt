package app.simrelay

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Restarts forwarding after a reboot, an app update, or a watchdog tick, without opening the app. */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(ctx: Context, intent: Intent) {
    when (intent.action) {
      Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED -> {
        RelayService.start(ctx)
        Watchdog.schedule(ctx)
      }
      // May be refused while the app is battery-optimised (Android 12+ background FGS rule).
      Watchdog.ACTION -> runCatching { RelayService.start(ctx) }
    }
  }
}
