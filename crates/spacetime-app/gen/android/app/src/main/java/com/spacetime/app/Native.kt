package com.spacetime.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.ParcelFileDescriptor

/** Where Rust and Android meet. The other half is `android.rs`, which calls these by name. */
object Native {
  private lateinit var context: Context

  init {
    System.loadLibrary("spacetime_app")
  }

  fun start(app: Context) {
    context = app
    init()
  }

  @JvmStatic private external fun init()

  @JvmStatic external fun permissionsAnswered()

  /** Where this phone can be woken. */
  @JvmStatic external fun address(token: String)

  /** The call, `ring` or `stop`, and who it is, on a line each. Needs no `start`. */
  @JvmStatic external fun readRing(dir: String, sealed: String): String?

  /** Answer this call as soon as we hear of it from the caller. */
  @JvmStatic external fun answer(call: String)

  @JvmStatic fun onScreen() = Ringing.onScreen()

  @JvmStatic fun findAddress(fresh: Boolean) = Ringing.findAddress(context, fresh)

  /** One name per line; a camera's number is its line. */
  @JvmStatic fun cameraNames(): String = PhoneCamera.list(context).joinToString("\n") { it.name }

  /** Takes ownership of both file descriptors. A negative index means the front camera. */
  @JvmStatic fun openCamera(index: Int, output: Int, commands: Int) {
    val out = ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.adoptFd(output))
    val into = ParcelFileDescriptor.AutoCloseInputStream(ParcelFileDescriptor.adoptFd(commands))
    PhoneCamera(context, index, out, into).start()
  }

  @JvmStatic fun copy(text: String) {
    val clipboard = context.getSystemService(ClipboardManager::class.java)
    clipboard.setPrimaryClip(ClipData.newPlainText("Invite code", text))
  }

  @JvmStatic fun inSession(yes: Boolean) {
    val service = Intent(context, SessionService::class.java)
    if (yes) context.startForegroundService(service) else context.stopService(service)
  }
}
