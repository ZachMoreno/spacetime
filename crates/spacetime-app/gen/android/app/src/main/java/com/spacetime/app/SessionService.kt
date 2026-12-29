package com.spacetime.app

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

/**
 * Does nothing but exist. While it does, Android lets the app keep the camera, the microphone and
 * its connections with another app on screen, and shows a notification saying so.
 */
class SessionService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val channel = NotificationChannel("session", "Sessions", NotificationManager.IMPORTANCE_LOW)
    getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    val open = PendingIntent.getActivity(
      this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
    )
    val notification = Notification.Builder(this, "session")
      .setContentTitle("In a session")
      .setContentText("Your microphone and camera may be in use.")
      .setSmallIcon(android.R.drawable.presence_video_online)
      .setContentIntent(open)
      .setOngoing(true)
      .build()

    // Claiming a type without its permission is an error.
    var types = 0
    if (Build.VERSION.SDK_INT >= 30) {
      if (has(Manifest.permission.RECORD_AUDIO)) {
        types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
      }
      if (has(Manifest.permission.CAMERA)) {
        types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
      }
    }
    types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
    startForeground(1, notification, types)
    return START_NOT_STICKY
  }

  private fun has(permission: String) =
    checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
}
