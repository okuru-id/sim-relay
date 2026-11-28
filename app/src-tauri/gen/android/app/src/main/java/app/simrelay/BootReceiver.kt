package app.simrelay

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Restarts forwarding after a reboot or an app update, without the user opening the app. */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(ctx: Context, intent: Intent) {
    if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
      RelayService.start(ctx)
    }
  }
}
