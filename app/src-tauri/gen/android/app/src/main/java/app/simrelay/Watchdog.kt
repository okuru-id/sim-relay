package app.simrelay

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.SystemClock

/** PRD §5: every ~15 minutes an inexact alarm restarts the relay service if the OS/OEM killed it. */
object Watchdog {
  const val ACTION = "app.simrelay.WATCHDOG"

  fun schedule(ctx: Context) {
    val pi = PendingIntent.getBroadcast(
      ctx, 0, Intent(ctx, BootReceiver::class.java).setAction(ACTION),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    ctx.getSystemService(AlarmManager::class.java).setInexactRepeating(
      AlarmManager.ELAPSED_REALTIME_WAKEUP,
      SystemClock.elapsedRealtime() + AlarmManager.INTERVAL_FIFTEEN_MINUTES,
      AlarmManager.INTERVAL_FIFTEEN_MINUTES,
      pi,
    )
  }
}
