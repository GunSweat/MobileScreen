package dev.mobilescreen

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ContentValues
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.os.Bundle
import android.provider.MediaStore
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import dev.pmb.Link
import dev.pmb.PhoneTrust
import dev.pmb.Ui
import dev.pmb.Wire
import java.io.IOException
import java.net.Socket
import kotlin.concurrent.thread

/**
 * Shows the PC screen full screen. Tap for controls, pinch to zoom, double tap
 * to reset. Leaving it disconnects.
 */
class ViewActivity : Activity() {
    companion object {
        const val EXTRA_HOST = "host"
    }

    private lateinit var settings: Settings
    private lateinit var picture: ImageView
    private lateinit var status: TextView
    private lateinit var bar: HorizontalScrollView
    private lateinit var pauseButton: Button
    private lateinit var qualityButton: Button
    private lateinit var fillButton: Button
    private var socket: Socket? = null
    private var link: Link? = null
    private var last: Bitmap? = null
    private var paused = false
    private var pausedByPc = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = Settings(this)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        picture = ImageView(this)
        status = TextView(this).apply {
            textSize = 18f
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            setShadowLayer(8f, 0f, 0f, Color.BLACK)
        }
        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            addView(picture, FrameLayout.LayoutParams(-1, -1))
            addView(status, FrameLayout.LayoutParams(-1, -1))
        }
        bar = controls()
        root.addView(bar, FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = Ui.dp(this@ViewActivity, 24)
        })
        setContentView(root)
        gestures(root)
        render()
    }

    private fun controls(): HorizontalScrollView {
        val row = LinearLayout(this).apply {
            background = Ui.background(context, Ui.SURFACE, 16)
            val pad = Ui.dp(context, 8)
            setPadding(pad, pad, pad, pad)
        }
        fun button(text: String, onClick: () -> Unit) = Button(this).also {
            it.text = text
            Ui.style(it, Ui.RAISED, Ui.TEXT)
            it.setOnClickListener { onClick() }
            row.addView(it, LinearLayout.LayoutParams(-2, -2).apply { marginEnd = Ui.dp(this@ViewActivity, 6) })
        }
        pauseButton = button("") {
            paused = !paused
            link?.control("pause", if (paused) 1 else 0)
            render()
        }
        qualityButton = button("") {
            settings.use(Settings.PRESETS[(settings.preset() + 1) % Settings.PRESETS.size])
            sendQuality()
            render()
        }
        fillButton = button("") {
            settings.fill = !settings.fill
            resetZoom()
            render()
        }
        button("Rotate") {
            val landscape = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
            requestedOrientation = if (landscape) {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
            } else {
                ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            }
        }
        button("Save picture") { save() }
        button("Close") { finish() }
        return HorizontalScrollView(this).apply {
            addView(row)
            visibility = View.GONE
        }
    }

    private fun render() {
        pauseButton.text = if (paused) "Resume" else "Pause"
        qualityButton.text = "Quality: ${Settings.PRESETS[settings.preset()].name}"
        fillButton.text = if (settings.fill) "Fit" else "Fill"
        picture.scaleType = if (settings.fill) ImageView.ScaleType.CENTER_CROP else ImageView.ScaleType.FIT_CENTER
        status.text = when {
            link == null -> "Press Accept on your PC…"
            pausedByPc -> "Paused on the PC"
            paused -> "Paused"
            else -> ""
        }
    }

    private fun sendQuality() {
        link?.apply {
            control("side", settings.side)
            control("quality", settings.quality)
            control("fps", settings.fps)
        }
    }

    private fun resetZoom() {
        picture.scaleX = 1f
        picture.scaleY = 1f
        picture.translationX = 0f
        picture.translationY = 0f
    }

    /** Keeps the zoomed picture from being dragged off the screen. */
    private fun pan(dx: Float, dy: Float) {
        val roomX = picture.width * (picture.scaleX - 1) / 2
        val roomY = picture.height * (picture.scaleY - 1) / 2
        picture.translationX = (picture.translationX + dx).coerceIn(-roomX, roomX)
        picture.translationY = (picture.translationY + dy).coerceIn(-roomY, roomY)
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun gestures(root: View) {
        val zoom = ScaleGestureDetector(this, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
            override fun onScale(detector: ScaleGestureDetector): Boolean {
                val scale = (picture.scaleX * detector.scaleFactor).coerceIn(1f, 6f)
                picture.scaleX = scale
                picture.scaleY = scale
                pan(0f, 0f)
                return true
            }
        })
        val taps = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(event: MotionEvent) = true

            override fun onSingleTapConfirmed(event: MotionEvent): Boolean {
                bar.visibility = if (bar.visibility == View.VISIBLE) View.GONE else View.VISIBLE
                return true
            }

            override fun onDoubleTap(event: MotionEvent): Boolean {
                resetZoom()
                return true
            }

            override fun onScroll(down: MotionEvent?, now: MotionEvent, x: Float, y: Float): Boolean {
                if (!zoom.isInProgress) pan(-x, -y)
                return true
            }
        })
        root.setOnTouchListener { _, event ->
            zoom.onTouchEvent(event)
            taps.onTouchEvent(event)
            true
        }
    }

    private fun save() {
        val bitmap = last ?: return
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "MobileScreen-${System.currentTimeMillis()}.png")
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/MobileScreen")
        }
        val message = try {
            val uri = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
                ?: throw IOException("no access")
            contentResolver.openOutputStream(uri).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it!!) }
            "Saved to Pictures/MobileScreen"
        } catch (e: IOException) {
            "Could not save: ${e.message}"
        }
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        resetZoom()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) return
        if (android.os.Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.apply {
                systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsets.Type.systemBars())
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
                View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
        }
    }

    override fun onStart() {
        super.onStart()
        val host = intent.getStringExtra(EXTRA_HOST) ?: return finish()
        val current = Socket()
        socket = current
        link = null
        paused = false
        pausedByPc = false
        render()
        thread(name = "view") { receive(current, host) }
    }

    override fun onStop() {
        socket?.close()
        socket = null
        link?.close()
        link = null
        super.onStop()
    }

    private fun receive(current: Socket, host: String) {
        var error = "Disconnected"
        var opened: Link? = null
        try {
            // The PC repeats its picture every second, so a silent link is dead.
            val link = Link.tcp(
                current, host, ShareService.PORT, ShareService.APP, ShareService.VIEW_PC, 10_000, PhoneTrust(this),
            )
            opened = link
            runOnUiThread {
                if (socket === current) {
                    this.link = link
                    sendQuality()
                    // Pause may have been tapped while the PC was still asking.
                    if (paused) link.control("pause", 1)
                    render()
                }
            }
            var buffer: ByteArray? = null
            while (true) {
                when (val message = link.receive(buffer)) {
                    is Wire.Message.Data -> {
                        buffer = message.bytes
                        val bitmap = BitmapFactory.decodeByteArray(message.bytes, 0, message.length)
                            ?: throw IOException("Bad picture from the PC")
                        runOnUiThread {
                            last = bitmap
                            picture.setImageBitmap(bitmap)
                        }
                        link.acknowledge()
                    }
                    is Wire.Message.Control -> if (message.key == "hostpause") {
                        runOnUiThread {
                            pausedByPc = message.value == "1"
                            render()
                        }
                    }
                    Wire.Message.Ack -> {}
                }
            }
        } catch (e: IOException) {
            // EOFException has no message.
            error = if (e is java.net.SocketTimeoutException) "The PC stopped answering" else e.message ?: error
        } finally {
            opened?.close()
            current.close()
        }
        runOnUiThread {
            // Nothing to report if the user left.
            if (socket !== current) return@runOnUiThread
            Toast.makeText(this, error, Toast.LENGTH_LONG).show()
            finish()
        }
    }
}
