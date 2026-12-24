package com.nota.mobile

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

object Stats {
    private const val MIN_SECONDS = 30.0
    private const val MAX_GAP = 3.0
    private const val TOP_TRACKS = 20
    private const val TOP_ARTISTS = 12

    private var file: File? = null

    private var track: JSONObject? = null
    private var startedAt = 0L
    private var seconds = 0.0
    private var lastMillis = 0L

    fun init(context: Context) {
        file = File(context.applicationContext.filesDir, "plays.jsonl")
    }

    fun begin(next: JSONObject) {
        finish()
        track = next
        startedAt = System.currentTimeMillis() / 1000
        seconds = 0.0
        lastMillis = 0L
        LastFm.nowPlaying(next)
    }

    fun tick(playing: Boolean) {
        if (track == null) return
        val now = System.currentTimeMillis()
        if (!playing) { lastMillis = 0L; return }
        if (lastMillis != 0L) seconds += ((now - lastMillis) / 1000.0).coerceAtMost(MAX_GAP)
        lastMillis = now
    }

    fun finish() {
        val t = track ?: return
        val secs = seconds
        track = null; seconds = 0.0; lastMillis = 0L
        LastFm.scrobble(t, startedAt, secs)
        val duration = t.optDouble("duration", 0.0)
        val half = duration > 0 && secs >= maxOf(duration * 0.5, 10.0)
        if (secs < MIN_SECONDS && !half) return
        val play = JSONObject().put("at", startedAt).put("seconds", secs.toInt()).put("track", t)
        runCatching { file?.appendText(play.toString() + "\n") }
    }

    fun since(at: Long): JSONArray = JSONArray(load().filter { it.optLong("at") > at })

    /** How many times a song was played: by id and by title with artist, because one song may have
        several ids. */
    fun counts(): Map<String, Int> {
        val out = HashMap<String, Int>()
        for (play in load()) {
            val track = play.optJSONObject("track") ?: continue
            out.merge(track.optString("videoId"), 1, Int::plus)
            out.merge(songKey(track), 1, Int::plus)
        }
        return out
    }

    fun songKey(track: JSONObject) = track.optString("title").lowercase() + "|" + track.optString("artist").substringBefore(',').lowercase()

    fun latest(): Long = load().maxOfOrNull { it.optLong("at") } ?: 0L

    /** Adds plays from the PC that are not here yet (the key is the start time and videoId). */
    fun merge(plays: JSONArray) {
        val f = file ?: return
        val current = load()
        val key = { p: JSONObject -> "${p.optLong("at")}:${p.optJSONObject("track")?.optString("videoId")}" }
        val known = current.mapTo(HashSet(), key)
        val added = (0 until plays.length()).mapNotNull { plays.optJSONObject(it) }.filter { known.add(key(it)) }
        if (added.isEmpty()) return
        val text = buildString { (current + added).sortedBy { it.optLong("at") }.forEach { append(it).append('\n') } }
        runCatching {
            val tmp = File(f.path + ".tmp")
            tmp.writeText(text)
            tmp.renameTo(f)
        }
    }

    /** Recently played tracks without repeats, newest first. */
    fun recentTracks(limit: Int): List<JSONObject> = load().sortedByDescending { it.optLong("at") }
        .mapNotNull { it.optJSONObject("track") }.filter { it.optString("videoId").isNotEmpty() }
        .distinctBy { it.optString("videoId") }.take(limit)

    fun recentIds(hours: Int): Set<String> {
        val since = System.currentTimeMillis() / 1000 - hours * 3600L
        return load().filter { it.optLong("at") >= since }.mapNotNull { it.optJSONObject("track")?.optString("videoId")?.ifEmpty { null } }.toSet()
    }

    fun topArtistIds(days: Int, limit: Int): List<String> =
        objects(summarize(days, 0).optJSONArray("topArtists")).mapNotNull { it.optString("id").ifEmpty { null } }.take(limit)

    data class MixSeeds(val favorites: List<JSONObject>, val forgotten: List<JSONObject>, val known: Set<String>)

    fun mixSeeds(now: Long = System.currentTimeMillis() / 1000): MixSeeds {
        class Row(val track: JSONObject) { var month = 0; var total = 0; var last = 0L }
        val rows = LinkedHashMap<String, Row>()
        for (play in load()) {
            val track = play.optJSONObject("track") ?: continue
            val id = track.optString("videoId")
            if (id.isEmpty()) continue
            val row = rows.getOrPut(id) { Row(track) }
            val at = play.optLong("at")
            if (at >= now - 30 * 86_400) row.month++
            row.total++
            row.last = maxOf(row.last, at)
        }
        var favorites = rows.values.filter { it.month > 0 }
            .sortedWith(compareByDescending<Row> { it.month }.thenByDescending { it.total }.thenByDescending { it.last }).take(40)
        if (favorites.size < 10) favorites = rows.values.sortedWith(compareByDescending<Row> { it.total }.thenByDescending { it.last }).take(40)
        val forgotten = rows.values.filter { it.total >= 2 && it.last < now - 21 * 86_400 }
            .sortedWith(compareByDescending<Row> { it.total }.thenBy { it.last }).take(40)
        return MixSeeds(favorites.map { it.track }, forgotten.map { it.track }, rows.keys.toSet())
    }

    private fun load(): List<JSONObject> {
        val f = file ?: return emptyList()
        if (!f.exists()) return emptyList()
        return runCatching {
            f.readLines().mapNotNull { line -> runCatching { JSONObject(line) }.getOrNull() }
        }.getOrDefault(emptyList())
    }

    fun summarize(days: Int, offsetMinutes: Int): JSONObject {
        val now = System.currentTimeMillis() / 1000
        val from = if (days == 0) 0L else now - days.toLong() * 86_400
        return summarize(load(), from, Long.MAX_VALUE, -offsetMinutes.toLong() * 60)
    }

    fun wrapped(from: Long, to: Long, offsetMinutes: Int): JSONObject {
        val plays = load()
        val offset = -offsetMinutes.toLong() * 60
        val out = summarize(plays, from, to, offset).put("from", from).put("to", to)
        val inside = plays.filter { it.optLong("at") in from until to }

        val days = HashMap<Long, Long>()
        inside.forEach { p -> days.merge(Math.floorDiv(p.optLong("at") + offset, 86_400L), p.optLong("seconds"), Long::plus) }
        days.entries.maxWithOrNull(compareBy<Map.Entry<Long, Long>> { it.value }.thenByDescending { it.key })?.let {
            out.put("bestDay", JSONObject().put("date", it.key * 86_400 - offset).put("minutes", (it.value / 60).toInt()))
        }
        var streak = 0
        var run = 0
        var previous: Long? = null
        days.keys.sorted().forEach { day -> run = if (previous == day - 1) run + 1 else 1; streak = maxOf(streak, run); previous = day }

        fun keys(p: JSONObject) = artistsOf(p.optJSONObject("track") ?: JSONObject()).map { (name, id) -> if (id.isEmpty()) name.lowercase() else id }
        val before = plays.filter { it.optLong("at") < from }.flatMap(::keys).toSet()
        val newArtists = inside.flatMap(::keys).toSet().count { it !in before }
        val length = to - from
        val previousSeconds = plays.filter { it.optLong("at") in (from - length) until from }.sumOf { it.optLong("seconds") }
        return out.put("streak", streak).put("newArtists", newArtists).put("previousMinutes", (previousSeconds / 60).toInt())
    }

    private fun summarize(plays: List<JSONObject>, from: Long, to: Long, offset: Long): JSONObject {
        var secondsTotal = 0L
        val byHour = LongArray(24)
        var since: Long? = null
        val tracks = LinkedHashMap<String, TrackAgg>()
        val artists = LinkedHashMap<String, ArtistAgg>()

        for (play in plays) {
            val at = play.optLong("at")
            since = if (since == null) at else minOf(since!!, at)
            if (at < from || at >= to) continue
            val secs = play.optInt("seconds").toLong()
            val t = play.optJSONObject("track") ?: continue
            secondsTotal += secs
            val hour = (((at + offset) % 86_400 + 86_400) % 86_400 / 3600).toInt()
            byHour[hour] += secs

            val vid = t.optString("videoId")
            val agg = tracks.getOrPut(vid) { TrackAgg(t) }
            agg.plays++; agg.seconds += secs

            for ((name, id) in artistsOf(t)) {
                val key = if (id.isEmpty()) name.lowercase() else id
                val a = artists.getOrPut(key) { ArtistAgg(name, id) }
                a.plays++; a.seconds += secs
            }
        }

        val topTracks = tracks.values.sortedWith(
            compareByDescending<TrackAgg> { it.plays }.thenByDescending { it.seconds }.thenBy { it.track.optString("title") }
        ).take(TOP_TRACKS)
        val topTracksJson = JSONArray()
        topTracks.forEach { topTracksJson.put(JSONObject().put("track", it.track).put("plays", it.plays).put("minutes", (it.seconds / 60).toInt())) }

        val topArtists = artists.values.sortedWith(
            compareByDescending<ArtistAgg> { it.plays }.thenByDescending { it.seconds }.thenBy { it.name }
        ).take(TOP_ARTISTS)
        val topArtistsJson = JSONArray()
        topArtists.forEach { a ->
            val cover = topTracks.firstOrNull { t -> artistsOf(t.track).any { it.first == a.name } }?.track?.optString("cover").orEmpty()
            topArtistsJson.put(JSONObject().put("name", a.name).put("id", a.id).put("cover", cover).put("plays", a.plays).put("minutes", (a.seconds / 60).toInt()))
        }

        return JSONObject()
            .put("plays", plays.count { it.optLong("at") in from until to })
            .put("minutes", (secondsTotal / 60).toInt())
            .put("tracks", tracks.size)
            .put("artists", artists.size)
            .put("topTracks", topTracksJson)
            .put("topArtists", topArtistsJson)
            .put("byHour", JSONArray(byHour.map { (it / 60).toInt() }))
            .put("since", since ?: JSONObject.NULL)
    }

    private fun artistsOf(track: JSONObject): List<Pair<String, String>> {
        val list = track.optJSONArray("artists")
        val out = ArrayList<Pair<String, String>>()
        if (list != null) for (i in 0 until list.length()) {
            val a = list.optJSONObject(i) ?: continue
            val name = a.optString("name").trim()
            if (name.isNotEmpty()) out.add(name to a.optString("id"))
        }
        if (out.isEmpty()) track.optString("artist").trim().takeIf { it.isNotEmpty() }?.let { out.add(it to "") }
        return out
    }

    private class TrackAgg(val track: JSONObject) { var plays = 0; var seconds = 0L }
    private class ArtistAgg(val name: String, val id: String) { var plays = 0; var seconds = 0L }
}
