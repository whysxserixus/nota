package com.nota.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import kotlinx.coroutines.launch
import kotlin.concurrent.thread

/** "Continue": the queue, track and position survive a restart. Restoring only shows them, the engine is left
    alone. */
object Resume {
    private const val BEHIND = 20
    private const val AHEAD = 600
    private const val STEP_MS = 5_000L

    /** Something has already played after launch – there is nothing to offer to continue. */
    var begun by mutableStateOf(false)
        private set

    /** A more recent track from another device: offer it alongside, leaving our own queue alone. */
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
        // First launch after an update: the queue was never saved yet, but the statistics
        // already hold what was played.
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

    /** On every player change: the queue – when it changed, the position – once every few
        seconds and on pause. */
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
