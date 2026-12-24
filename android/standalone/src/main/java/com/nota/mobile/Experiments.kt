package com.nota.mobile

import android.content.Context
import android.os.SystemClock
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Неперевірене на телефонах: вимкнено й ніде не видно, доки не торкнутись заголовка «Налаштування» сім разів. */
object Experiments {
    private const val KEY = "experiments"
    private const val TAPS = 7
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    var on by mutableStateOf(prefs.getBoolean(KEY, false))
        private set
    private var taps = 0
    private var tappedAt = 0L

    fun tap() {
        val now = SystemClock.elapsedRealtime()
        taps = if (now - tappedAt < 1_000) taps + 1 else 1
        tappedAt = now
        if (taps < TAPS) return
        taps = 0
        on = !on
        prefs.edit().putBoolean(KEY, on).apply()
        if (!on) {
            SpotifyPlayer.clear()
            SpotifyService.stop(App.context)
        }
        Toast.makeText(App.context, if (on) tr("Експерименти ввімкнено") else tr("Експерименти вимкнено"), Toast.LENGTH_SHORT).show()
    }
}
