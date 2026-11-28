package app.simrelay

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Looper
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.io.File

/** One-shot location fix for "Berbagi Lokasi". The Rust core reads and sends `loc.json`. */
object Locator {
  fun request(ctx: Context) {
    if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED &&
      ContextCompat.checkSelfPermission(ctx, Manifest.permission.ACCESS_COARSE_LOCATION) != PackageManager.PERMISSION_GRANTED
    ) return
    val lm = ctx.getSystemService(LocationManager::class.java) ?: return
    val providers = buildList {
      if (Build.VERSION.SDK_INT >= 31) add(LocationManager.FUSED_PROVIDER)
      add(LocationManager.GPS_PROVIDER)
      add(LocationManager.NETWORK_PROVIDER)
    }
    val provider = providers.firstOrNull { runCatching { lm.isProviderEnabled(it) }.getOrDefault(false) } ?: return
    try {
      if (Build.VERSION.SDK_INT >= 30) {
        lm.getCurrentLocation(provider, null, ctx.mainExecutor) { loc -> (loc ?: last(lm, providers))?.let { write(ctx, it) } }
      } else {
        @Suppress("DEPRECATION")
        lm.requestSingleUpdate(provider, LocationListener { write(ctx, it) }, Looper.getMainLooper())
      }
    } catch (_: SecurityException) {
    }
  }

  private fun last(lm: LocationManager, providers: List<String>): Location? = try {
    providers.mapNotNull { lm.getLastKnownLocation(it) }.maxByOrNull { it.time }
  } catch (_: SecurityException) {
    null
  }

  /** Write-then-rename so the Rust side never reads a half-written file. */
  private fun write(ctx: Context, loc: Location) {
    val dir = File(ctx.applicationInfo.dataDir)
    val json = JSONObject().put("lat", loc.latitude).put("lon", loc.longitude).put("acc", loc.accuracy.toDouble()).put("at", loc.time)
    val tmp = File(dir, "loc.json.tmp")
    tmp.writeText(json.toString())
    tmp.renameTo(File(dir, "loc.json"))
  }
}
