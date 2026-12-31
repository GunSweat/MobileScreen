package dev.mobilescreen

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.view.WindowManager
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.Socket
import java.nio.ByteBuffer
import kotlin.concurrent.thread

/** Sends the phone screen to the PC, also while other apps are in front. */
class ShareService : Service() {
    companion object {
        const val EXTRA_HOST = "host"
        const val EXTRA_CODE = "code"
        const val EXTRA_DATA = "data"
        const val ACTION_STOP = "dev.mobilescreen.STOP"
        private const val MAX_SIDE = 1600

        var running = false
            private set
        var message = ""
            private set

        /** Set by the visible activity; called on the main thread. */
        var listener: (() -> Unit)? = null

        private fun publish(isRunning: Boolean, newMessage: String) {
            running = isRunning
            message = newMessage
            listener?.invoke()
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private var socket: Socket? = null
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var captureThread: HandlerThread? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val slot = Protocol.Slot()
    private var started = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            finish("Sharing stopped")
            return START_NOT_STICKY
        }
        val host = intent?.getStringExtra(EXTRA_HOST)
        @Suppress("DEPRECATION")
        val data: Intent? = intent?.getParcelableExtra(EXTRA_DATA)
        if (started || host == null || data == null) return START_NOT_STICKY
        started = true
        // Android wants the foreground service to run before the projection starts.
        startForeground(1, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        val manager = getSystemService(MediaProjectionManager::class.java)
        projection = manager.getMediaProjection(intent.getIntExtra(EXTRA_CODE, Activity.RESULT_CANCELED), data)
        projection?.registerCallback(
            object : MediaProjection.Callback() {
                override fun onStop() = finish("Sharing stopped")
            },
            main,
        )
        publish(true, "Press Accept on your PC…")
        val current = Socket()
        socket = current
        thread(name = "share") { send(current, host) }
        return START_NOT_STICKY
    }

    private fun send(current: Socket, host: String) {
        var error = "Disconnected"
        try {
            val link = Protocol.connect(current, host, Protocol.SHARE_PHONE)
            main.post {
                if (socket === current) {
                    startCapture()
                    publish(true, "Sharing your screen")
                }
            }
            Protocol.sendFrames(link, slot)
        } catch (e: IOException) {
            error = e.message ?: error
        } finally {
            current.close()
            main.post { if (socket === current) finish(error) }
        }
    }

    /** The screen size, shrunk so the longer side is at most [MAX_SIDE]. */
    private fun size(): Pair<Int, Int> {
        val (width, height) = if (Build.VERSION.SDK_INT >= 30) {
            val bounds = getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
            bounds.width() to bounds.height()
        } else {
            val metrics = android.util.DisplayMetrics()
            @Suppress("DEPRECATION")
            getSystemService(DisplayManager::class.java).getDisplay(0).getRealMetrics(metrics)
            metrics.widthPixels to metrics.heightPixels
        }
        val scale = minOf(1f, MAX_SIDE.toFloat() / maxOf(width, height))
        return (width * scale).toInt() to (height * scale).toInt()
    }

    private fun startCapture() {
        wakeLock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "mobilescreen:share")
            .apply { acquire() }
        captureThread = HandlerThread("capture").apply { start() }
        val (width, height) = size()
        val newReader = newReader(width, height)
        reader = newReader
        display = projection?.createVirtualDisplay(
            "MobileScreen", width, height, resources.displayMetrics.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, newReader.surface, null, null,
        )
    }

    private fun newReader(width: Int, height: Int): ImageReader {
        val newReader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        var padded: Bitmap? = null
        val jpeg = ByteArrayOutputStream()
        newReader.setOnImageAvailableListener({ source ->
            val image = try {
                source.acquireLatestImage()
            } catch (_: IllegalStateException) {
                null // closed by a rotation
            } ?: return@setOnImageAvailableListener
            image.use {
                val plane = image.planes[0]
                // Rows may have padding at the end.
                val rowWidth = plane.rowStride / plane.pixelStride
                val bitmap = padded?.takeIf { it.width == rowWidth }
                    ?: Bitmap.createBitmap(rowWidth, height, Bitmap.Config.ARGB_8888).also { padded = it }
                // Some phones leave out the padding after the last row.
                var pixels = plane.buffer
                if (pixels.remaining() < bitmap.byteCount) {
                    pixels = ByteBuffer.allocate(bitmap.byteCount).put(pixels)
                    pixels.rewind()
                }
                bitmap.copyPixelsFromBuffer(pixels)
                val visible = if (rowWidth == width) bitmap else Bitmap.createBitmap(bitmap, 0, 0, width, height)
                jpeg.reset()
                visible.compress(Bitmap.CompressFormat.JPEG, 70, jpeg)
                slot.put(jpeg.toByteArray())
            }
        }, Handler(captureThread!!.looper))
        return newReader
    }

    /** Follows the phone when it is turned. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        val old = reader ?: return
        val virtual = display ?: return
        val (width, height) = size()
        if (width == old.width && height == old.height) return
        val newReader = newReader(width, height)
        reader = newReader
        virtual.resize(width, height, resources.displayMetrics.densityDpi)
        virtual.surface = newReader.surface
        // Closed on the capture thread, so no picture is being read from it.
        Handler(captureThread!!.looper).post { old.close() }
    }

    private fun release() {
        slot.close()
        socket?.close()
        socket = null
        display?.release()
        display = null
        // Closed on the capture thread, so no picture is being read from it.
        reader?.let { old -> captureThread?.let { Handler(it.looper).post { old.close() } } }
        captureThread?.quitSafely()
        captureThread = null
        reader = null
        projection?.stop()
        projection = null
        wakeLock?.release()
        wakeLock = null
    }

    private fun finish(reason: String) {
        if (!running) return
        running = false
        release()
        publish(false, reason)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        if (running) finish("Sharing stopped")
    }

    private fun notification(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("share", "Screen sharing", NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, ShareService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, "share")
            .setSmallIcon(R.drawable.ic_screen)
            .setContentTitle("MobileScreen is sharing your screen")
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
            .setOngoing(true)
            .build()
    }
}
