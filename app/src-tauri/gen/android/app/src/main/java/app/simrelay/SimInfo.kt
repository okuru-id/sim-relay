package app.simrelay

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.telephony.SubscriptionManager
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** Publishes the active SIMs to `sims.json` so the Rust core / UI can offer the target-SIM choice. */
object SimInfo {
  private fun hasPermission(ctx: Context) =
    ContextCompat.checkSelfPermission(ctx, Manifest.permission.READ_PHONE_STATE) == PackageManager.PERMISSION_GRANTED

  @SuppressLint("MissingPermission")
  fun write(ctx: Context) {
    val sims = JSONArray()
    val permission = hasPermission(ctx) &&
      ContextCompat.checkSelfPermission(ctx, Manifest.permission.RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
    if (hasPermission(ctx)) {
      ctx.getSystemService(SubscriptionManager::class.java)?.activeSubscriptionInfoList?.forEach {
        sims.put(
          JSONObject()
            .put("sub_id", it.subscriptionId)
            .put("slot", it.simSlotIndex + 1)
            .put("label", it.displayName?.toString() ?: "SIM ${it.simSlotIndex + 1}")
            .put("carrier", it.carrierName?.toString() ?: ""),
        )
      }
    }
    val json = JSONObject().put("permission", permission).put("sims", sims).put("updated_at", System.currentTimeMillis())
    File(ctx.applicationInfo.dataDir, "sims.json").writeText(json.toString())
  }

  @SuppressLint("MissingPermission")
  fun label(ctx: Context, subId: Int): String = try {
    ctx.getSystemService(SubscriptionManager::class.java)?.getActiveSubscriptionInfo(subId)?.let {
      "SIM ${it.simSlotIndex + 1} · ${it.displayName}"
    } ?: ""
  } catch (_: Exception) {
    ""
  }
}
