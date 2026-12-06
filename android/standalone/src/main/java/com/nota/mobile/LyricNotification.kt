package com.nota.mobile

import android.content.Context
import android.os.Handler
import android.os.Looper

object LyricNotification {
    private const val PREF = "lyricNotification"

    private val main = Handler(Looper.getMainLooper())
    private val listeners = mutableListOf<() -> Unit>()
    private var context: Context? = null

    var line: String? = null
        private set

    fun enabled(context: Context) = context.getSharedPreferences("nota", Context.MODE_PRIVATE).getBoolean(PREF, true)

    fun setEnabled(context: Context, on: Boolean) {
        context.getSharedPreferences("nota", Context.MODE_PRIVATE).edit().putBoolean(PREF, on).apply()
    }

    private val tick = object : Runnable {
        override fun run() {
            val app = context ?: return
            val next = if (enabled(app)) current() else null
            if (next != line) {
                line = next
                listeners.toList().forEach { it() }
            }
            main.postDelayed(this, 400)
        }
    }

    fun start(context: Context, onChange: () -> Unit) {
        listeners += onChange
        if (this.context != null) return
        this.context = context.applicationContext
        context.getSystemService(android.app.NotificationManager::class.java)?.apply {
            cancel(3)
            deleteNotificationChannel("lyrics")
            deleteNotificationChannel("lyric_line")
        }
        main.post(tick)
    }

    fun stop(onChange: () -> Unit) {
        listeners -= onChange
        if (listeners.isNotEmpty()) return
        main.removeCallbacks(tick)
        context = null
        line = null
    }

    private const val FIT = 34

    private fun current(): String? {
        val ly = UiState.lyrics
        if (ly.status != "synced" || ly.lines.isEmpty() || UiState.track == null) return null
        val time = UiState.displayedPositionMs() / 1000.0 + 0.12 + LyricOffset.of(UiState.track?.videoId)
        val index = ly.lines.indexOfLast { it.t <= time }
        val line = ly.lines.getOrNull(index)?.takeIf { it.text.isNotBlank() } ?: return null
        if (line.text.length <= FIT) return line.text

        val words = line.text.split(Regex("\\s+")).filter { it.isNotEmpty() }
        val parts = (line.text.length + FIT - 1) / FIT
        val target = line.text.length.toDouble() / parts
        val chunks = mutableListOf<MutableList<Int>>(mutableListOf())
        var length = 0
        words.forEachIndexed { i, word ->
            val next = length + (if (length > 0) 1 else 0) + word.length
            val full = length > 0 && (next > FIT || (length >= target * 0.8 && next > target * 1.15 && chunks.size < parts))
            if (full) { chunks += mutableListOf<Int>(); length = 0 }
            length += (if (length > 0) 1 else 0) + word.length
            chunks.last() += i
        }
        val starts: List<Double> = if (line.words.size == words.size) {
            line.words.map { it.t }
        } else {
            val end = ly.lines.getOrNull(index + 1)?.t ?: (line.t + 4)
            val total = words.sumOf { it.length + 1 }.toDouble()
            var cursor = 0.0
            words.map { w -> (line.t + (end - line.t) * 0.9 * cursor / total).also { cursor += w.length + 1 } }
        }
        val chunk = chunks.lastOrNull { starts[it.first()] <= time } ?: chunks.first()
        return chunk.joinToString(" ") { words[it] }
    }
}
