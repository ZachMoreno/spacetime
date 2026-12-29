package com.spacetime.app

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.display.DisplayManager
import android.media.Image
import android.media.ImageReader
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.util.Range
import android.util.Size
import android.view.Display
import android.view.Surface
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs

/**
 * An open camera, speaking the protocol documented in spacetime-session's `camera.rs`.
 *
 * The camera feeds two things for as long as it's open: small pictures for the call, and the
 * phone's hardware H.264 encoder at full quality. The encoder's output is thrown away except while
 * recording, so starting a recording never interrupts the picture.
 */
class PhoneCamera(
  private val context: Context,
  private val index: Int,
  private val output: OutputStream,
  private val commands: InputStream,
) {
  data class Listed(val id: String, val name: String, val front: Boolean)

  companion object {
    private const val TAG = "spacetime"
    private const val FPS = 30

    /** One at a time: many phones can't open two, and closing isn't instant. */
    private val inUse = Semaphore(1)

    /** Front cameras first, since this is for talking to people. */
    fun list(context: Context): List<Listed> {
      val manager = context.getSystemService(CameraManager::class.java)
      val found = manager.cameraIdList.mapNotNull { id ->
        when (manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING)) {
          CameraCharacteristics.LENS_FACING_FRONT -> id to true
          CameraCharacteristics.LENS_FACING_BACK -> id to false
          else -> null
        }
      }
      val (front, back) = found.partition { it.second }
      return listOf("Front camera" to front, "Back camera" to back).flatMap { (name, cameras) ->
        cameras.mapIndexed { n, (id, isFront) ->
          Listed(id, if (n == 0) name else "$name ${n + 1}", isFront)
        }
      }
    }
  }

  private enum class Recording { OFF, STARTING, ON }

  private val thread = HandlerThread("camera").apply { start() }
  private val handler = Handler(thread.looper)
  private val encoderThread = HandlerThread("encoder").apply { start() }
  private val previewThread = HandlerThread("preview").apply { start() }
  private val closed = AtomicBoolean()
  private var holding = false

  private var device: CameraDevice? = null
  private var reader: ImageReader? = null
  private var encoder: MediaCodec? = null
  private var surface: Surface? = null
  private lateinit var characteristics: CameraCharacteristics
  private lateinit var size: Size

  /** Guards the two below, and everything written while a recording runs. */
  private val lock = Any()
  private var recording = Recording.OFF
  private var parameterSets: ByteArray? = null

  fun start() {
    Thread(::obey, "camera commands").start()
    handler.post {
      try {
        open()
      } catch (e: Exception) {
        fail(describe(e))
      }
    }
  }

  private fun describe(e: Exception) = when (e) {
    is SecurityException -> "Spacetime isn't allowed to use the camera. Allow it in Settings."
    else -> e.message ?: e.toString()
  }

  /** Runs until the other end closes, which is how it closes the camera. */
  private fun obey() {
    try {
      while (true) {
        when (commands.read()) {
          'r'.code -> synchronized(lock) {
            if (recording == Recording.OFF) {
              recording = Recording.STARTING
              wantKeyframe()
            }
          }
          's'.code -> synchronized(lock) {
            if (recording != Recording.OFF) {
              recording = Recording.OFF
              send('E')
            }
          }
          -1 -> break
        }
      }
    } catch (e: IOException) {
      Log.i(TAG, "camera commands: $e")
    }
    close()
  }

  private fun wantKeyframe() {
    val now = Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }
    try {
      encoder?.setParameters(now)
    } catch (e: IllegalStateException) {
      Log.i(TAG, "encoder not running: $e")
    }
  }

  private fun send(tag: Char, vararg parts: ByteArray) {
    val length = parts.sumOf { it.size }
    val head = ByteBuffer.allocate(5).put(tag.code.toByte()).putInt(length).array()
    try {
      synchronized(output) {
        output.write(head)
        parts.forEach(output::write)
        output.flush()
      }
    } catch (e: IOException) {
      // Nobody is listening any more; `obey` is about to find out too.
    }
  }

  private fun fail(why: String) {
    if (closed.get()) return
    Log.w(TAG, "camera: $why")
    send('X', why.toByteArray())
    close()
  }

  private fun close() {
    if (!closed.compareAndSet(false, true)) return
    handler.post {
      runCatching { device?.close() }
      runCatching { encoder?.stop() }
      runCatching { encoder?.release() }
      runCatching { surface?.release() }
      runCatching { reader?.close() }
      runCatching { synchronized(output) { output.close() } }
      runCatching { commands.close() }
      if (holding) inUse.release()
      encoderThread.quitSafely()
      previewThread.quitSafely()
      thread.quitSafely()
    }
  }

  @SuppressLint("MissingPermission") // Being refused is handled like any other failure.
  private fun open() {
    holding = inUse.tryAcquire(5, TimeUnit.SECONDS)
    if (!holding) return fail("The last camera is still closing. Try again.")
    if (closed.get()) return
    val cameras = list(context)
    val camera = (if (index < 0) cameras.firstOrNull() else cameras.getOrNull(index))
      ?: return fail("There is no such camera.")
    val manager = context.getSystemService(CameraManager::class.java)
    characteristics = manager.getCameraCharacteristics(camera.id)
    val sizes = characteristics.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
      ?: return fail("This camera describes no picture sizes.")

    size = sizes.getOutputSizes(MediaCodec::class.java)
      .filter { it.width <= 1920 && it.height <= 1080 && it.width % 2 == 0 && it.height % 2 == 0 }
      .maxByOrNull { it.width * it.height }
      ?: return fail("This camera has no usable picture size.")
    val shape = size.width.toFloat() / size.height
    val small = sizes.getOutputSizes(ImageFormat.YUV_420_888)
      .filter { it.width in 320..1280 && it.width % 2 == 0 && it.height % 2 == 0 }
      .minByOrNull { abs(it.width.toFloat() / it.height - shape) * 10_000 + abs(it.width - 640) }
      ?: return fail("This camera has no small pictures.")
    Log.i(TAG, "${camera.name}: recording $size, showing $small")

    val pictures = ImageReader.newInstance(small.width, small.height, ImageFormat.YUV_420_888, 3)
    reader = pictures
    pictures.setOnImageAvailableListener(::show, Handler(previewThread.looper))
    val target = startEncoder()
    surface = target

    manager.openCamera(camera.id, object : CameraDevice.StateCallback() {
      override fun onOpened(opened: CameraDevice) {
        device = opened
        if (closed.get()) return opened.close()
        try {
          begin(opened, listOf(pictures.surface, target))
        } catch (e: Exception) {
          fail(describe(e))
        }
      }

      override fun onDisconnected(camera: CameraDevice) {
        camera.close()
        fail("Another app took the camera.")
      }

      override fun onError(camera: CameraDevice, error: Int) {
        camera.close()
        fail("The camera failed (error $error).")
      }
    }, handler)
  }

  @Suppress("DEPRECATION") // Its replacement needs Android 9 and does no more.
  private fun begin(camera: CameraDevice, targets: List<Surface>) {
    camera.createCaptureSession(targets, object : CameraCaptureSession.StateCallback() {
      override fun onConfigured(session: CameraCaptureSession) {
        if (closed.get()) return
        try {
          val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
          targets.forEach(request::addTarget)
          request.set(
            CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO
          )
          val steady = Range(FPS, FPS)
          val rates = characteristics.get(
            CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES
          )
          if (rates?.contains(steady) == true) {
            request.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, steady)
          }
          session.setRepeatingRequest(request.build(), null, handler)
          val about = """{"width":${size.width},"height":${size.height},"fps":$FPS}"""
          send('I', about.toByteArray())
        } catch (e: Exception) {
          fail(describe(e))
        }
      }

      override fun onConfigureFailed(session: CameraCaptureSession) =
        fail("The camera refused to start.")
    }, handler)
  }

  private fun startEncoder(): Surface {
    val format = MediaFormat.createVideoFormat(
      MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height
    ).apply {
      setInteger(
        MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface
      )
      setInteger(MediaFormat.KEY_BIT_RATE, size.width * size.height * 5) // 10 Mb/s at 1080p.
      setInteger(MediaFormat.KEY_FRAME_RATE, FPS)
      // Each keyframe starts a new piece of the file, which can then be uploaded.
      setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
      // The file writer relies on pictures arriving in the order they're shown.
      setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
      setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
      setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
      setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
    }
    val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    encoder = codec
    codec.setCallback(object : MediaCodec.Callback() {
      override fun onInputBufferAvailable(codec: MediaCodec, index: Int) {}

      override fun onOutputBufferAvailable(
        codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo
      ) {
        try {
          codec.getOutputBuffer(index)?.let { encoded(it, info) }
          codec.releaseOutputBuffer(index, false)
        } catch (e: IllegalStateException) {
          // Closing.
        }
      }

      override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {
        val sets = listOf("csd-0", "csd-1").mapNotNull { format.getByteBuffer(it)?.bytes() }
        if (sets.isNotEmpty()) synchronized(lock) { parameterSets = sets.reduce(ByteArray::plus) }
      }

      override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) =
        fail("The video encoder failed: ${e.diagnosticInfo}")
    }, Handler(encoderThread.looper))
    codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
    val input = codec.createInputSurface()
    codec.start()
    return input
  }

  private fun ByteBuffer.bytes() = ByteArray(remaining()).also { duplicate().get(it) }

  private fun encoded(buffer: ByteBuffer, info: MediaCodec.BufferInfo) = synchronized(lock) {
    val config = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
    if (info.size == 0 || (recording == Recording.OFF && !config)) return
    buffer.position(info.offset).limit(info.offset + info.size)
    if (config) {
      parameterSets = buffer.bytes()
      return
    }
    val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
    if (recording == Recording.STARTING) {
      val sets = parameterSets
      if (!key || sets == null) return
      send('C', geometry(size.width, size.height), sets)
      recording = Recording.ON
    }
    val head = ByteBuffer.allocate(9).putLong(info.presentationTimeUs).put(if (key) 1 else 0)
    send('N', head.array(), buffer.bytes())
  }

  /** Size, and the clockwise turn that makes the picture upright as the phone is held now. */
  private fun geometry(width: Int, height: Int): ByteArray {
    val display = context.getSystemService(DisplayManager::class.java)
      .getDisplay(Display.DEFAULT_DISPLAY)
    val held = when (display?.rotation) {
      Surface.ROTATION_90 -> 90
      Surface.ROTATION_180 -> 180
      Surface.ROTATION_270 -> 270
      else -> 0
    }
    val sensor = characteristics.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
    val front = characteristics.get(CameraCharacteristics.LENS_FACING) ==
      CameraCharacteristics.LENS_FACING_FRONT
    val turn = (if (front) sensor + held else sensor - held + 360) % 360
    return ByteBuffer.allocate(6)
      .putShort(width.toShort()).putShort(height.toShort()).putShort(turn.toShort()).array()
  }

  private fun show(from: ImageReader) {
    val image = try {
      from.acquireLatestImage()
    } catch (e: IllegalStateException) {
      null // Closing.
    } ?: return
    val planes = image.use {
      val (w, h) = it.width to it.height
      arrayOf(
        geometry(w, h),
        packed(it.planes[0], w, h),
        packed(it.planes[1], w / 2, h / 2),
        packed(it.planes[2], w / 2, h / 2),
      )
    }
    send('Q', *planes)
  }

  /** A plane without the padding and interleaving hardware likes. */
  private fun packed(plane: Image.Plane, width: Int, height: Int): ByteArray {
    val out = ByteArray(width * height)
    val row = ByteArray((width - 1) * plane.pixelStride + 1)
    for (y in 0 until height) {
      plane.buffer.position(y * plane.rowStride)
      if (plane.pixelStride == 1) {
        plane.buffer.get(out, y * width, width)
      } else {
        plane.buffer.get(row)
        for (x in 0 until width) out[y * width + x] = row[x * plane.pixelStride]
      }
    }
    return out
  }
}
