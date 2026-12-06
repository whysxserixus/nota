package com.nota.mobile

import android.content.Context
import org.json.JSONObject

object Sound {
    val PRESETS get() = listOf("off" to tr("Вимкнено"), "bass" to tr("Більше басів"), "vocal" to tr("Голос"))
    val CROSSFADE get() = listOf(0 to tr("Вимкнено")) + listOf(2, 3, 5, 8).map { it to tr("{n} с", "n" to it) }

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
        Engine.cmd("eq", preset)
    }

    fun setCrossfade(seconds: Int) {
        prefs.edit().putInt("crossfade", seconds).apply()
        Engine.cmd("crossfade", seconds)
    }

    fun apply() {
        Engine.cmd("compressor", prefs.getBoolean("compressor", false))
        Engine.cmd("eq", eq())
        Engine.cmd("crossfade", prefs.getInt("crossfade", 3))
    }

    private fun eq(): String = prefs.getString("eq", "off").takeIf { id -> id in listOf("off", "bass", "vocal") } ?: "off"
}
