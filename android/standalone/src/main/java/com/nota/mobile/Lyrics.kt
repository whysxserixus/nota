package com.nota.mobile

import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import kotlin.math.abs
import kotlin.math.roundToLong

object Lyrics {
    private const val BASE = "https://lrclib.net"
    private const val LRCLIB = "LRCLIB"

    fun lrclib(title: String, artist: String, album: String, duration: Double): JSONObject {
        val first = firstArtist(artist)
        val titles = listOf(title.trim(), cleanTitle(title)).filter { it.isNotEmpty() }.distinct()
        if (duration > 0) for (t in titles) {
            val params = mutableListOf("track_name" to t, "artist_name" to first, "duration" to duration.roundToLong().toString())
            if (album.isNotEmpty()) params += "album_name" to album
            val record = get("/api/get", params) as? JSONObject ?: continue
            fromRecord(record)?.takeIf { it.optString("status") == "synced" }?.let { return it }
        }
        var failed = false
        for (t in titles) {
            val records = get("/api/search", listOf("track_name" to t, "artist_name" to first)) as? JSONArray
            if (records == null) { failed = true; continue }
            pick(objects(records), duration)?.let(::fromRecord)?.let { return it }
        }
        return status(if (failed) "error" else "none")
    }

    fun better(title: String, artist: String, duration: Double): JSONObject? {
        val params = mutableListOf("s" to cleanTitle(title), "a" to firstArtist(artist))
        if (duration > 0) params += "d" to duration.roundToLong().toString()
        val body = request("https://lyrics-api.boidu.dev/getLyrics", params) as? JSONObject ?: return null
        val lines = parseTtml(body.optString("ttml"))
        if (objects(lines).none { (it.optJSONArray("words")?.length() ?: 0) > 0 }) return null
        return JSONObject().put("status", "synced").put("lines", lines).put("plain", "").put("source", "BetterLyrics")
    }

    private fun ttmlTime(s: String): Double? =
        s.split(':').fold(0.0 as Double?) { acc, part -> part.trim().toDoubleOrNull()?.let { v -> acc?.let { it * 60 + v } } }

    private fun attr(tag: String, name: String) = Regex("""\s$name="([^"]*)"""").find(tag)?.groupValues?.get(1)

    private fun unescape(s: String) = s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"")
        .replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")

    fun parseTtml(ttml: String): JSONArray {
        val out = mutableListOf<JSONObject>()
        Regex("""<p\s[^>]*>(.*?)</p>""", RegexOption.DOT_MATCHES_ALL).findAll(ttml).forEach { p ->
            val t = attr(p.value.substringBefore('>'), "begin")?.let(::ttmlTime) ?: return@forEach
            val body = p.groupValues[1]
            val words = JSONArray()
            var lastEnd = 0
            var previous: JSONObject? = null
            Regex("""<span\s([^>]*)>([^<]*)</span>""").findAll(body).forEach { m ->
                if (body.substring(lastEnd, m.range.first).any { it.isWhitespace() }) previous?.put("space", true)
                lastEnd = m.range.last + 1
                val text = unescape(m.groupValues[2].trim())
                val begin = attr(" " + m.groupValues[1], "begin")?.let(::ttmlTime)
                val end = attr(" " + m.groupValues[1], "end")?.let(::ttmlTime)
                if (text.isEmpty() || begin == null || end == null) return@forEach
                previous = JSONObject().put("t", begin).put("d", maxOf(end - begin, 0.05)).put("text", text).put("space", false)
                words.put(previous)
            }
            val text = buildString { objects(words).forEach { append(it.optString("text")); if (it.optBoolean("space")) append(' ') } }.trim()
            out += JSONObject().put("t", t).put("text", text).put("words", words)
        }
        return JSONArray(out.sortedBy { it.optDouble("t") })
    }

    fun translate(lines: List<String>): Pair<Boolean, List<String>>? = translateByLine(lines) ?: translateJoined(lines)

    private fun translateByLine(lines: List<String>): Pair<Boolean, List<String>>? {
        val filled = lines.withIndex().filter { it.value.isNotBlank() }
        val out = MutableList(lines.size) { "" }
        val langs = mutableListOf<String>()
        val chunks = mutableListOf(mutableListOf<IndexedValue<String>>())
        var size = 0
        for (line in filled) {
            val encoded = URLEncoder.encode(line.value, "UTF-8").length + 3
            if (size + encoded > 6000 && chunks.last().isNotEmpty()) { chunks += mutableListOf<IndexedValue<String>>(); size = 0 }
            size += encoded
            chunks.last() += line
        }
        for (chunk in chunks) {
            if (chunk.isEmpty()) continue
            val query = chunk.joinToString("") { "&q=" + URLEncoder.encode(it.value, "UTF-8") }
            val body = runCatching {
                val connection = URL("https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=auto&tl=${I18n.lang}$query").openConnection() as HttpURLConnection
                try {
                    connection.connectTimeout = 5000
                    connection.readTimeout = 10_000
                    connection.setRequestProperty("User-Agent", Engine.userAgent)
                    if (connection.responseCode != 200) {
                        android.util.Log.w("Nota", "translate (clients5): HTTP ${connection.responseCode}")
                        null
                    } else JSONArray(connection.inputStream.bufferedReader().use { it.readText() })
                } finally {
                    connection.disconnect()
                }
            }.getOrNull() ?: return null
            val rows = if (body.opt(0) is String) JSONArray().put(body) else body
            chunk.forEachIndexed { i, line ->
                val row = rows.optJSONArray(i)
                out[line.index] = row?.optString(0).orEmpty().trim()
                row?.optString(1)?.let { if (it.isNotEmpty()) langs += it }
            }
        }
        val lang = langs.groupingBy { it }.eachCount().maxByOrNull { it.value }?.key.orEmpty()
        return (lang == I18n.lang) to out
    }

    private fun translateJoined(lines: List<String>): Pair<Boolean, List<String>>? {
        val out = mutableListOf<String>()
        var lang = ""
        val chunks = mutableListOf(mutableListOf<String>())
        var size = 0
        for (line in lines) {
            if (size + line.length > 4500 && chunks.last().isNotEmpty()) { chunks += mutableListOf<String>(); size = 0 }
            size += line.length + 1
            chunks.last() += line
        }
        for (chunk in chunks) {
            val connection = runCatching {
                URL("https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=${I18n.lang}&dt=t").openConnection() as HttpURLConnection
            }.getOrNull() ?: return null
            try {
                connection.requestMethod = "POST"
                connection.connectTimeout = 5000
                connection.readTimeout = 10_000
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded; charset=utf-8")
                connection.setRequestProperty("User-Agent", Engine.userAgent)
                connection.outputStream.use { it.write("q=${URLEncoder.encode(chunk.joinToString("\n"), "UTF-8")}".toByteArray()) }
                if (connection.responseCode != 200) {
                    android.util.Log.w("Nota", "translate: HTTP ${connection.responseCode}")
                    return null
                }
                val body = JSONArray(connection.inputStream.bufferedReader().use { it.readText() })
                val segments = body.optJSONArray(0) ?: JSONArray()
                val text = (0 until segments.length()).joinToString("") { segments.optJSONArray(it)?.optString(0).orEmpty() }
                if (lang.isEmpty()) lang = body.optString(2)
                val parts = text.split('\n').map { it.trim() }.toMutableList()
                while (parts.size < chunk.size) parts += ""
                out += parts.take(chunk.size)
            } catch (e: Exception) {
                android.util.Log.w("Nota", "translate failed", e)
                return null
            } finally {
                connection.disconnect()
            }
        }
        return (lang == I18n.lang) to out
    }

    fun combine(ytm: JSONObject?, lrclib: JSONObject): JSONObject {
        val label = ytm?.optString("source")?.trim().orEmpty().let { if (it.isEmpty()) "YouTube Music" else "YouTube Music · $it" }
        val lines = JSONArray()
        objects(ytm?.optJSONArray("synced"))
            .filter { it.optDouble("start", -1.0).let { s -> s.isFinite() && s >= 0 } }
            .sortedBy { it.optDouble("start") }
            .forEach { row ->
                val text = row.optString("text").trim()
                val notes = text.all { it == '♪' || it.isWhitespace() }
                lines.put(JSONObject().put("t", row.optDouble("start")).put("text", if (notes) "" else text))
            }
        val plain = ytm?.optString("plain")?.trim().orEmpty()
        if (objects(lines).any { it.optString("text").isNotEmpty() }) {
            return JSONObject().put("status", "synced").put("lines", lines).put("plain", plain).put("source", label)
        }
        if (lrclib.optString("status") == "synced") return lrclib
        if (plain.isNotEmpty()) return JSONObject().put("status", "plain").put("lines", JSONArray()).put("plain", plain).put("source", label)
        return lrclib
    }

    private const val FITS_GRACE = 5.0

    private fun isYtmSynced(l: JSONObject) =
        l.optString("status") == "synced" && l.optString("source").startsWith("YouTube Music")

    /** Whether the word-by-word BetterLyrics text matches the track: the last line does not run
     * past the duration by more than [FITS_GRACE], and the first one is within the track. A
     * different mastering gives a constant shift. With an unknown duration we do not judge. */
    fun fits(words: JSONObject, duration: Double): Boolean {
        if (duration <= 0) return true
        var last = 0.0
        var first = Double.MAX_VALUE
        objects(words.optJSONArray("lines")).forEach { line ->
            if (line.optString("text").isEmpty()) return@forEach
            val ws = line.optJSONArray("words")
            val w = if (ws != null && ws.length() > 0) ws.optJSONObject(ws.length() - 1) else null
            val end = if (w != null) w.optDouble("t") + w.optDouble("d") else line.optDouble("t")
            last = maxOf(last, end)
            first = minOf(first, line.optDouble("t"))
        }
        return last <= duration + FITS_GRACE && first <= duration
    }

    /** There is synced text from YTM and the word-by-word one does not match the track –
     * prefer the YTM-synced one; otherwise show the word-by-word text. No word-by-word
     * text – take [lines]. */
    fun prefer(words: JSONObject?, lines: JSONObject, duration: Double): JSONObject =
        if (words != null && (!isYtmSynced(lines) || fits(words, duration))) words else lines

    private fun status(value: String) = JSONObject().put("status", value).put("lines", JSONArray()).put("plain", "").put("source", "")

    private fun fromRecord(rec: JSONObject): JSONObject? {
        val synced = rec.optString("syncedLyrics").takeIf { !rec.isNull("syncedLyrics") && it.isNotBlank() }
        val plain = rec.optString("plainLyrics").takeIf { !rec.isNull("plainLyrics") && it.isNotBlank() }.orEmpty()
        if (synced != null) {
            val lines = parseLrc(synced)
            if (lines.length() > 0) return JSONObject().put("status", "synced").put("lines", lines).put("plain", plain).put("source", LRCLIB)
        }
        if (plain.isNotEmpty()) return JSONObject().put("status", "plain").put("lines", JSONArray()).put("plain", plain).put("source", LRCLIB)
        if (rec.optBoolean("instrumental")) return status("instrumental").put("source", LRCLIB)
        return null
    }

    private fun pick(records: List<JSONObject>, duration: Double): JSONObject? {
        // Duration tolerance ±2 s: a wider one (±6 before) easily let in a different mastering
        // and caused a shift.
        fun close(r: JSONObject) = duration <= 0 || abs(r.optDouble("duration", 0.0) - duration) <= 2
        fun diff(r: JSONObject) = abs(r.optDouble("duration", 0.0) - duration)
        fun has(r: JSONObject, key: String) = !r.isNull(key) && r.optString(key).isNotBlank()
        return records.filter { has(it, "syncedLyrics") && close(it) }.minByOrNull(::diff)
            ?: records.filter { (has(it, "plainLyrics") || it.optBoolean("instrumental")) && close(it) }.minByOrNull(::diff)
    }

    private val STAMP = Regex("""\[(\d+):(\d+(?:\.\d+)?)]""")

    fun parseLrc(raw: String): JSONArray {
        val out = mutableListOf<Pair<Double, String>>()
        raw.lineSequence().forEach { line ->
            val stamps = STAMP.findAll(line).toList()
            if (stamps.isEmpty() || line.trimStart().indexOf('[') != 0) return@forEach
            val text = line.substring(stamps.last().range.last + 1).trim()
            stamps.forEach { m ->
                val t = m.groupValues[1].toDouble() * 60 + m.groupValues[2].toDouble()
                if (t.isFinite()) out += t to text
            }
        }
        return JSONArray().apply { out.sortedBy { it.first }.forEach { put(JSONObject().put("t", it.first).put("text", it.second)) } }
    }

    fun cleanTitle(title: String): String {
        val noise = listOf("official", "video", "audio", "lyric", "remaster", "visualizer", "live", "hd", "4k", "explicit", "feat", "ft.")
        val out = StringBuilder()
        val chunk = StringBuilder()
        var depth = 0
        for (ch in title) when {
            ch == '(' || ch == '[' -> { if (depth == 0) chunk.clear(); depth++ }
            (ch == ')' || ch == ']') && depth > 0 -> {
                depth--
                if (depth == 0 && noise.none { chunk.toString().lowercase().contains(it) }) out.append('(').append(chunk).append(')')
            }
            depth > 0 -> chunk.append(ch)
            else -> out.append(ch)
        }
        var text = out.toString()
        for (marker in listOf(" feat. ", " feat ", " ft. ")) {
            val pos = text.lowercase().indexOf(marker)
            if (pos >= 0) { text = text.substring(0, pos); break }
        }
        return text.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
    }

    fun firstArtist(artist: String): String =
        artist.split(" • ").first().split(',', '&').first().trim()

    private fun get(path: String, params: List<Pair<String, String>>): Any? = request("$BASE$path", params)

    private fun request(url: String, params: List<Pair<String, String>>): Any? {
        val query = params.joinToString("&") { (k, v) -> "$k=${URLEncoder.encode(v, "UTF-8")}" }
        val connection = runCatching { URL("$url?$query").openConnection() as HttpURLConnection }.getOrNull() ?: return null
        return try {
            connection.connectTimeout = 5000
            connection.readTimeout = 8000
            connection.setRequestProperty("User-Agent", "Nota Mobile (https://github.com/)")
            if (connection.responseCode != 200) return null
            val body = connection.inputStream.bufferedReader().use { it.readText() }
            if (body.trimStart().startsWith("[")) JSONArray(body) else JSONObject(body)
        } catch (_: Exception) {
            null
        } finally {
            connection.disconnect()
        }
    }
}
