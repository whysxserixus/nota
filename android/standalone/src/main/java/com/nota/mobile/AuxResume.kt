package com.nota.mobile

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

object AuxResume {
    private const val KEY = "auxResume"
    private const val WINDOW_MS = 3 * 60 * 60 * 1000L

    private val OUTPUTS = setOf(
        AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_LINE_ANALOG, AudioDeviceInfo.TYPE_LINE_DIGITAL, AudioDeviceInfo.TYPE_AUX_LINE,
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_DEVICE,
    )

    private var pausedAt = 0L

    fun enabled(context: Context) = context.getSharedPreferences("nota", Context.MODE_PRIVATE).getBoolean(KEY, true)

    fun setEnabled(context: Context, on: Boolean) {
        context.getSharedPreferences("nota", Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }

    fun pausedByUnplug() {
        pausedAt = SystemClock.elapsedRealtime()
    }

    fun forget() {
        pausedAt = 0L
    }

    fun callback(context: Context, resume: () -> Unit): AudioDeviceCallback {
        val main = Handler(Looper.getMainLooper())
        val registeredAt = SystemClock.elapsedRealtime()
        return object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) {
                if (SystemClock.elapsedRealtime() - registeredAt < 1500) return
                if (added.none { it.isSink && it.type in OUTPUTS }) return
                val since = SystemClock.elapsedRealtime() - pausedAt
                if (pausedAt == 0L || since > WINDOW_MS || !enabled(context)) return
                pausedAt = 0L
                main.postDelayed({ if (!Player.playing && Player.current != null) resume() }, 1500)
            }
        }
    }

    fun register(context: Context, callback: AudioDeviceCallback) {
        context.getSystemService(AudioManager::class.java).registerAudioDeviceCallback(callback, Handler(Looper.getMainLooper()))
    }

    fun unregister(context: Context, callback: AudioDeviceCallback) {
        context.getSystemService(AudioManager::class.java).unregisterAudioDeviceCallback(callback)
    }
}
