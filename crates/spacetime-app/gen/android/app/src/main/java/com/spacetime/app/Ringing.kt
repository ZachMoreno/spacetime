package com.spacetime.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.os.Build
import android.util.Log
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

private const val CHANNEL = "calls"
private const val RINGING = 2
/** As long as the caller waits. */
private const val RINGS = 45_000L

/** Calls that come while Spacetime isn't open. */
object Ringing {
  const val ANSWER = "answer"

  /** False if this was built without a Firebase project. */
  private fun ready(context: Context): Boolean {
    if (BuildConfig.FIREBASE_PROJECT.isEmpty()) return false
    if (FirebaseApp.getApps(context).isEmpty()) {
      val options = FirebaseOptions.Builder()
        .setProjectId(BuildConfig.FIREBASE_PROJECT)
        .setApplicationId(BuildConfig.FIREBASE_APP)
        .setGcmSenderId(BuildConfig.FIREBASE_SENDER)
        .setApiKey(BuildConfig.FIREBASE_KEY)
        .build()
      FirebaseApp.initializeApp(context, options)
    }
    return true
  }

  /** Find out where this phone can be woken, somewhere new if `fresh`. */
  fun findAddress(context: Context, fresh: Boolean) {
    if (!ready(context)) return
    val messaging = FirebaseMessaging.getInstance()
    val ask = {
      messaging.token.addOnCompleteListener {
        // Phones without Google's services have none.
        if (it.isSuccessful) Native.address(it.result)
        else Log.w("spacetime", "no address to be woken at", it.exception)
      }
    }
    if (fresh) messaging.deleteToken().addOnCompleteListener { ask() } else ask()
  }

  fun onScreen() =
    ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  fun stop(context: Context) =
    context.getSystemService(NotificationManager::class.java).cancel(RINGING)

  fun show(context: Context, call: String, name: String) {
    val manager = context.getSystemService(NotificationManager::class.java)
    val channel = NotificationChannel(CHANNEL, "Calls", NotificationManager.IMPORTANCE_HIGH)
    val ringtone = AudioAttributes.Builder()
      .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
      .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
      .build()
    channel.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE), ringtone)
    channel.enableVibration(true)
    manager.createNotificationChannel(channel)

    val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    fun open(request: Int, answer: String?) = PendingIntent.getActivity(
      context, request, Intent(context, MainActivity::class.java).putExtra(ANSWER, answer), flags
    )
    val (look, answer) = open(1, null) to open(2, call)
    val decline = PendingIntent.getBroadcast(
      context, 3, Intent(context, DeclineReceiver::class.java), flags
    )
    val builder = Notification.Builder(context, CHANNEL)
      .setSmallIcon(R.drawable.ic_notification)
      .setContentTitle(name)
      .setContentText("Calling you on Spacetime")
      .setCategory(Notification.CATEGORY_CALL)
      .setContentIntent(look)
      .setFullScreenIntent(look, true)
      .setOngoing(true)
      .setTimeoutAfter(RINGS)
    if (Build.VERSION.SDK_INT >= 31) {
      val caller = Person.Builder().setName(name.ifBlank { "A friend" }).setImportant(true).build()
      builder.style = Notification.CallStyle.forIncomingCall(caller, decline, answer)
    } else {
      builder.addAction(Notification.Action.Builder(null, "Decline", decline).build())
      builder.addAction(Notification.Action.Builder(null, "Answer", answer).build())
    }
    val notification = builder.build()
    // Over and over, like any call.
    notification.flags = notification.flags or Notification.FLAG_INSISTENT
    manager.notify(RINGING, notification)
  }
}

/** Woken by Google with a ring from a friend. */
class RingService : FirebaseMessagingService() {
  override fun onNewToken(token: String) = Native.address(token)

  override fun onMessageReceived(message: RemoteMessage) {
    // Not from a friend, too late, or damaged: Rust has said which.
    val ring = Native.readRing(dataDir.path, message.data["ring"] ?: return) ?: return
    val (call, stop, name) = ring.split("\n", limit = 3)
    if (stop == "stop") return Ringing.stop(this)
    // On screen, the app rings by itself.
    if (!Ringing.onScreen()) Ringing.show(this, call, name)
  }
}

/** The caller isn't told, and sees that there was no answer. */
class DeclineReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) = Ringing.stop(context)
}
