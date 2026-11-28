package app.simrelay

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/** Bridge to the Rust relay core, so it runs even when no UI is open. */
object Core {
  private lateinit var ctx: Context

  init {
    System.loadLibrary("simrelay_lib")
  }

  private external fun startNative(dataDir: String)

  /** Idempotent: the core starts once per process (here or from the Tauri UI). */
  fun start(c: Context) {
    ctx = c.applicationContext
    startNative(ctx.applicationInfo.dataDir)
  }

  /** Called from Rust when a new SMS arrives. PRD §6: event label only, no sender/body. */
  @Suppress("unused")
  fun notifySms() {
    if (Build.VERSION.SDK_INT >= 33 &&
      ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) return
    val nm = ctx.getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      nm.createNotificationChannel(NotificationChannel(CHANNEL, "SMS diterima", NotificationManager.IMPORTANCE_HIGH))
    }
    val tap = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)?.let {
      PendingIntent.getActivity(ctx, 0, it, PendingIntent.FLAG_IMMUTABLE)
    }
    val n = NotificationCompat.Builder(ctx, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_simrelay)
      .setContentTitle("SIMRelay")
      .setContentText("SMS baru dari SIM target")
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setAutoCancel(true)
      .setContentIntent(tap)
      .build()
    nm.notify(System.currentTimeMillis().toInt(), n)
  }

  /** Called from Rust when a family member sends SOS: urgent, visible on the lock screen. */
  @Suppress("unused")
  fun notifySos(name: String) {
    if (Build.VERSION.SDK_INT >= 33 &&
      ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) return
    val nm = ctx.getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      nm.createNotificationChannel(NotificationChannel(SOS_CHANNEL, "SOS keluarga", NotificationManager.IMPORTANCE_HIGH))
    }
    val tap = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)?.let {
      PendingIntent.getActivity(ctx, 0, it, PendingIntent.FLAG_IMMUTABLE)
    }
    val n = NotificationCompat.Builder(ctx, SOS_CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_simrelay)
      .setContentTitle("SOS dari $name")
      .setContentText("Sinyal darurat. Ketuk untuk melihat lokasi.")
      .setPriority(NotificationCompat.PRIORITY_MAX)
      .setCategory(NotificationCompat.CATEGORY_ALARM)
      .setColor(0xFFF26A55.toInt())
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setAutoCancel(true)
      .setContentIntent(tap)
      .build()
    nm.notify(System.currentTimeMillis().toInt(), n)
  }

  /** Called from Rust (periodic or on request): one fix, written to `loc.json` for the core. */
  @Suppress("unused")
  fun requestLocation() = Locator.request(ctx)

  /** Called from Rust when sharing is switched on: asks for location access if missing. */
  @Suppress("unused")
  fun ensureLocationPermission() {
    MainActivity.current?.let { a -> a.runOnUiThread { a.requestLocationPermission() } }
  }

  private const val CHANNEL = "sms"
  private const val SOS_CHANNEL = "sos"
}
