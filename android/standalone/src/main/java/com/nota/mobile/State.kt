package com.nota.mobile

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.widget.Toast
import coil.imageLoader
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import android.view.Choreographer
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

data class TrackUi(
    val videoId: String,
    val title: String,
    val artist: String,
    val cover: String,
    val duration: Double,
    val raw: JSONObject,
) {
    /** A file on the PC controlled by this remote: it is not in YouTube Music. */
    val local get() = raw.optString("source") == "local"

    companion object {
        fun from(json: JSONObject) = TrackUi(
            videoId = json.optString("videoId"),
            title = json.optString("title"),
            artist = json.optString("artist"),
            cover = json.optString("cover"),
            duration = json.optDouble("duration", 0.0).takeIf { it.isFinite() } ?: 0.0,
            raw = json,
        )

        fun list(array: JSONArray?): List<TrackUi> =
            (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }
                .filter { it.optString("type", "track") == "track" && it.optString("videoId").isNotEmpty() }
                .map(::from)
    }
}

data class LyricWord(val t: Double, val d: Double, val text: String, val space: Boolean)
data class LyricLine(val t: Double, val text: String, val words: List<LyricWord> = emptyList())
data class LyricsUi(val status: String = "idle", val lines: List<LyricLine> = emptyList(), val plain: String = "", val source: String = "")

object UiState {
    var track by mutableStateOf<TrackUi?>(null)
    var playing by mutableStateOf(false)
    var status by mutableStateOf("idle")
    /** The track was already asked to play, but the engine is not playing yet. */
    val connecting get() = status == "loading"
    var ad by mutableStateOf(false)
    var loggedIn by mutableStateOf(false)
    var ready by mutableStateOf(false)
    /** The PC controlled by the remote switched to Spotify: it has no YouTube Music catalogue now. */
    var spotify by mutableStateOf(false)
    var volume by mutableStateOf(100)
    var shuffle by mutableStateOf(false)
    var repeat by mutableStateOf("off")
    var durationMs by mutableStateOf(0L)
    var queue by mutableStateOf<List<TrackUi>>(emptyList())
    var queueIndex by mutableStateOf(-1)
    var lyrics by mutableStateOf(LyricsUi())

    private var basePositionMs = 0L
    private var baseAt = 0L
    var tick by mutableStateOf(0L)

    var seed by mutableStateOf(Seed.DEFAULT)

    var volumeHintAt by mutableStateOf(0L)

    var remote by mutableStateOf(false)

    var translate by mutableStateOf(false)

    fun displayedPositionMs(): Long {
        tick
        if (!playing) return basePositionMs.coerceIn(0, durationMs.coerceAtLeast(0))
        val elapsed = System.currentTimeMillis() - baseAt
        return (basePositionMs + elapsed).coerceIn(0, durationMs.coerceAtLeast(0))
    }

    fun previewPosition(ms: Long) {
        basePositionMs = ms
        baseAt = System.currentTimeMillis()
    }

    fun applyPlayerState(p: JSONObject) {
        val t = p.optJSONObject("track")
        track = if (t != null) TrackUi.from(t) else null
        status = p.optString("status", "idle")
        ad = status == "ad"
        playing = status == "playing" || status == "buffering"
        loggedIn = p.optBoolean("loggedIn")
        ready = p.optBoolean("ready")
        spotify = p.optString("service") == "spotify"
        volume = p.optInt("volume", 100)
        shuffle = p.optBoolean("shuffle")
        repeat = p.optString("repeat", "off")
        durationMs = (p.optDouble("duration", 0.0) * 1000).toLong()
        queueIndex = if (p.isNull("index")) -1 else p.optInt("index", -1)
        basePositionMs = (p.optDouble("position", 0.0) * 1000).toLong()
        baseAt = System.currentTimeMillis()
    }

    fun applyQueue(q: JSONObject) {
        queue = TrackUi.list(q.optJSONArray("tracks"))
        queueIndex = if (q.isNull("index")) -1 else q.optInt("index", -1)
    }

    fun applyLyrics(l: JSONObject) {
        val lines = l.optJSONArray("lines")
        val parsed = (0 until (lines?.length() ?: 0)).mapNotNull { lines?.optJSONObject(it) }
            .map { line ->
                val words = objects(line.optJSONArray("words")).map {
                    LyricWord(it.optDouble("t", 0.0), it.optDouble("d", 0.3), it.optString("text"), it.optBoolean("space"))
                }
                LyricLine(line.optDouble("t", 0.0), line.optString("text"), words)
            }
        lyrics = LyricsUi(l.optString("status", "idle"), parsed, l.optString("plain"), l.optString("source"))
    }
}

interface Backend {
    fun start()
    fun stop()
    fun control(action: String, value: Double? = null)
    fun play(tracks: List<JSONObject>, start: Int)
    fun queueAdd(tracks: List<JSONObject>, next: Boolean)
    fun queuePlay(index: Int)
    fun queueRemove(index: Int)
    fun queueMove(from: Int, to: Int)
    fun queueClear()
    /** When `ok` is false, `data` is the text of the reason, if known. */
    fun ytRaw(method: String, args: JSONArray, done: (ok: Boolean, data: Any?) -> Unit)
    fun yt(method: String, args: JSONArray, done: (JSONObject?) -> Unit) = ytRaw(method, args) { ok, data -> done(if (ok) data as? JSONObject else null) }
    /** Whether the backend can answer now; screens wait for Ready instead of sending requests blindly. */
    val link: EngineStatus get() = EngineStatus.Ready
    fun recent(limit: Int, done: (JSONArray) -> Unit)
    fun stats(days: Int, offsetMinutes: Int, done: (JSONObject) -> Unit)
    fun wrapped(from: Long, to: Long, offsetMinutes: Int, done: (JSONObject) -> Unit)
    fun rate(videoId: String, status: String)
    fun sound(done: (JSONObject) -> Unit)
    fun setCompressor(on: Boolean)
    fun setEq(preset: String)
    fun setCrossfade(seconds: Int)
    fun refresh() {}
}

object Backends {
    var active: Backend? = null
        private set
    private var key = ""
    /** A screen that can reconnect the backend when it switched to another mode by itself (the PC
        disconnected the phone). */
    var switched: (() -> Unit)? = null

    fun obtain(key: String, create: () -> Backend): Backend {
        active?.takeIf { this.key == key }?.let { return it }
        active?.stop()
        active = null
        return create().also {
            it.start()
            active = it
            this.key = key
        }
    }
}

class LocalBackend(private val context: Context) : Backend {
    override val link: EngineStatus get() = if (Net.online) Engine.status else EngineStatus.Failed(tr("Немає інтернету"))
    private var recovery: Job? = null
    private val main = Handler(Looper.getMainLooper())
    private val listener = { push() }
    private var lyricsFor = ""
    private var shownQueue: List<JSONObject>? = null
    private var ticker: Runnable? = null
    private var warmup: Runnable? = null

    override fun start() {
        Player.init()
        Net.watch()
        Stats.init(context)
        Downloads.init()
        Resume.restore()
        // Creating the engine occupies the main thread: draw the saved content first, then
        // start it.
        Choreographer.getInstance().postFrameCallback { main.post { Engine.start(context) } }
        recovery = uiScope.launch { recover() }
        Player.listeners.add(listener)
        push()
        // Background network work (finding the PC for statistics, picking up "where you left
        // off") is delayed by a few seconds, so that it does not compete with loading the engine
        // page on a cold start.
        warmup = Runnable {
            warmup = null
            StatsSync.withPairedPc(context)
            Sync.start()
        }.also { main.postDelayed(it, 4_000) }
        ticker = object : Runnable {
            override fun run() {
                if (UiState.playing) UiState.tick = System.currentTimeMillis()
                main.postDelayed(this, 300)
            }
        }.also { main.post(it) }
    }

    /** The engine did not come up – try again ourselves: with pauses, and almost at once when the
        network appears. */
    private suspend fun recover() {
        var wait = 3_000L
        var online = Net.online
        snapshotFlow { Engine.status to Net.online }.collectLatest { (status, now) ->
            if (now && !online) {
                wait = 500
                Player.online()
            }
            online = now
            if (status == EngineStatus.Ready) wait = 3_000
            // With downloaded songs the page opens even offline.
            if (status !is EngineStatus.Failed || !now && !Downloads.any) return@collectLatest
            delay(wait)
            wait = (wait * 2).coerceIn(3_000, 60_000)
            Engine.retry()
        }
    }

    override fun stop() {
        recovery?.cancel()
        Player.listeners.remove(listener)
        ticker?.let { main.removeCallbacks(it) }
        warmup?.let { main.removeCallbacks(it); warmup = null }
        Sync.pushFinal()
        Sync.stop()
        Engine.cmd("pause")
        PlayerService.stop(context)
    }

    private fun push() {
        val handoff = Handoff.pending
        if (handoff != null) {
            Handoff.pending = null
            if (handoff.paused) Player.restore(handoff.tracks, handoff.index, handoff.position)
            else {
                Player.play(handoff.tracks, handoff.index, handoff.position)
                PlayerService.start(context)
                return
            }
        }
        val state = Player.playerState()
        UiState.applyPlayerState(state)
        Resume.onPlayer(state)
        // State arrives every second, while a queue of hundreds of downloaded songs rarely
        // changes.
        if (Player.queue !== shownQueue) {
            shownQueue = Player.queue
            UiState.applyQueue(Player.queueView())
        }
        Sync.onPlayer()
        val track = Player.current
        val id = track?.let { Player.id(it) }.orEmpty()
        // Without an engine there is no point in asking it for lyrics; show the saved ones
        // at once.
        if (id != lyricsFor && !Net.online && !LyricsCache.has(context, id)) {
            if (UiState.lyrics.status != "none") UiState.applyLyrics(JSONObject().put("status", "none"))
        } else if (id != lyricsFor && (id.isEmpty() || Engine.status == EngineStatus.Ready || LyricsCache.has(context, id))) {
            lyricsFor = id
            UiState.applyLyrics(JSONObject().put("status", if (id.isEmpty()) "idle" else "loading"))
            if (track != null) loadLyrics(id, track)
        }
    }

    private fun loadLyrics(id: String, track: JSONObject) {
        val cached = LyricsCache.get(context, id)
        if (cached != null) {
            UiState.applyLyrics(cached)
            prefetch()
            return
        }
        resolveLyrics(id, track) { found ->
            LyricsCache.put(context, id, found)
            if (lyricsFor == id) UiState.applyLyrics(found)
            prefetch()
        }
    }

    private fun resolveLyrics(id: String, track: JSONObject, done: (JSONObject) -> Unit) {
        val duration = Player.duration(track)
        var ytm: JSONObject? = null
        var ytmDone = false
        var lrclib: JSONObject? = null
        var words: JSONObject? = null
        var wordsDone = false
        // The word-by-word text does not match the track (or is absent) – take the
        // line-by-line one and, through prefer, favour YTM-synced over a different
        // mastering from BetterLyrics.
        fun finish() {
            val synced = lrclib ?: return
            if (!ytmDone || !wordsDone) return
            done(Lyrics.prefer(words, Lyrics.combine(ytm, synced), duration))
        }
        yt("lyrics", JSONArray().put(id)) { data -> ytm = data; ytmDone = true; finish() }
        val album = track.optJSONObject("album")?.optString("name").orEmpty()
        val title = track.optString("title")
        val artist = track.optString("artist")
        Thread {
            val found = Lyrics.better(title, artist, duration)
            // The word-by-word text matches – show it at once without waiting for the
            // line-by-line one (same latency as before).
            if (found != null && Lyrics.fits(found, duration)) {
                main.post { done(found) }
                return@Thread
            }
            val lines = Lyrics.lrclib(title, artist, album, duration)
            main.post { words = found; wordsDone = true; lrclib = lines; finish() }
        }.start()
    }

    private var prefetching = false
    private fun prefetch() {
        if (prefetching || !Net.online) return
        val upcoming = Player.queue.drop(Player.index + 1).take(3)
        upcoming.forEach { t ->
            val cover = t.optString("cover")
            if (cover.isNotEmpty()) for (px in listOf(60, 112, 240)) {
                context.imageLoader.enqueue(coil.request.ImageRequest.Builder(context).data(sized(cover, px)).build())
            }
        }
        val next = upcoming.firstOrNull { !LyricsCache.has(context, Player.id(it)) } ?: return
        prefetching = true
        val id = Player.id(next)
        resolveLyrics(id, next) { found ->
            LyricsCache.put(context, id, found)
            prefetching = false
            if (LyricsCache.has(context, id)) prefetch()
        }
    }

    override fun control(action: String, value: Double?) { Player.control(action, value); PlayerService.start(context) }
    override fun play(tracks: List<JSONObject>, start: Int) { Player.play(tracks, start); PlayerService.start(context) }
    override fun queueAdd(tracks: List<JSONObject>, next: Boolean) { Player.addAll(tracks, next); PlayerService.start(context) }
    override fun queuePlay(index: Int) { Player.jump(index); PlayerService.start(context) }
    override fun queueRemove(index: Int) = Player.removeAt(index)
    override fun queueMove(from: Int, to: Int) = Player.move(from, to)
    override fun queueClear() = Player.clearExceptCurrent()
    override fun ytRaw(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) = Data.rpc(method, args, done)
    override fun recent(limit: Int, done: (JSONArray) -> Unit) = done(Player.recent(limit))
    override fun stats(days: Int, offsetMinutes: Int, done: (JSONObject) -> Unit) = done(Stats.summarize(days, offsetMinutes))
    override fun wrapped(from: Long, to: Long, offsetMinutes: Int, done: (JSONObject) -> Unit) = done(Stats.wrapped(from, to, offsetMinutes))
    override fun rate(videoId: String, status: String) { Data.rpc("rate", JSONArray().put(videoId).put(status)) { _, _ -> } }
    override fun sound(done: (JSONObject) -> Unit) = done(Sound.local())
    override fun setCompressor(on: Boolean) = Sound.setCompressor(on)
    override fun setEq(preset: String) = Sound.setEq(preset)
    override fun setCrossfade(seconds: Int) = Sound.setCrossfade(seconds)
}

class RemoteBackend(
    private val context: Context,
    private val pc: Transfer.Pc,
) : Backend {
    private val main = Handler(Looper.getMainLooper())
    private var ticker: Runnable? = null
    @Volatile private var remote: Remote? = null
    private val pending = mutableListOf<(Remote) -> Unit>()

    private fun withRemote(block: (Remote) -> Unit) {
        val current = remote
        if (current != null) block(current) else synchronized(pending) { pending.add(block) }
    }

    val listeners = mutableListOf<() -> Unit>()

    private fun sink(event: String, payload: String) {
        main.post {
            val json = runCatching { JSONObject(payload) }.getOrNull() ?: return@post
            when (event) {
                "player-state" -> UiState.applyPlayerState(json)
                "queue" -> UiState.applyQueue(json)
                "lyrics" -> UiState.applyLyrics(json)
            }
            listeners.forEach { it() }
        }
    }

    private fun unpaired() {
        main.post {
            val prefs = context.getSharedPreferences("nota", Context.MODE_PRIVATE)
            prefs.getString("pc_name", null)?.let { Discovery.forget(context, it) }
            prefs.edit().remove("pc_token").putString("mode", "local").apply()
            Toast.makeText(context, Unpaired().message, Toast.LENGTH_LONG).show()
            Backends.switched?.invoke()
        }
    }

    /** The PC is temporarily unreachable (not 401): return to local mode, keep the pairing.
     * MainActivity.connect() will check the PC and reconnect automatically as soon as it
     * appears. */
    private fun unreachable() {
        main.post { Backends.switched?.invoke() }
    }

    override fun start() {
        RemoteService.start(context)
        // Connect at once to the known address (just confirmed by the quick probe on start)
        // – without a blocking network scan. IP changes and unreachability are handled by
        // listen().
        val connected = Remote(pc, ::sink, ::unpaired, ::unreachable).also { it.start() }
        remote = connected
        val waiting = synchronized(pending) { pending.toList().also { pending.clear() } }
        waiting.forEach { it(connected) }
        Thread { StatsSync.with(context, pc) }.start()
        ticker = object : Runnable {
            override fun run() {
                if (UiState.playing) UiState.tick = System.currentTimeMillis()
                main.postDelayed(this, 300)
            }
        }.also { main.post(it) }
    }

    override fun stop() {
        ticker?.let { main.removeCallbacks(it) }
        remote?.stop()
        RemoteService.stop(context)
    }

    override fun refresh() {
        remote?.reconnect()
    }

    private fun send(command: String, args: JSONObject) =
        withRemote { it.invoke(command, args, { _, _ -> }, { r -> main.post(r) }) }

    override fun control(action: String, value: Double?) =
        send("control", JSONObject().put("action", action).put("value", value ?: JSONObject.NULL))
    override fun play(tracks: List<JSONObject>, start: Int) =
        send("play_tracks", JSONObject().put("tracks", JSONArray(tracks)).put("start", start))
    override fun queueAdd(tracks: List<JSONObject>, next: Boolean) =
        send("queue_add", JSONObject().put("tracks", JSONArray(tracks)).put("next", next))
    override fun queuePlay(index: Int) = send("queue_play", JSONObject().put("index", index).put("videoId", queueId(index)))
    override fun queueRemove(index: Int) = send("queue_remove", JSONObject().put("index", index).put("videoId", queueId(index)))
    private fun queueId(index: Int) = UiState.queue.getOrNull(index)?.videoId.orEmpty()
    override fun queueMove(from: Int, to: Int) = send("queue_move", JSONObject().put("from", from).put("to", to))
    override fun queueClear() = send("queue_clear", JSONObject())
    override fun ytRaw(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) = withRemote {
        it.invoke("yt", JSONObject().put("method", method).put("args", args), done, { r -> main.post(r) })
    }
    override fun recent(limit: Int, done: (JSONArray) -> Unit) = withRemote {
        it.invoke("recent_tracks", JSONObject().put("limit", limit), { ok, data -> done(if (ok) data as? JSONArray ?: JSONArray() else JSONArray()) }, { r -> main.post(r) })
    }
    override fun wrapped(from: Long, to: Long, offsetMinutes: Int, done: (JSONObject) -> Unit) = withRemote {
        val args = JSONObject().put("from", from).put("to", to).put("offsetMinutes", offsetMinutes)
        it.invoke("wrapped", args, { ok, data -> done(if (ok) data as? JSONObject ?: JSONObject() else JSONObject()) }, { r -> main.post(r) })
    }
    override fun stats(days: Int, offsetMinutes: Int, done: (JSONObject) -> Unit) = withRemote {
        it.invoke("listening_stats", JSONObject().put("days", days).put("offsetMinutes", offsetMinutes), { ok, data -> done(if (ok) data as? JSONObject ?: JSONObject() else JSONObject()) }, { r -> main.post(r) })
    }
    override fun rate(videoId: String, status: String) =
        send("rate", JSONObject().put("videoId", videoId).put("status", status))
    override fun sound(done: (JSONObject) -> Unit) = withRemote {
        it.invoke("sound_get", JSONObject(), { ok, data -> done(if (ok) data as? JSONObject ?: JSONObject() else JSONObject()) }, { r -> main.post(r) })
    }
    override fun setCompressor(on: Boolean) = send("compressor_set", JSONObject().put("on", on))
    override fun setEq(preset: String) = send("eq_set", JSONObject().put("preset", preset))
    override fun setCrossfade(seconds: Int) = send("crossfade_set", JSONObject().put("seconds", seconds))
}
