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
    /** The track is wanted but the engine is not playing yet: from which second. Starts by
        itself as soon as the engine can. */
    private var wish: Double? = null
    /** The queue is paused and the engine does not know about it: from which second to continue. */
    private var parked: Double? = null
    private var loadedAt = 0L
    /** When it last really played: offline, we do not wait long for a track that is not downloaded. */
    private var soundedAt = 0L
    private var lastPosition = 0.0
    /** Something was already played in this launch: a restored queue does not count. */
    var started = false
        private set
    /** Music is playing or is just about to. */
    val wanted get() = wish != null || playing
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    fun id(track: JSONObject) = track.optString("videoId")
    fun duration(track: JSONObject) = track.optDouble("duration", 0.0).takeIf { it.isFinite() } ?: 0.0

    fun init() {
        Engine.onState = { onEngine() }
        Engine.onPlayer = { ready -> if (ready) begin() else interrupted() }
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

    /** Queue from last time: shown paused, the engine is left alone. */
    fun restore(tracks: List<JSONObject>, index: Int, at: Double) {
        if (current != null || tracks.isEmpty()) return
        queue = tracks
        this.index = index.coerceIn(0, tracks.size - 1)
        parked = at
        // It was already listened to, so the video was replaced with the audio version back
        // then.
        audio[id(queue[this.index])] = null
        changed()
    }

    fun play(tracks: List<JSONObject>, start: Int, at: Double = 0.0) {
        if (tracks.isEmpty()) return
        val from = start.coerceIn(0, tracks.size - 1)
        // Offline, we start from the nearest downloaded track, and when there are none, leave
        // what is playing alone.
        val first = (from until tracks.size).firstOrNull { playable(tracks[it]) } ?: tracks.indexOfFirst { playable(it) }
        if (first < 0) return postpone { play(tracks, start, at) }
        if (first != from) Downloads.toast(tr("Не завантажено – вмикаю найближчу завантажену"))
        queue = if (shuffle) shuffledFrom(tracks, first) else tracks
        jump(if (shuffle) 0 else first, if (first == from) at else 0.0)
    }

    /** When nothing is downloaded there is nothing to offer: the song waits for the network as before. */
    private fun playable(track: JSONObject) = Downloads.playable(id(track)) || !Downloads.any

    /** A song was requested offline and has no copy: instead of an endless "loading" play the downloads, and
        start the song once the internet is back. */
    private var later: (() -> Unit)? = null
    private fun postpone(run: () -> Unit) {
        later = run
        Downloads.offer()
    }

    /** The network is back: what was being waited for starts by itself; what is playing is left alone. */
    fun online() {
        val run = later
        later = null
        if (run != null && !wanted) run()
        else if (wish != null && Engine.playerReady) begin()
    }

    fun jump(i: Int, at: Double = 0.0) {
        if (i !in queue.indices) return
        if (!playable(queue[i])) return postpone { jump(i, at) }
        later = null
        index = i
        lastEnded = ""
        started = true
        parked = null
        wish = at
        soundedAt = android.os.SystemClock.elapsedRealtime()
        generation++
        if (Engine.playerReady) begin() else { Engine.wake(); changed() }
    }

    /** Starts the wanted track: right after the tap or as soon as the player appears on the page. */
    private fun begin() {
        val at = wish ?: return
        val i = index
        val vid = id(queue.getOrNull(i) ?: return)
        val gen = generation
        if (Downloads.has(vid)) { start(i, at, null); return }
        if (audio.containsKey(vid)) { start(i, at, audio[vid]); return }
        changed()
        var settled = false
        val finish = { song: JSONObject? ->
            if (!settled && gen == generation && Engine.playerReady && current?.let { id(it) } == vid) start(i, wish ?: at, song)
            settled = true
        }
        main.postDelayed({ finish(null) }, 2_500)
        audioVersion(vid) { finish(it) }
    }

    /** The page vanished in the middle of work: the music that was playing continues from the same place. */
    private fun interrupted() {
        if (current == null || parked != null) return
        generation++
        if (wish == null) if (heard) wish = lastPosition else parked = lastPosition
        changed()
    }

    private fun start(i: Int, at: Double, song: JSONObject?) {
        var from = at
        if (song != null && id(song) != id(queue[i])) {
            // The audio version sometimes comes without a duration – keep the one from the
            // original, otherwise the UI shows "--:--" until the engine reports its own
            // duration.
            if (duration(song) <= 0.0 && duration(queue[i]) > 0.0) song.put("duration", duration(queue[i]))
            queue = queue.toMutableList().also { it[i] = song }
            from = 0.0
        }
        val track = queue[i]
        Stats.begin(track)
        Engine.cmd("volume", volume)
        val load = JSONObject().put("id", id(track)).put("title", track.optString("title")).put("duration", duration(track))
        if (from > 0) load.put("start", from)
        if (Downloads.has(id(track))) load.put("local", true)
        loadedAt = android.os.SystemClock.elapsedRealtime()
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
        if (repeat == "one" || !Net.online) return
        val next = queue.getOrNull(index + 1) ?: (if (repeat == "all") queue.firstOrNull() else null) ?: return
        if (!audio.containsKey(id(next)) && !Downloads.has(id(next))) audioVersion(id(next)) {}
    }

    fun stop() {
        Stats.finish()
        generation++
        wish = null
        parked = null
        Engine.cmd("stop")
    }

    fun control(action: String, value: Double?) {
        when (action) {
            "toggle" -> if (wanted) pause() else resume()
            "next" -> next()
            "previous" -> previous()
            "seek" -> value?.let {
                when {
                    parked != null -> { parked = it; changed() }
                    wish != null -> { wish = it; if (Engine.playerReady) Engine.cmd("seek", it); changed() }
                    else -> Engine.cmd("seek", it)
                }
            }
            "volume" -> value?.let { volume = it.toInt().coerceIn(0, 100); Engine.cmd("volume", volume); changed() }
            "shuffle" -> { shuffle = !shuffle; changed() }
            "repeat" -> { repeat = when (repeat) { "off" -> "all"; "all" -> "one"; else -> "off" }; changed() }
        }
    }

    fun resume() {
        val track = current ?: return
        AuxResume.forget()
        val from = parked
        when {
            // A restored queue offline: its own track cannot be played, so take the nearest
            // downloaded one.
            (from != null || wish == null && !Engine.playerReady) && !playable(track) -> { Downloads.toast(tr("Не завантажено – вмикаю завантажені")); next() }
            from != null -> jump(index, from)
            wish == null && !playing -> if (Engine.playerReady) Engine.cmd("play") else jump(index, lastPosition)
        }
    }

    fun pause(now: Boolean = false) {
        later = null
        if (current == null) return
        AuxResume.forget()
        wish?.let {
            // It has not started playing yet: stay at the same place and do not start when
            // it finishes loading.
            generation++
            parked = it
            wish = null
        }
        Engine.cmd("pause", if (now) "now" else null)
        changed()
    }

    fun next() {
        val following = (index + 1 until queue.size).firstOrNull { playable(queue[it]) }
        when {
            following != null -> jump(following)
            repeat == "all" && queue.any(::playable) -> jump(queue.indexOfFirst(::playable))
            Net.online -> radio()
            else -> fromDownloads()
        }
    }

    /** The queue ended offline: next comes the rest of the downloads, and when everything has been
        played, pause. */
    private fun fromDownloads() {
        val known = queue.mapTo(HashSet()) { id(it) }
        val more = Downloads.tracks.map { it.raw }.filter { id(it) !in known }.shuffled()
        if (more.isNotEmpty()) {
            queue = queue + more
            return jump(queue.size - more.size)
        }
        generation++
        wish = null
        parked = 0.0
        Engine.cmd("pause", "now")
        changed()
    }

    fun previous() {
        val position = parked ?: wish ?: Engine.state.optDouble("position", 0.0)
        val before = (index - 1 downTo 0).firstOrNull { playable(queue[it]) }
        if (position > 4 || before == null) control("seek", 0.0) else jump(before)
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
            i == index -> {
                index = index.coerceAtMost(list.size - 1)
                if (parked == null) { jump(index); return }
                parked = 0.0
            }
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

    val playing get() = parked == null && !Engine.state.optBoolean("ad") &&
        Engine.state.optString("status") in setOf("playing", "buffering") && current != null

    /** The engine was playing when it last reported. */
    private var heard = false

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
        // The engine reports want.id (aliases included) once it recognises the track; during a transition
        // GeckoView returns the previous id for a moment longer. We trust the engine's position and duration
        // when it is clearly on our track: there is media (playing/buffering/paused) and this id does not
        // belong to another track of the queue.
        val same = engineId == id(track) ||
            (hasMedia && engineId.isNotEmpty() && queue.withIndex().none { (i, t) -> i != index && id(t) == engineId })
        var duration = duration(track)
        val stands = parked
        val coming = wish
        when {
            stands != null -> out.put("position", stands).put("status", "paused")
            engine.optBoolean("ad") -> { out.put("status", "ad").put("paused", false) }
            coming != null -> out.put("position", coming).put("status", "loading").put("paused", false)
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
        val status = engine.optString("status")
        heard = playing
        if (id.isNotEmpty() && id == current?.let { id(it) } && !engine.optBoolean("ad")) {
            if (status == "playing" || status == "paused") lastPosition = engine.optDouble("position", lastPosition)
            // It did not start by itself (a restriction or an error): from here it is an
            // ordinary pause, not an endless "loading".
            val refused = Net.online && status in setOf("paused", "error") && android.os.SystemClock.elapsedRealtime() - loadedAt > 5_000
            if (wish != null && loadedAt > 0 && (status == "playing" || refused)) wish = null
        }
        Stats.tick(playing)
        val now = android.os.SystemClock.elapsedRealtime()
        if (status == "playing" || !wanted) soundedAt = now
        // The network is gone and the track is not downloaded: it played what had been buffered, now move on
        // to a downloaded one without hanging.
        else if (current?.let { Downloads.has(id(it)) } == false && Downloads.any && now - soundedAt > (if (!Net.online) 4_000 else if (Net.dead) 15_000 else Long.MAX_VALUE)) {
            soundedAt = now
            skipDead()
            return
        }
        if (engine.optString("status") == "ended" && id.isNotEmpty() && id == current?.let { id(it) } && id != lastEnded) {
            lastEnded = id
            if (repeat == "one") jump(index) else next()
            return
        }
        changed()
    }

    /** The network is absent or dead: tracks that are not downloaded are skipped in the second case too. */
    private fun skipDead() {
        val next = (index + 1 until queue.size).firstOrNull { Downloads.has(id(queue[it])) }
        if (next != null) jump(next) else fromDownloads()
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
