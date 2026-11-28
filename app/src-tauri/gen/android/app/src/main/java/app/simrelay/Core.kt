package app.simrelay

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.telephony.TelephonyManager
import org.json.JSONObject
import java.io.File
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

  /** Map opened: own position for the map; asks foreground location access if missing. */
  @Suppress("unused")
  fun locateMe() {
    MainActivity.current?.let { a -> a.runOnUiThread { a.requestForegroundLocation() } }
    requestLocation()
  }

  /** Called from Rust for a local alert (member offline, place, battery). Label only (PRD §6). */
  @Suppress("unused")
  fun notifyAlert(title: String) {
    if (Build.VERSION.SDK_INT >= 33 &&
      ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) return
    val nm = ctx.getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26) {
      nm.createNotificationChannel(NotificationChannel(ALERT_CHANNEL, "Peringatan keluarga", NotificationManager.IMPORTANCE_DEFAULT))
    }
    val tap = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)?.let {
      PendingIntent.getActivity(ctx, 0, it, PendingIntent.FLAG_IMMUTABLE)
    }
    val hidden = NotificationCompat.Builder(ctx, ALERT_CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_simrelay).setContentTitle("SIMRelay").setContentText("Peringatan baru").build()
    val n = NotificationCompat.Builder(ctx, ALERT_CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_simrelay)
      .setContentTitle("SIMRelay")
      .setContentText(title)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setPublicVersion(hidden)
      .setAutoCancel(true)
      .setContentIntent(tap)
      .build()
    nm.notify(System.currentTimeMillis().toInt(), n)
  }

  /** Battery, network and signal for the core (`dev.json`, PRD F11/F12); every minute from Rust. */
  @Suppress("unused")
  fun writeStatus() {
    val bi = ctx.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED)) // sticky: no receiver kept
    val level = bi?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
    val scale = bi?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
    val cm = ctx.getSystemService(ConnectivityManager::class.java)
    val caps = runCatching { cm?.getNetworkCapabilities(cm.activeNetwork) }.getOrNull()
    val net = when {
      caps == null || !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) -> "none"
      caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
      caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cell"
      else -> "other"
    }
    val signal = if (Build.VERSION.SDK_INT >= 28) {
      runCatching { ctx.getSystemService(TelephonyManager::class.java)?.signalStrength?.level }.getOrNull()
    } else null
    val json = JSONObject()
      .put("charging", (bi?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0) != 0)
      .put("net", net)
      .put("bg_ok", ctx.getSystemService(PowerManager::class.java)?.isIgnoringBatteryOptimizations(ctx.packageName) ?: false)
      .put("maker", Build.MANUFACTURER.lowercase())
      .put("at", System.currentTimeMillis())
    if (level >= 0) json.put("batt", level * 100 / scale)
    if (signal != null) json.put("signal", signal)
    val dir = File(ctx.applicationInfo.dataDir)
    val tmp = File(dir, "dev.json.tmp")
    tmp.writeText(json.toString())
    tmp.renameTo(File(dir, "dev.json"))
  }

  /** "Panggil layanan darurat": opens the dialer with 112, the user still presses call. */
  @Suppress("unused")
  fun dialEmergency() {
    val i = Intent(Intent.ACTION_DIAL, Uri.parse("tel:112")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    (MainActivity.current ?: ctx).startActivity(i)
  }

  /** Lets the relay keep running: asks Android to skip battery optimisation for the app. */
  @Suppress("unused")
  fun requestBatteryExemption() {
    val a = MainActivity.current ?: return
    a.runOnUiThread {
      runCatching {
        a.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${a.packageName}")))
      }.onFailure { runCatching { a.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) } }
    }
  }

  private const val ALERT_CHANNEL = "alerts"
  private const val CHANNEL = "sms"
  private const val SOS_CHANNEL = "sos"
}
