package app.simrelay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Visible foreground service that keeps the app process alive and runs the Rust relay core.
 * PRD §9: type specialUse, permanent "SIMRelay aktif" notification, no hidden monitoring.
 */
class RelayService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val nm = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      nm.deleteNotificationChannel("relay") // old LOW-importance channel; importance can't be changed in place
      nm.createNotificationChannel(NotificationChannel(CHANNEL, "Layanan latar belakang", NotificationManager.IMPORTANCE_MIN))
    }
    val tap = packageManager.getLaunchIntentForPackage(packageName)?.let {
      android.app.PendingIntent.getActivity(this, 0, it, android.app.PendingIntent.FLAG_IMMUTABLE)
    }
    val n: Notification = NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_simrelay)
      .setContentTitle("SIMRelay berjalan")
      .setContentText("Siap meneruskan SMS")
      .setPriority(NotificationCompat.PRIORITY_MIN)
      .setShowWhen(false)
      .setOngoing(true)
      .setContentIntent(tap)
      .build()
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
    ServiceCompat.startForeground(this, 1, n, type)
    Core.start(this) // runs the relay even when the UI never opened (boot, sticky restart)
    return START_STICKY
  }

  companion object {
    private const val CHANNEL = "relay_min"
    fun start(ctx: Context) = ContextCompat.startForegroundService(ctx, Intent(ctx, RelayService::class.java))
  }
}
