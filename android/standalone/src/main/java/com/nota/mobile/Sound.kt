package com.nota.mobile

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

object Sound {
    val PRESETS get() = listOf("off" to tr("Вимкнено"), "bass" to tr("Більше басів"), "vocal" to tr("Голос"))
    val CROSSFADE get() = listOf(0 to tr("Вимкнено")) + listOf(2, 3, 5, 8).map { it to tr("{n} с", "n" to it) }

    /** Gains of the 6 bands in dB, as in `src/sound.rs`. */
    private val GAINS = mapOf(
        "bass" to listOf(6.0, 4.5, 0.0, 0.0, 0.0, 0.0),
        "vocal" to listOf(-3.0, -1.5, 1.0, 3.5, 3.0, 1.0),
    )

    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    fun local(): JSONObject = JSONObject()
        .put("compressor", prefs.getBoolean("compressor", false))
        .put("eq", eq())
        .put("crossfade", prefs.getInt("crossfade", 3))

    fun setCompressor(on: Boolean) {
        prefs.edit().putBoolean("compressor", on).apply()
        Engine.cmd("compressor", on)
    }

    fun setEq(preset: String) {
        prefs.edit().putString("eq", preset).apply()
        Engine.cmd("eq", gains())
    }

    fun setCrossfade(seconds: Int) {
        prefs.edit().putInt("crossfade", seconds).apply()
        Engine.cmd("crossfade", seconds)
    }

    fun apply() {
        Engine.cmd("compressor", prefs.getBoolean("compressor", false))
        Engine.cmd("eq", gains())
        Engine.cmd("crossfade", prefs.getInt("crossfade", 3))
    }

    private fun eq(): String = prefs.getString("eq", "off")?.takeIf { it in GAINS } ?: "off"

    private fun gains(): JSONArray? = GAINS[eq()]?.let { JSONArray(it) }
}
