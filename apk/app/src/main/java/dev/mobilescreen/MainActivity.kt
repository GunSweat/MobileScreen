package dev.mobilescreen

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.concurrent.thread

class MainActivity : Activity() {
    private lateinit var address: EditText
    private lateinit var viewButton: Button
    private lateinit var shareButton: Button
    private lateinit var status: TextView
    private var found = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        address = EditText(this).apply {
            hint = "PC address, for example 192.168.1.20"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setText(getPreferences(MODE_PRIVATE).getString("address", ""))
        }
        val findButton = Button(this).apply {
            text = "Find my PC"
            setOnClickListener { findPc() }
        }
        viewButton = Button(this).apply {
            text = "See PC screen here"
            setOnClickListener { host()?.let { startActivity(viewIntent(it)) } }
        }
        shareButton = Button(this).apply { setOnClickListener { toggleShare() } }
        status = TextView(this).apply { textSize = 18f }
        val padding = (24 * resources.displayMetrics.density).toInt()
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(padding, padding, padding, padding)
            listOf<View>(address, findButton, viewButton, shareButton, status).forEach { addView(it) }
        }
        // The outer view takes the system bar insets, the inner one keeps its padding.
        setContentView(LinearLayout(this).apply {
            fitsSystemWindows = true
            addView(content, LinearLayout.LayoutParams(-1, -2))
        })
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
        if (address.text.isEmpty()) findPc()
    }

    override fun onResume() {
        super.onResume()
        ShareService.listener = ::render
        render()
    }

    override fun onPause() {
        ShareService.listener = null
        super.onPause()
    }

    private fun viewIntent(host: String) =
        Intent(this, ViewActivity::class.java).putExtra(ViewActivity.EXTRA_HOST, host)

    private fun host(): String? {
        val host = address.text.toString().trim()
        if (host.isEmpty()) {
            status.text = "Enter the PC address, or tap Find my PC."
            return null
        }
        getPreferences(MODE_PRIVATE).edit().putString("address", host).apply()
        return host
    }

    private fun findPc() {
        found = "Looking for your PC…"
        if (::status.isInitialized) status.text = found
        thread {
            val pc = Protocol.discover()
            runOnUiThread {
                if (pc == null) {
                    found = "No PC found. Type its address (shown in the PC window)."
                } else {
                    address.setText(pc.first)
                    found = "Found ${pc.second}"
                }
                status.text = found
            }
        }
    }

    private fun toggleShare() {
        if (ShareService.running) {
            startService(Intent(this, ShareService::class.java).setAction(ShareService.ACTION_STOP))
            return
        }
        if (host() == null) return
        val manager = getSystemService(MediaProjectionManager::class.java)
        startActivityForResult(manager.createScreenCaptureIntent(), 1)
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        val host = host() ?: return
        if (resultCode != RESULT_OK || data == null) return
        startForegroundService(
            Intent(this, ShareService::class.java)
                .putExtra(ShareService.EXTRA_HOST, host)
                .putExtra(ShareService.EXTRA_CODE, resultCode)
                .putExtra(ShareService.EXTRA_DATA, data),
        )
    }

    private fun render() {
        shareButton.text = if (ShareService.running) "Stop sharing" else "Share this screen to PC"
        viewButton.isEnabled = !ShareService.running
        status.text = ShareService.message.ifEmpty { found }
    }
}
