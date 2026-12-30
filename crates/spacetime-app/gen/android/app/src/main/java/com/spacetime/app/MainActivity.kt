package com.spacetime.app

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private val askPermissions =
    registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
      Native.permissionsAnswered()
    }

  override fun onCreate(savedInstanceState: Bundle?) {
    // Before anything in Rust runs.
    Native.start(applicationContext)
    called(intent)
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    // The camera and microphone stop when the screen locks.
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    // Keep clear of the status bar, the camera cutout and the keyboard.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
    val wanted = mutableListOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA)
    // For the "session in progress" notification.
    if (Build.VERSION.SDK_INT >= 33) wanted += Manifest.permission.POST_NOTIFICATIONS
    // Answers at once if they have all been granted already.
    askPermissions.launch(wanted.toTypedArray())
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    called(intent)
  }

  /** Opened by a call, perhaps on a locked phone. */
  private fun called(intent: Intent?) {
    val forCall = intent?.hasExtra(Ringing.ANSWER) == true
    setShowWhenLocked(forCall)
    setTurnScreenOn(forCall)
    if (!forCall) return
    // From here on, the app rings by itself.
    Ringing.stop(this)
    intent?.getStringExtra(Ringing.ANSWER)?.let(Native::answer)
  }
}
