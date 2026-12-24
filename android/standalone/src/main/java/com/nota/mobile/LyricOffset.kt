package com.nota.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue

object LyricOffset {
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)
    private val cache = HashMap<String, Double>()
    var version by mutableIntStateOf(0)
        private set

    fun of(videoId: String?): Double {
        if (videoId.isNullOrEmpty()) return 0.0
        return cache.getOrPut(videoId) { prefs.getFloat("lyricOffset:$videoId", 0f).toDouble() }
    }

    fun shift(videoId: String?, delta: Double) {
        if (videoId.isNullOrEmpty()) return
        store(videoId, Math.round((of(videoId) + delta) * 10) / 10.0)
        Sync.onOffsetChanged(videoId)
    }

    /** Applies an offset received from outside (sync) – without pushing it back. */
    fun set(videoId: String?, value: Double) {
        if (videoId.isNullOrEmpty()) return
        val next = Math.round(value * 10) / 10.0
        if (of(videoId) != next) store(videoId, next)
    }

    private fun store(videoId: String, next: Double) {
        cache[videoId] = next
        prefs.edit().apply { if (next == 0.0) remove("lyricOffset:$videoId") else putFloat("lyricOffset:$videoId", next.toFloat()) }.apply()
        version++
    }

    fun reset(videoId: String?) = shift(videoId, -of(videoId))

    fun label(videoId: String?): String {
        val value = of(videoId)
        return tr("{n} с", "n" to if (value == 0.0) "0" else "${if (value > 0) "+" else "−"}${"%.1f".format(kotlin.math.abs(value))}")
    }
}
