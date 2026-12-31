package dev.mobilescreen

import android.content.Context
import android.content.SharedPreferences

/** Read while a session runs, so changes apply at once. */
class Settings(context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var host: String
        get() = prefs.getString("host", "") ?: ""
        set(value) = put { putString("host", value) }

    /** The longer side of a picture, in pixels. */
    var side: Int
        get() = prefs.getInt("side", 1600)
        set(value) = put { putInt("side", value.coerceIn(480, 2560)) }

    var quality: Int
        get() = prefs.getInt("quality", 70)
        set(value) = put { putInt("quality", value.coerceIn(20, 95)) }

    var fps: Int
        get() = prefs.getInt("fps", 30)
        set(value) = put { putInt("fps", value.coerceIn(5, 60)) }

    var overlay: Boolean
        get() = prefs.getBoolean("overlay", false)
        set(value) = put { putBoolean("overlay", value) }

    /** The PC screen fills the phone screen, cutting off the edges. */
    var fill: Boolean
        get() = prefs.getBoolean("fill", false)
        set(value) = put { putBoolean("fill", value) }

    /** Applies a `side`, `quality` or `fps` message from the PC. */
    fun set(key: String, value: String): Boolean {
        val number = value.toIntOrNull() ?: return false
        when (key) {
            "side" -> side = number
            "quality" -> quality = number
            "fps" -> fps = number
            else -> return false
        }
        return true
    }

    private inline fun put(change: SharedPreferences.Editor.() -> Unit) =
        prefs.edit().apply(change).apply()

    companion object {
        class Preset(val name: String, val side: Int, val quality: Int, val fps: Int)

        val PRESETS = listOf(
            Preset("Fast", 960, 50, 30),
            Preset("Balanced", 1280, 65, 30),
            Preset("Sharp", 1600, 70, 30),
            Preset("Best", 2560, 85, 30),
        )

        val SIDES = listOf(960, 1280, 1600, 2560)
        val RATES = listOf(15, 30, 60)
    }

    /** The preset in use, or the closest by size. */
    fun preset() = PRESETS.indexOfFirst { it.side >= side }.let { if (it < 0) PRESETS.lastIndex else it }

    fun use(preset: Preset) {
        side = preset.side
        quality = preset.quality
        fps = preset.fps
    }
}
