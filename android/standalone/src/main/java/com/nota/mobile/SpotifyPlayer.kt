package com.nota.mobile

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.PowerManager
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import kotlin.math.abs

/** Трек, який просили зіграти, і що про нього каже SDK. Та сама логіка, що й на ПК (`src/spotify/sdk.rs`). */
internal class SpotifyWant(val id: String, val title: String, var duration: Double, var last: Double) {
    enum class Said { Idle, Buffering, Playing, Paused, Ended }
    class Reading(val said: Said, val stray: Boolean = false)

    /** Уже звучав: до того пауза – це ще завантаження, а не кінець. */
    var seen = false
        private set
    /** Відтворення забрав інший пристрій Spotify. */
    var lost = false
        private set
    private var ended = false

    fun read(state: JSONObject?): Reading {
        if (state == null) {
            if (seen && !ended) lost = true
            return Reading(if (seen) Said.Paused else Said.Idle)
        }
        val position = state.optDouble("position", 0.0) / 1000
        val length = state.optDouble("duration", 0.0) / 1000
        val paused = state.optBoolean("paused")
        val playing = state.optString("id")
        val nearEnd = duration > 0 && last >= duration - 3
        // Spotify міг підставити двійника з іншого видання.
        val ours = playing == id || state.optString("linked") == id || title.isNotEmpty() && state.optString("title") == title && abs(length - duration) <= 3
        if (!ours) {
            // Наш трек догравав, і Spotify сам перейшов до схожого.
            if (seen && nearEnd) ended = true
            return Reading(if (ended) Said.Ended else if (seen) Said.Paused else Said.Idle, stray = !paused)
        }
        lost = false
        if (ended) return Reading(Said.Ended, stray = !paused)
        if (!paused) {
            seen = true
            last = position
            if (length > 0) duration = length
            return Reading(if (state.optBoolean("loading")) Said.Buffering else Said.Playing)
        }
        if (!seen) return Reading(Said.Idle)
        val previous = state.optJSONArray("previous")
        val before = (0 until (previous?.length() ?: 0)).any { previous!!.optString(it) == playing }
        if (position == 0.0 && (nearEnd || before)) {
            ended = true
            return Reading(Said.Ended)
        }
        last = position
        return Reading(Said.Paused)
    }
}

/** Черга Spotify на самому телефоні. Окрема від `Player`: YouTube Music про неї не знає. Усе – у головному потоці. */
object SpotifyPlayer {
    enum class Phase { Idle, Loading, Playing, Paused }

    var queue by mutableStateOf<List<JSONObject>>(emptyList())
        private set
    var index by mutableIntStateOf(-1)
        private set
    var phase by mutableStateOf(Phase.Idle)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    var duration by mutableStateOf(0.0)
        private set

    val current get() = queue.getOrNull(index)
    val wanted get() = phase == Phase.Loading || phase == Phase.Playing
    val listeners = mutableListOf<() -> Unit>()

    private val scope = MainScope()
    private var job: Job? = null
    private var want: SpotifyWant? = null
    private var at = 0.0
    private var seenAt = 0L
    /** Скільки треків поспіль не заграло. */
    private var misses = 0
    /** Скільки разів поспіль плеєр піднімали, а звуку не було. */
    private var revived = 0
    /** Пауза, поставлена під час завантаження: трек, що все ж заграв, слід заглушити. */
    private var haltedAt = 0L
    private var resumeOnFocus = false
    /** YouTube Music на телефоні замовк; заграє знову – поступаємось. */
    private var otherQuiet = true

    init {
        SpotifyPage.onState = ::heard
        SpotifyPage.onGone = ::revive
    }

    fun position(): Double {
        val passed = if (phase == Phase.Playing) (SystemClock.elapsedRealtime() - seenAt).coerceAtMost(5_000) / 1000.0 else 0.0
        return (at + passed).let { if (duration > 0) it.coerceAtMost(duration) else it }
    }

    fun play(tracks: List<JSONObject>, start: Int) {
        if (start !in tracks.indices) return
        queue = tracks
        misses = 0
        revived = 0
        begin(start, 0.0)
    }

    private fun begin(i: Int, from: Double) {
        val track = queue.getOrNull(i) ?: return
        val id = track.optString("videoId")
        job?.cancel()
        index = i
        at = from
        duration = track.optDouble("duration", 0.0)
        want = SpotifyWant(id, track.optString("title"), duration, from)
        haltedAt = 0
        error = null
        phase = Phase.Loading
        hushYouTube()
        SpotifyService.start(App.context)
        focus()
        changed()
        SpotifyLog.add("вмикаю ${i + 1}/${queue.size} «${track.optString("title")}» з ${from.toInt()} с")
        job = scope.launch {
            try {
                command(id, from)
                delay(15_000)
                if (phase == Phase.Loading) throw SpotifyFault(Trouble.Silent)
            } catch (e: SpotifyFault) {
                failed(e)
            }
        }
    }

    private suspend fun command(id: String, from: Double) {
        var tries = 0
        while (true) {
            val device = SpotifyPage.connect()
            try {
                return SpotifyApi.play(device, id, (from * 1000).toLong())
            } catch (e: SpotifyFault) {
                if (e.trouble != Trouble.NotFound) throw e
                // Щойно під'єднаний плеєр Spotify бачить не одразу; якщо й далі ні – під'єднуємо заново.
                if (++tries > 3) throw SpotifyFault(Trouble.Player)
                if (tries == 2) SpotifyPage.close()
                delay(1_000)
            }
        }
    }

    private fun failed(fault: SpotifyFault) {
        SpotifyLog.add("не заграв: ${fault.message}")
        if (fault.trouble in setOf(Trouble.Silent, Trouble.Restricted) && ++misses < 3 && index + 1 in queue.indices) return begin(index + 1, 0.0)
        stopHere(fault.message)
    }

    private fun stopHere(why: String?) {
        phase = Phase.Paused
        error = why
        changed()
    }

    fun toggle() = if (wanted) pause() else resume()

    fun resume() {
        val now = want
        if (current == null || wanted) return
        revived = 0
        if (now == null || !now.seen || now.lost || !SpotifyPage.ready) return begin(index, at)
        haltedAt = 0
        error = null
        phase = Phase.Loading
        hushYouTube()
        focus()
        SpotifyPage.cmd("play")
        changed()
        job?.cancel()
        job = scope.launch {
            delay(5_000)
            if (phase == Phase.Loading) begin(index, at)
        }
    }

    fun pause() {
        resumeOnFocus = false
        if (!wanted) return
        at = position()
        job?.cancel()
        haltedAt = SystemClock.elapsedRealtime()
        phase = Phase.Paused
        SpotifyPage.cmd("pause")
        SpotifyLog.add("пауза")
        changed()
    }

    fun next() = move(index + 1)
    fun previous() = if (position() > 5) seek(0.0) else move((index - 1).coerceAtLeast(0))

    private fun move(to: Int) {
        if (to !in queue.indices) return
        misses = 0
        revived = 0
        begin(to, 0.0)
    }

    fun seek(seconds: Double) {
        val to = seconds.coerceIn(0.0, (duration - 1).coerceAtLeast(0.0))
        at = to
        seenAt = SystemClock.elapsedRealtime()
        want?.last = to
        SpotifyPage.cmd("seek", (to * 1000).toLong())
        changed()
    }

    fun stop() {
        job?.cancel()
        at = position()
        want = null
        if (phase != Phase.Idle) phase = Phase.Paused
        SpotifyPage.close()
        unfocus()
        changed()
    }

    fun clear() {
        stop()
        queue = emptyList()
        index = -1
        phase = Phase.Idle
        error = null
    }

    private fun heard(state: JSONObject?) {
        val now = want ?: return
        val reading = now.read(state)
        if (reading.stray) SpotifyPage.cmd("hush", state?.optString("id"))
        when (reading.said) {
            SpotifyWant.Said.Playing, SpotifyWant.Said.Buffering -> {
                if (haltedAt > 0) {
                    if (SystemClock.elapsedRealtime() - haltedAt > 1_500) SpotifyPage.cmd("pause")
                    return
                }
                if (phase != Phase.Playing) SpotifyLog.add("звучить з ${now.last.toInt()} с")
                at = now.last
                seenAt = SystemClock.elapsedRealtime()
                duration = now.duration
                misses = 0
                revived = 0
                error = null
                phase = Phase.Playing
                changed()
            }
            SpotifyWant.Said.Paused -> if (phase == Phase.Playing) {
                at = now.last
                if (now.lost) SpotifyLog.add("відтворення забрав інший пристрій Spotify")
                else SpotifyLog.add("плеєр сам став на паузу на ${at.toInt()} с")
                stopHere(if (now.lost) tr("Spotify заграв на іншому пристрої") else null)
            }
            SpotifyWant.Said.Ended -> if (phase == Phase.Playing) {
                SpotifyLog.add("трек дограв")
                if (index + 1 in queue.indices) begin(index + 1, 0.0)
                else {
                    want = null
                    at = 0.0
                    stopHere(null)
                }
            }
            SpotifyWant.Said.Idle -> Unit
        }
    }

    /** Плеєр зник посеред роботи: піднімаємо його й продовжуємо з того ж місця. */
    private fun revive() {
        if (!wanted) return
        if (++revived > 3) return stopHere(SpotifyFault(Trouble.Player).message)
        begin(index, position())
    }

    /** Раз на 10 с від служби: чи музика справді йде. */
    internal fun check() {
        if (phase != Phase.Playing || SystemClock.elapsedRealtime() - seenAt < 20_000) return
        SpotifyLog.add("плеєр мовчить ${(SystemClock.elapsedRealtime() - seenAt) / 1000} с")
        SpotifyPage.close()
        revive()
    }

    internal fun status(context: Context): String {
        val power = context.getSystemService(PowerManager::class.java)
        return "$phase ${clock((position() * 1000).toLong())}/${clock((duration * 1000).toLong())}, екран ${if (power.isInteractive) "увімкнено" else "згас"}" +
            (if (power.isDeviceIdleMode) ", Doze" else "") + ", звук: ${route(context)}"
    }

    private fun route(context: Context): String {
        val kinds = context.getSystemService(AudioManager::class.java).getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.type }
        return when {
            kinds.any { it == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP || it == AudioDeviceInfo.TYPE_BLE_HEADSET || it == AudioDeviceInfo.TYPE_BLE_SPEAKER } -> "Bluetooth"
            kinds.any { it == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || it == AudioDeviceInfo.TYPE_WIRED_HEADSET || it == AudioDeviceInfo.TYPE_USB_HEADSET } -> "дріт"
            else -> "динамік"
        }
    }

    // ---- Хто ще грає

    private fun hushYouTube() {
        otherQuiet = !Player.wanted
        if (Player.current == null) return
        Player.pause(now = true)
        PlayerService.stop(App.context)
    }

    internal fun otherPlayed() {
        if (!Player.wanted) otherQuiet = true
        else if (otherQuiet && wanted) {
            SpotifyLog.add("заграв YouTube Music – поступаюсь")
            pause()
        }
    }

    private val audio by lazy { App.context.getSystemService(AudioManager::class.java) }
    private val request by lazy {
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setOnAudioFocusChangeListener { change ->
                when (change) {
                    AudioManager.AUDIOFOCUS_LOSS -> if (wanted) { SpotifyLog.add("звук забрав інший застосунок"); pause() }
                    AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> if (wanted) { SpotifyLog.add("звук на мить забрали"); pause(); resumeOnFocus = true }
                    AudioManager.AUDIOFOCUS_GAIN -> if (resumeOnFocus) { resumeOnFocus = false; resume() }
                }
            }.build()
    }

    private fun focus() { audio.requestAudioFocus(request) }
    private fun unfocus() { audio.abandonAudioFocusRequest(request) }

    private fun changed() = listeners.toList().forEach { it() }
}
