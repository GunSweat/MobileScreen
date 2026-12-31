package dev.mobilescreen

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.Spinner
import android.widget.Switch
import android.widget.TextView
import dev.pmb.Discovery
import dev.pmb.Overlay
import dev.pmb.Ui
import kotlin.concurrent.thread

class MainActivity : Activity() {
    private lateinit var settings: Settings
    private lateinit var page: Ui.Page
    private lateinit var address: EditText
    private lateinit var viewButton: Button
    private lateinit var shareButton: Button
    private lateinit var pauseButton: Button
    private lateinit var sideChoice: Spinner
    private lateinit var rateChoice: Spinner
    private lateinit var overlaySwitch: Switch
    private lateinit var status: TextView
    private var found = ""
    private var wantsOverlay = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = Settings(this)
        page = Ui.Page(this, "MobileScreen")
        connectionCard()
        pictureCard()
        appCard()
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
        if (address.text.isEmpty()) findPc()
    }

    private fun connectionCard() {
        val card = Ui.card(page.content, "Your PC")
        Ui.hint(card, "Its address is shown in the PC window.")
        address = EditText(this).apply {
            hint = "192.168.1.20"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            setTextColor(Ui.TEXT)
            setHintTextColor(Ui.MUTED)
            setText(settings.host)
            addTextChangedListener(object : TextWatcher {
                override fun afterTextChanged(text: Editable) {
                    settings.host = text.toString().trim()
                }

                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            })
        }
        Ui.add(card, address, 0)
        Ui.button(card, "Find my PC") { findPc() }
        viewButton = Ui.button(card, "See PC screen here", primary = true) {
            host()?.let { startActivity(Intent(this, ViewActivity::class.java).putExtra(ViewActivity.EXTRA_HOST, it)) }
        }
        shareButton = Ui.button(card, "Share this screen to PC", primary = true) { toggleShare() }
        pauseButton = Ui.button(card, "Pause") { ShareService.setPause(!ShareService.paused) }
        status = Ui.hint(card, "")
    }

    private fun pictureCard() {
        val card = Ui.card(page.content, "Picture")
        sideChoice = Ui.choice(
            card, "Resolution (longer side)", Settings.SIDES.map { "$it px" },
            Settings.SIDES.indexOf(settings.side),
        ) {
            settings.side = Settings.SIDES[it]
            ShareService.refresh()
        }
        rateChoice = Ui.choice(
            card, "Frame rate", Settings.RATES.map { "$it per second" }, Settings.RATES.indexOf(settings.fps),
        ) {
            settings.fps = Settings.RATES[it]
            ShareService.refresh()
        }
        Ui.slider(card, 20..95, settings.quality, { "Quality: $it" }) {
            settings.quality = it
            ShareService.refresh()
        }
        Ui.hint(card, "Lower values are smoother on slow Wi-Fi.")
    }

    private fun appCard() {
        val card = Ui.card(page.content, "App")
        overlaySwitch = Ui.toggle(card, "Floating controls", settings.overlay && Overlay.allowed(this)) {
            setOverlay(it)
        }
        Ui.hint(
            card,
            "A bubble shows that your screen is being shared, with pause and stop. The PC sees it too.",
        )
    }

    private fun setOverlay(on: Boolean) {
        if (on && !Overlay.allowed(this)) {
            wantsOverlay = true
            startActivity(Overlay.permissionIntent(this))
            return
        }
        settings.overlay = on
        ShareService.refresh()
    }

    // Lint takes refresh() for a capture-thread call because the service also
    // creates the listener that runs there; it is main thread code.
    @android.annotation.SuppressLint("ThreadConstraint")
    override fun onResume() {
        super.onResume()
        // Back from the permission page.
        if (wantsOverlay) {
            wantsOverlay = false
            settings.overlay = Overlay.allowed(this)
        }
        overlaySwitch.isChecked = settings.overlay && Overlay.allowed(this)
        // The viewer, the overlay or the PC may have changed these.
        sideChoice.setSelection(Settings.SIDES.indexOf(settings.side).coerceAtLeast(0))
        rateChoice.setSelection(Settings.RATES.indexOf(settings.fps).coerceAtLeast(0))
        ShareService.listener = ::render
        ShareService.refresh()
    }

    override fun onPause() {
        ShareService.listener = null
        super.onPause()
    }

    private fun host(): String? {
        if (settings.host.isEmpty()) {
            status.text = "Enter the PC address, or tap Find my PC."
            return null
        }
        return settings.host
    }

    private fun findPc() {
        found = "Looking for your PC…"
        status.text = found
        thread {
            val pcs = Discovery.find(ShareService.APP, ShareService.PORT)
            runOnUiThread {
                val first = pcs.firstOrNull()
                if (first == null) {
                    found = "No PC found. Type its address (shown in the PC window)."
                } else {
                    address.setText(first.address)
                    found = "Found ${pcs.joinToString { "${it.name} (${it.address})" }}"
                }
                if (!ShareService.running) status.text = found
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
        val running = ShareService.running
        shareButton.text = if (running) "Stop sharing" else "Share this screen to PC"
        viewButton.isEnabled = !running
        pauseButton.visibility = if (ShareService.connected) View.VISIBLE else View.GONE
        pauseButton.text = if (ShareService.paused) "Resume" else "Pause"
        when {
            !running -> page.state("Offline", Ui.MUTED)
            !ShareService.connected -> page.state("Connecting", Ui.WARN)
            ShareService.paused -> page.state("Paused", Ui.WARN)
            else -> page.state("Sharing", Ui.BAD)
        }
        status.text = ShareService.message.ifEmpty { found }
    }
}
