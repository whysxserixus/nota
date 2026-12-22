package com.nota.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import kotlinx.coroutines.launch
import kotlin.concurrent.thread

/** «Продовжити»: черга, трек і позиція переживають перезапуск. Відновлення лише показує їх, двигун не чіпає. */
object Resume {
    private const val BEHIND = 20
    private const val AHEAD = 200
    private const val STEP_MS = 5_000L

    /** Уже щось заграло після запуску – пропонувати продовження нема чого. */
    var begun by mutableStateOf(false)
        private set

    /** Свіжіший трек з іншого пристрою: пропонуємо поруч, а свою чергу не чіпаємо. */
    var other by mutableStateOf<Handoff.Queue?>(null)

    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)
    private var queue: List<JSONObject>? = null
    private var index = -1
    private var savedAt = 0L
    private var wasPlaying = false

    fun restore() {
        if (Player.current != null) return
        Store.read("recents")?.optJSONArray("items")?.let(Player::loadRecents)
        val saved = Store.read("queue")
        val tracks = TrackUi.list(saved?.optJSONArray("tracks")).map { it.raw }
        val current = tracks.getOrNull(saved?.optInt("index", -1) ?: -1)
        if (current != null) {
            var at = if (prefs.getString("resumeId", "") == Player.id(current)) prefs.getFloat("resumeAt", 0f).toDouble() else 0.0
            if (Player.duration(current) > 0 && at > Player.duration(current) - 5) at = 0.0
            show(tracks, saved!!.optInt("index"), at)
            return
        }
        // Перший запуск після оновлення: черги ще не зберігали, але прослухане вже є в статистиці.
        thread {
            val recent = Stats.recentTracks(30)
            if (recent.isNotEmpty()) uiScope.launch {
                if (Player.recent(1).length() == 0) Player.loadRecents(JSONArray(recent))
                if (Player.current == null) show(recent, 0, 0.0)
            }
        }
    }

    private fun show(tracks: List<JSONObject>, i: Int, at: Double) {
        Player.restore(tracks, i, at)
        queue = Player.queue
        index = Player.index
    }

    /** На кожну зміну плеєра: черга – коли змінилась, позиція – раз на кілька секунд і на паузі. */
    fun onPlayer(state: JSONObject) {
        if (Player.playing) begun = true
        if (Player.queue !== queue || Player.index != index) {
            queue = Player.queue
            index = Player.index
            val from = maxOf(0, index - BEHIND)
            val part = Player.queue.drop(from).take(BEHIND + AHEAD)
            Store.write("queue", JSONObject().put("tracks", JSONArray(part)).put("index", index - from))
            if (Player.started) Store.write("recents", JSONObject().put("items", Player.recentsJson()))
        }
        val status = state.optString("status")
        val id = Player.current?.let(Player::id) ?: return
        if (!Player.started || (status != "playing" && status != "paused")) return
        val now = System.currentTimeMillis()
        val playing = status == "playing"
        if (playing == wasPlaying && (!playing || now - savedAt < STEP_MS)) return
        wasPlaying = playing
        savedAt = now
        prefs.edit().putString("resumeId", id).putFloat("resumeAt", state.optDouble("position", 0.0).toFloat()).apply()
    }
}
