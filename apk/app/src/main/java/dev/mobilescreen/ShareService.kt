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
import android.graphics.Color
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
import android.os.SystemClock
import android.view.WindowManager
import dev.pmb.Link
import dev.pmb.PhoneTrust
import dev.pmb.Overlay
import dev.pmb.Slot
import dev.pmb.Ui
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
        const val PORT = 47600
        const val APP = "screen"

        /** Handshake modes. */
        const val VIEW_PC = 1
        const val SHARE_PHONE = 2

        var running = false
            private set
        var connected = false
            private set
        var message = ""
            private set

        /** Paused with a button on the phone. */
        var paused = false
            private set
        private var pausedByPc = false

        /** Set by the visible activity; called on the main thread. */
        var listener: (() -> Unit)? = null

        private var service: ShareService? = null

        /** Main thread only. */
        fun setPause(pause: Boolean) {
            paused = pause
            service?.link?.control("pause", if (pause) 1 else 0)
            refresh()
        }

        /** Call after a change that the running session, overlay or screen should show. */
        fun refresh() {
            service?.apply()
            listener?.invoke()
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private var socket: Socket? = null
    private var link: Link? = null
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var captureThread: HandlerThread? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val slot = Slot()
    private var started = false
    private lateinit var settings: Settings
    private lateinit var overlay: Overlay
    private var hidden = false
    private var reported: List<Int> = emptyList()

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        settings = Settings(this)
        overlay = Overlay(this, R.drawable.ic_screen)
    }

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
        service = this
        paused = false
        pausedByPc = false
        connected = false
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
            val link = Link.tcp(current, host, PORT, APP, SHARE_PHONE, 10_000, PhoneTrust(this))
            main.post {
                if (socket === current) {
                    this.link = link
                    connected = true
                    startCapture()
                    reportSettings()
                    publish(true, "Sharing your screen")
                }
            }
            // The PC sends Ack at least every second, so a silent link is dead.
            Slot.send(link, slot) { key, value -> main.post { fromPc(key, value) } }
        } catch (e: IOException) {
            error = if (e is java.net.SocketTimeoutException) "The PC stopped answering" else e.message ?: error
        } finally {
            current.close()
            main.post { if (socket === current) finish(error) }
        }
    }

    private fun fromPc(key: String, value: String) {
        when {
            key == "pause" -> pausedByPc = value == "1"
            !settings.set(key, value) -> return
        }
        refresh()
    }

    /** Brings the running capture and the overlay up to date. */
    private fun apply() {
        val hide = paused || pausedByPc
        if (hide != hidden) {
            hidden = hide
            slot.pause(if (hide) black() else null)
            // A still screen sends no new picture by itself after a pause.
            if (!hide) restartReader()
        }
        resize()
        showOverlay()
        reportSettings()
    }

    /** Lets the PC window show the settings in use. */
    private fun reportSettings() {
        val current = listOf(settings.side, settings.quality, settings.fps)
        val link = link ?: return
        if (current == reported) return
        reported = current
        link.control("side", current[0])
        link.control("quality", current[1])
        link.control("fps", current[2])
    }

    private fun black(): ByteArray {
        val bitmap = Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888)
        bitmap.eraseColor(Color.BLACK)
        val jpeg = ByteArrayOutputStream()
        bitmap.compress(Bitmap.CompressFormat.JPEG, 70, jpeg)
        return jpeg.toByteArray()
    }

    private fun showOverlay() {
        if (!settings.overlay || !connected) return overlay.hide()
        val (status, color) = when {
            pausedByPc -> "Paused by the PC" to Ui.WARN
            paused -> "Paused" to Ui.WARN
            else -> "Sharing screen" to Ui.BAD
        }
        val preset = settings.preset()
        overlay.show(
            status, color,
            listOf(
                Overlay.Action(if (paused) "Resume" else "Pause") { setPause(!paused) },
                Overlay.Action("Quality: ${Settings.PRESETS[preset].name}") {
                    settings.use(Settings.PRESETS[(preset + 1) % Settings.PRESETS.size])
                    refresh()
                },
                Overlay.Action("Open app") {
                    startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                },
                Overlay.Action("Stop sharing") { finish("Sharing stopped") },
            ),
        )
    }

    /** The screen size, shrunk to the chosen longer side. */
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
        val scale = minOf(1f, settings.side.toFloat() / maxOf(width, height))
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
        showOverlay()
    }

    private fun newReader(width: Int, height: Int): ImageReader {
        val newReader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        var padded: Bitmap? = null
        val jpeg = ByteArrayOutputStream()
        var due = 0L
        newReader.setOnImageAvailableListener({ source ->
            // Waiting here and then taking the latest picture limits the rate
            // without ever losing the last change.
            val wait = due - SystemClock.uptimeMillis()
            if (wait > 0) SystemClock.sleep(wait)
            val image = try {
                source.acquireLatestImage()
            } catch (_: IllegalStateException) {
                null // closed by a rotation
            } ?: return@setOnImageAvailableListener
            due = SystemClock.uptimeMillis() + 1000 / settings.fps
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
                visible.compress(Bitmap.CompressFormat.JPEG, settings.quality, jpeg)
                slot.put(jpeg.toByteArray())
            }
        }, Handler(captureThread!!.looper))
        return newReader
    }

    /** A fresh surface makes Android draw the screen again. */
    private fun restartReader() {
        val old = reader ?: return
        val virtual = display ?: return
        val newReader = newReader(old.width, old.height)
        reader = newReader
        virtual.surface = newReader.surface
        closeLater(old)
    }

    /** Follows the chosen size and the way the phone is turned. */
    private fun resize() {
        val old = reader ?: return
        val virtual = display ?: return
        val (width, height) = size()
        if (width == old.width && height == old.height) return
        val newReader = newReader(width, height)
        reader = newReader
        virtual.resize(width, height, resources.displayMetrics.densityDpi)
        virtual.surface = newReader.surface
        closeLater(old)
    }

    /** Closed on the capture thread, so no picture is being read from it. */
    private fun closeLater(old: ImageReader) {
        captureThread?.let { Handler(it.looper).post { old.close() } }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        resize()
        overlay.onConfigurationChanged(newConfig)
    }

    private fun release() {
        slot.close()
        link?.close()
        link = null
        socket?.close()
        socket = null
        display?.release()
        display = null
        reader?.let { closeLater(it) }
        captureThread?.quitSafely()
        captureThread = null
        reader = null
        projection?.stop()
        projection = null
        wakeLock?.release()
        wakeLock = null
        overlay.hide()
    }

    private fun publish(isRunning: Boolean, newMessage: String) {
        running = isRunning
        message = newMessage
        listener?.invoke()
    }

    private fun finish(reason: String) {
        if (!running) return
        running = false
        connected = false
        release()
        service = null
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
