package app.simrelay

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import android.telephony.SubscriptionManager
import org.json.JSONObject
import java.io.File
import java.util.UUID

/**
 * Forwards new SMS from the chosen SIMs only (PRD F02/F03; one or more). Fail-closed: no target
 * SIM chosen, unknown subscription, or another SIM means the SMS is ignored. Never logs SMS content.
 *
 * The message is written to `sms_spool/` in app storage; the Rust core picks it up, stores it
 * in the outbox and sends it (end-to-end encrypted) when members are online.
 */
class SmsReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
    val dir = File(context.applicationInfo.dataDir)

    val targets = targetSubIds(dir)
    if (targets.isEmpty()) return
    val subId = intent.getIntExtra(
      SubscriptionManager.EXTRA_SUBSCRIPTION_INDEX,
      intent.getIntExtra("subscription", SubscriptionManager.INVALID_SUBSCRIPTION_ID),
    )
    if (subId == SubscriptionManager.INVALID_SUBSCRIPTION_ID || subId !in targets) return

    val parts = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
    if (parts.isEmpty()) return
    // Multipart SMS arrive as several PDUs in one broadcast: join them per sender.
    val label = SimInfo.label(context, subId)
    parts.groupBy { it.displayOriginatingAddress ?: "?" }.forEach { (sender, msgs) ->
      val json = JSONObject()
        .put("sender", sender)
        .put("body", msgs.joinToString("") { it.displayMessageBody ?: "" })
        .put("at", msgs.first().timestampMillis)
        .put("sim_label", label)
      spool(dir, json.toString())
    }
  }

  /** `{"sub_ids":[…]}`; the older single-SIM `{"sub_id":n}` still counts. */
  private fun targetSubIds(dir: File): Set<Int> = try {
    val o = JSONObject(File(dir, "sms_target.json").readText())
    o.optJSONArray("sub_ids")?.let { a -> (0 until a.length()).map { a.getInt(it) }.toSet() }
      ?: setOf(o.getInt("sub_id"))
  } catch (_: Exception) {
    emptySet()
  }

  /** Write-then-rename so the Rust side never reads a half-written file. */
  private fun spool(dir: File, content: String) {
    val spool = File(dir, "sms_spool").apply { mkdirs() }
    val name = UUID.randomUUID().toString()
    val tmp = File(spool, "$name.tmp")
    tmp.writeText(content)
    tmp.renameTo(File(spool, "$name.json"))
  }
}
