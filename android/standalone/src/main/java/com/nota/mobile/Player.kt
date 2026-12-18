package com.nota.mobile

import org.json.JSONArray
import org.json.JSONObject

object Player {
    var queue: List<JSONObject> = emptyList()
        private set
    var index = -1
        private set
    var shuffle = false
        private set
    var repeat = "off"
        private set
    var volume = 100
        private set

    val current: JSONObject? get() = queue.getOrNull(index)

    val listeners = mutableListOf<() -> Unit>()
    private var lastEnded = ""
    private var radioPending = false
    private var recents: MutableList<JSONObject> = mutableListOf()
    private val audio = HashMap<String, JSONObject?>()
    private var generation = 0
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun id(track: JSONObject) = track.optString("videoId")
    fun duration(track: JSONObject) = track.optDouble("duration", 0.0).takeIf { it.isFinite() } ?: 0.0

    fun init() {
        Engine.onState = { onEngine() }
        Engine.onMedia = { action -> if (action == "next") next() else if (action == "previous") previous() }
    }

    fun loadRecents(stored: JSONArray) {
        recents = (0 until stored.length()).mapNotNull { stored.optJSONObject(it) }.toMutableList()
    }

    fun recentsJson() = JSONArray(recents)

    fun recent(limit: Int): JSONArray {
        val out = JSONArray()
        recents.take(limit).forEach { out.put(it) }
        return out
    }

    fun play(tracks: List<JSONObject>, start: Int, at: Double = 0.0, paused: Boolean = false) {
        if (tracks.isEmpty()) return
        queue = if (shuffle) shuffledFrom(tracks, start) else tracks
        val i = if (shuffle) 0 else start.coerceIn(0, tracks.size - 1)
        jump(i, at, paused)
    }

    fun jump(i: Int, at: Double = 0.0, paused: Boolean = false) {
        val track = queue.getOrNull(i) ?: return
        index = i
        lastEnded = ""
        val gen = ++generation
        val vid = id(track)
        if (audio.containsKey(vid)) { start(i, at, audio[vid], paused); return }
        changed()
        var settled = false
        val finish = { song: JSONObject? ->
            if (!settled && gen == generation && current?.let { id(it) } == vid) start(i, at, song, paused)
            settled = true
        }
        main.postDelayed({ finish(null) }, 2_500)
        audioVersion(vid) { finish(it) }
    }

    private fun start(i: Int, at: Double, song: JSONObject?, paused: Boolean = false) {
        var from = at
        if (song != null && id(song) != id(queue[i])) {
            // Audio-версія інколи приходить без тривалості – не втрачаємо її з оригіналу,
            // інакше UI показує «--:--», поки двигун не віддасть власну тривалість.
            if (duration(song) <= 0.0 && duration(queue[i]) > 0.0) song.put("duration", duration(queue[i]))
            queue = queue.toMutableList().also { it[i] = song }
            from = 0.0
        }
        val track = queue[i]
        Stats.begin(track)
        Engine.cmd("volume", volume)
        val load = JSONObject().put("id", id(track)).put("title", track.optString("title")).put("duration", duration(track))
        if (from > 0) load.put("start", from)
        if (paused) load.put("paused", true)
        Engine.cmd("load", load)
        Sound.apply()
        remember(track)
        changed()
        prefetchAudioVersion()
    }

    private fun audioVersion(vid: String, done: (JSONObject?) -> Unit) {
        if (audio.containsKey(vid)) { done(audio[vid]); return }
        Data.rpc("audioVersion", JSONArray().put(vid)) { ok, data ->
            if (!ok) { done(null); return@rpc }
            val song = (data as? JSONObject)?.takeIf { id(it).isNotEmpty() && id(it) != vid }
            if (audio.size > 2000) audio.clear()
            song?.let { audio[id(it)] = null }
            audio[vid] = song
            done(song)
        }
    }

    private fun prefetchAudioVersion() {
        if (repeat == "one") return
        val next = queue.getOrNull(index + 1) ?: (if (repeat == "all") queue.firstOrNull() else null) ?: return
        if (!audio.containsKey(id(next))) audioVersion(id(next)) {}
    }

    fun stop() {
        Stats.finish()
        Engine.cmd("stop")
    }

    fun control(action: String, value: Double?) {
        when (action) {
            "toggle" -> if (current != null) { AuxResume.forget(); Engine.cmd("toggle") }
            "next" -> next()
            "previous" -> previous()
            "seek" -> value?.let { Engine.cmd("seek", it) }
            "volume" -> value?.let { volume = it.toInt().coerceIn(0, 100); Engine.cmd("volume", volume); changed() }
            "shuffle" -> { shuffle = !shuffle; changed() }
            "repeat" -> { repeat = when (repeat) { "off" -> "all"; "all" -> "one"; else -> "off" }; changed() }
        }
    }

    fun next() {
        when {
            index + 1 < queue.size -> jump(index + 1)
            repeat == "all" && queue.isNotEmpty() -> jump(0)
            else -> radio()
        }
    }

    fun previous() {
        val position = Engine.state.optDouble("position", 0.0)
        if (position > 4 || index <= 0) Engine.cmd("seek", 0) else jump(index - 1)
    }

    fun addAll(tracks: List<JSONObject>, next: Boolean) {
        if (tracks.isEmpty()) return
        if (current == null) { play(tracks, 0); return }
        val list = queue.toMutableList()
        if (next) list.addAll(index + 1, tracks) else list.addAll(tracks)
        queue = list
        changed()
    }

    fun removeAt(i: Int) {
        if (i !in queue.indices) return
        val list = queue.toMutableList()
        list.removeAt(i)
        queue = list
        when {
            list.isEmpty() -> { index = -1; stop(); }
            i < index -> index--
            i == index -> { index = index.coerceAtMost(list.size - 1); jump(index); return }
        }
        changed()
    }

    fun move(from: Int, to: Int) {
        if (from !in queue.indices || to !in queue.indices || from == to) return
        val list = queue.toMutableList()
        list.add(to, list.removeAt(from))
        queue = list
        index = when {
            index == from -> to
            from < index && to >= index -> index - 1
            from > index && to <= index -> index + 1
            else -> index
        }
        changed()
    }

    fun clearExceptCurrent() {
        current?.let { queue = listOf(it); index = 0 } ?: run { queue = emptyList(); index = -1 }
        changed()
    }

    val playing get() = !Engine.state.optBoolean("ad") &&
        Engine.state.optString("status") in setOf("playing", "buffering") && current != null

    fun playerState(): JSONObject {
        val engine = Engine.state
        val out = JSONObject()
            .put("index", if (index >= 0) index else JSONObject.NULL)
            .put("queueLen", queue.size)
            .put("shuffle", shuffle)
            .put("repeat", repeat)
            .put("volume", volume)
            .put("loggedIn", engine.optBoolean("loggedIn"))
            .put("ready", engine.optBoolean("ready"))
            .put("paused", true)
            .put("status", "idle")
            .put("rating", "")
            .put("track", JSONObject.NULL)
        val track = current ?: return out
        out.put("track", track)
        val engineId = engine.optString("videoId")
        val engineStatus = engine.optString("status")
        val hasMedia = engineStatus in setOf("playing", "buffering", "paused")
        // Двигун рапортує want.id (з урахуванням alias), коли впізнав трек; під час переходу
        // GeckoView ще мить віддає попередній id. Довіряємо позиції/тривалості двигуна, коли він
        // явно на нашому треку: є медіа (грає/буферизує/на паузі) і цей id не належить іншому треку з черги.
        val same = engineId == id(track) ||
            (hasMedia && engineId.isNotEmpty() && queue.withIndex().none { (i, t) -> i != index && id(t) == engineId })
        var duration = duration(track)
        when {
            engine.optBoolean("ad") -> { out.put("status", "ad").put("paused", false) }
            same -> {
                out.put("position", engine.optDouble("position", 0.0))
                if (engine.optDouble("duration", 0.0) > 0) duration = engine.optDouble("duration", 0.0)
                val s = if (hasMedia) engineStatus else "paused"
                out.put("status", s).put("paused", s != "playing" && s != "buffering")
            }
            else -> out.put("status", "loading").put("paused", false)
        }
        out.put("duration", duration)
        return out
    }

    fun queueView(): JSONObject =
        JSONObject().put("tracks", JSONArray(queue)).put("index", if (index >= 0) index else JSONObject.NULL)

    private fun onEngine() {
        val engine = Engine.state
        val id = engine.optString("videoId")
        Stats.tick(playing)
        if (engine.optString("status") == "ended" && id.isNotEmpty() && id == current?.let { id(it) } && id != lastEnded) {
            lastEnded = id
            if (repeat == "one") jump(index) else next()
            return
        }
        changed()
    }

    private fun radio() {
        val seed = current ?: return
        if (radioPending) return
        radioPending = true
        Data.rpc("radio", JSONArray().put(id(seed))) { ok, data ->
            radioPending = false
            val tracks = tracksOf(if (ok) (data as? JSONObject)?.optJSONArray("tracks") else null)
            val known = queue.map { id(it) }.toSet()
            val fresh = tracks.filter { id(it) !in known }
            val recent = Stats.recentIds(3)
            val add = fresh.filter { id(it) !in recent }.takeIf { it.size >= 5 } ?: fresh
            if (add.isEmpty()) return@rpc
            queue = queue + add
            jump(index + 1)
        }
    }

    private fun remember(track: JSONObject) {
        val vid = id(track)
        recents.removeAll { id(it) == vid }
        recents.add(0, track)
        while (recents.size > 30) recents.removeAt(recents.size - 1)
    }

    private fun shuffledFrom(tracks: List<JSONObject>, start: Int): List<JSONObject> {
        val first = tracks.getOrNull(start) ?: return tracks.shuffled()
        return listOf(first) + (tracks.filterIndexed { i, _ -> i != start }).shuffled()
    }

    private fun tracksOf(array: JSONArray?): List<JSONObject> =
        (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }
            .filter { it.optString("type", "track") == "track" && it.optString("videoId").isNotEmpty() }

    fun tracksFrom(array: JSONArray?): List<JSONObject> = tracksOf(array)

    private fun changed() = listeners.toList().forEach { it() }
}
