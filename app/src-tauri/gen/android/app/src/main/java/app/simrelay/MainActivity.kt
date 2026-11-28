package app.simrelay

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // WebView reports env(safe-area-inset-*) as 0, so keep content clear of status/nav bars and keyboard here.
    val root = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val i = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(i.left, i.top, i.right, i.bottom)
      WindowInsetsCompat.CONSUMED
    }
    requestMissingPermissions()
    RelayService.start(this)
    Watchdog.schedule(this)
  }

  override fun onResume() {
    super.onResume()
    current = this
    SimInfo.write(this) // SIM list can change (card swapped, permission granted)
  }

  override fun onPause() {
    super.onPause()
    if (current === this) current = null
  }

  override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
    super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    SimInfo.write(this)
    if (requestCode == REQ_LOCATION && grantResults.any { it == PackageManager.PERMISSION_GRANTED }) {
      Core.requestLocation()
      requestLocationPermission() // next step: "Selalu izinkan" for sharing while closed
    }
    if (requestCode == REQ_FOREGROUND && grantResults.any { it == PackageManager.PERMISSION_GRANTED }) Core.requestLocation()
  }

  /** Foreground location first; then background (Android shows "Selalu izinkan" as its own step). */
  fun requestLocationPermission() {
    val granted = { p: String -> ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED }
    if (!granted(Manifest.permission.ACCESS_FINE_LOCATION) && !granted(Manifest.permission.ACCESS_COARSE_LOCATION)) {
      requestPermissions(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION), REQ_LOCATION)
    } else if (Build.VERSION.SDK_INT >= 29 && !granted(Manifest.permission.ACCESS_BACKGROUND_LOCATION)) {
      requestPermissions(arrayOf(Manifest.permission.ACCESS_BACKGROUND_LOCATION), REQ_BACKGROUND)
    }
  }

  /** Only "while using the app" access: enough to show this phone on the map. */
  fun requestForegroundLocation() {
    val granted = { p: String -> ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED }
    if (!granted(Manifest.permission.ACCESS_FINE_LOCATION) && !granted(Manifest.permission.ACCESS_COARSE_LOCATION)) {
      requestPermissions(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION), REQ_FOREGROUND)
    }
  }

  companion object {
    /** The visible activity, for permission prompts started from the Rust core. */
    @Volatile var current: MainActivity? = null
    private const val REQ_LOCATION = 2
    private const val REQ_BACKGROUND = 3
    private const val REQ_FOREGROUND = 4
  }

  private fun requestMissingPermissions() {
    val wanted = buildList {
      add(Manifest.permission.RECEIVE_SMS)
      add(Manifest.permission.READ_PHONE_STATE)
      if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
    }.filter { ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED }
    if (wanted.isNotEmpty()) requestPermissions(wanted.toTypedArray(), 1)
  }
}
