package dev.mobilescreen

import android.app.Activity
import android.graphics.BitmapFactory
import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import java.io.IOException
import java.net.Socket
import kotlin.concurrent.thread

/** Shows the PC screen full screen. Leaving it disconnects. */
class ViewActivity : Activity() {
    companion object {
        const val EXTRA_HOST = "host"
    }

    private lateinit var picture: ImageView
    private lateinit var status: TextView
    private var socket: Socket? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        picture = ImageView(this)
        status = TextView(this).apply {
            textSize = 18f
            setTextColor(Color.WHITE)
            gravity = android.view.Gravity.CENTER
            text = "Press Accept on your PC…"
        }
        setContentView(FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            addView(picture, FrameLayout.LayoutParams(-1, -1))
            addView(status, FrameLayout.LayoutParams(-1, -1))
        })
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
        thread(name = "view") { receive(current, host) }
    }

    override fun onStop() {
        socket?.close()
        socket = null
        super.onStop()
    }

    private fun receive(current: Socket, host: String) {
        var error = "Disconnected"
        try {
            val link = Protocol.connect(current, host, Protocol.VIEW_PC)
            var buffer: ByteArray? = null
            while (true) {
                val (frame, length) = Protocol.readFrame(link, buffer)
                buffer = frame
                val bitmap = BitmapFactory.decodeByteArray(frame, 0, length)
                    ?: throw IOException("Bad picture from the PC")
                runOnUiThread {
                    status.visibility = View.GONE
                    picture.setImageBitmap(bitmap)
                }
                Protocol.acknowledge(link)
            }
        } catch (e: IOException) {
            // EOFException has no message.
            error = e.message ?: error
        } finally {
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
