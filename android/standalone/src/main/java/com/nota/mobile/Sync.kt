package com.nota.mobile

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.security.SecureRandom
import kotlin.concurrent.thread

/**
 * Синхронізація «де зупинився» між пристроями через той самий relay, що й «Слухати разом» на ПК.
 * Контракт: PUT/GET `{RELAY}/sync`, `Authorization: Bearer <syncKey>`,
 * тіло/відповідь `{videoId, title, artist, cover, positionMs, durationMs, paused, device(+updatedAt)}`.
 *
 * Телефон (локальний режим) публікує стан при зміні треку/паузи й раз на 15 с, а на старті тягне стан:
 * якщо його лишив інший пристрій і він свіжіший — підхоплює трек через `Handoff` (щойно двигун готовий).
 */
object Sync {
    private const val RELAY = "https://nota-listen.notaplayer.workers.dev"
    private const val TIMEOUT = 8000

    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)
    private val main = Handler(Looper.getMainLooper())
    private var ticker: Runnable? = null
    private var lastMark: String? = null
    private var pulled = false

    fun key(): String = prefs.getString("syncKey", "").orEmpty()
    fun enabled() = key().isNotEmpty()
    fun valid(k: String) = k.length in 22..64 && k.all { it.isLetterOrDigit() || it == '-' || it == '_' }

    fun setKey(k: String) {
        prefs.edit().putString("syncKey", k.trim()).apply()
        lastMark = null
    }

    fun generate(): String {
        val bytes = ByteArray(16).also { SecureRandom().nextBytes(it) }
        val hex = bytes.joinToString("") { "%02x".format(it) }
        setKey(hex)
        return hex
    }

    private fun device() = Build.MODEL.trim().take(32).ifEmpty { "Телефон" }

    /** Старт із `LocalBackend`: тикер публікації + разова спроба підхопити стан з іншого пристрою. */
    fun start() {
        stop()
        pull()
        ticker = object : Runnable {
            override fun run() {
                pushNow()
                main.postDelayed(this, 15_000)
            }
        }.also { main.postDelayed(it, 15_000) }
    }

    fun stop() {
        ticker?.let { main.removeCallbacks(it) }
        ticker = null
    }

    /** З `push()` локального бекенду на кожну зміну: терміновий PUT лише коли інший трек або пауза. */
    fun onPlayer() {
        if (!enabled() || UiState.remote) return
        val track = Player.current ?: return
        val vid = Player.id(track)
        if (vid.isEmpty() || !Player.started) return
        val mark = "$vid|${!Player.playing}"
        if (mark != lastMark) {
            lastMark = mark
            pushNow()
        }
    }

    /** Користувач змінив офсет треку, що зараз грає – терміново публікуємо (щоб ПК/інший телефон підхопив). */
    fun onOffsetChanged(videoId: String) {
        if (!enabled() || UiState.remote) return
        if (Player.current?.let { Player.id(it) } == videoId) {
            lastMark = null
            pushNow()
        }
    }

    /** Фінальний PUT при згортанні застосунку. */
    fun pushFinal() = pushNow()

    private fun pushNow() {
        // Лише показана після запуску черга – ще не «де зупинився»: не затираємо нею стан іншого пристрою.
        if (!enabled() || UiState.remote || !Player.started) return
        val track = Player.current ?: return
        val vid = Player.id(track)
        if (vid.isEmpty()) return
        val engine = Engine.state
        val same = engine.optString("videoId") == vid
        val positionMs = if (same) (engine.optDouble("position", 0.0) * 1000).toLong() else 0L
        val durationSec = if (same && engine.optDouble("duration", 0.0) > 0) engine.optDouble("duration") else Player.duration(track)
        val cover = track.optString("cover").let { if (it.startsWith("https://")) it else "" }
        val body = JSONObject()
            .put("videoId", vid)
            .put("title", track.optString("title"))
            .put("artist", track.optString("artist"))
            .put("cover", cover)
            .put("positionMs", positionMs.coerceAtLeast(0))
            .put("durationMs", (durationSec * 1000).toLong().coerceAtLeast(0))
            .put("paused", !Player.playing)
            .put("offsetMs", (LyricOffset.of(vid) * 1000).toLong())
            .put("device", device())
        val key = key()
        thread {
            runCatching {
                val c = URL("$RELAY/sync").openConnection() as HttpURLConnection
                c.requestMethod = "PUT"
                c.connectTimeout = TIMEOUT
                c.readTimeout = TIMEOUT
                c.setRequestProperty("Authorization", "Bearer $key")
                c.setRequestProperty("Content-Type", "application/json")
                c.doOutput = true
                c.outputStream.use { it.write(body.toString().toByteArray()) }
                c.inputStream.use { it.readBytes() }
                c.disconnect()
            }
            prefs.edit().putLong("syncAt", System.currentTimeMillis()).apply()
        }
    }

    private fun pull() {
        if (pulled || !enabled() || UiState.remote) return
        pulled = true
        val key = key()
        val localAt = prefs.getLong("syncAt", 0L)
        val self = device()
        thread {
            val remote = runCatching {
                val c = URL("$RELAY/sync").openConnection() as HttpURLConnection
                c.requestMethod = "GET"
                c.connectTimeout = TIMEOUT
                c.readTimeout = TIMEOUT
                c.setRequestProperty("Authorization", "Bearer $key")
                if (c.responseCode != 200) {
                    c.disconnect()
                    return@runCatching null
                }
                val text = c.inputStream.use { it.readBytes().decodeToString() }
                c.disconnect()
                JSONObject(text)
            }.getOrNull() ?: return@thread
            val vid = remote.optString("videoId")
            // Порожній трек, власне відлуння або локально вже свіжіше – нічого не підхоплюємо.
            if (vid.isEmpty() || vid.length > 20) return@thread
            if (remote.optString("device") == self || remote.optLong("updatedAt") <= localAt) return@thread
            val track = JSONObject()
                .put("videoId", vid)
                .put("title", remote.optString("title").ifEmpty { vid })
                .put("artist", remote.optString("artist"))
                .put("cover", remote.optString("cover").let { if (it.startsWith("https://")) it else "" })
                .put("duration", remote.optDouble("durationMs", 0.0) / 1000.0)
            val at = remote.optDouble("positionMs", 0.0) / 1000.0
            val offset = remote.optDouble("offsetMs", 0.0) / 1000.0
            main.post {
                LyricOffset.set(vid, offset)
                if (Player.started || Handoff.pending != null) return@post
                val offer = Handoff.Queue(listOf(track), 0, at, paused = true)
                val current = Player.current
                if (current == null) Handoff.pending = offer else if (Player.id(current) != vid) Resume.other = offer
            }
        }
    }
}
