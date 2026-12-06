package com.nota.mobile

import android.content.Context
import android.content.Intent
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.concurrent.Executors

object LastFm {
    private const val API = "https://ws.audioscrobbler.com/2.0/"
    private const val KEY = "f14c1ef64f998be138fb63b6d48b7cb2"
    private const val SECRET = "d4074e46e7382c3b26f38773ac31edc0"
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)
    private val io = Executors.newSingleThreadExecutor()

    val user: String get() = prefs.getString("lastfmUser", "").orEmpty()
    private val session: String get() = prefs.getString("lastfmSession", "").orEmpty()

    private fun md5(text: String) = MessageDigest.getInstance("MD5").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }

    private fun call(method: String, params: Map<String, String>, post: Boolean): JSONObject {
        val all = params + mapOf("method" to method, "api_key" to KEY)
        val sig = md5(all.toSortedMap().entries.joinToString("") { it.key + it.value } + SECRET)
        val body = (all + mapOf("api_sig" to sig, "format" to "json")).entries
            .joinToString("&") { "${it.key}=${URLEncoder.encode(it.value, "UTF-8")}" }
        val connection = (URL(if (post) API else "$API?$body").openConnection() as HttpURLConnection).apply {
            connectTimeout = 10_000
            readTimeout = 10_000
            if (post) {
                requestMethod = "POST"
                doOutput = true
                setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
                outputStream.use { it.write(body.toByteArray()) }
            }
        }
        val text = (if (connection.responseCode < 400) connection.inputStream else connection.errorStream).bufferedReader().use { it.readText() }
        val json = JSONObject(text)
        if (json.has("error")) error(json.optString("message", "Last.fm"))
        return json
    }

    suspend fun connect(context: Context): String {
        val token = withContext(Dispatchers.IO) { call("auth.getToken", emptyMap(), false).getString("token") }
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://www.last.fm/api/auth/?api_key=$KEY&token=$token")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        repeat(60) {
            delay(3000)
            val s = runCatching { withContext(Dispatchers.IO) { call("auth.getSession", mapOf("token" to token), false).getJSONObject("session") } }.getOrNull()
            if (s != null) {
                prefs.edit().putString("lastfmUser", s.optString("name")).putString("lastfmSession", s.optString("key")).apply()
                Player.current?.let { nowPlaying(it) }
                return s.optString("name")
            }
        }
        error(tr("Не дочекались дозволу на сторінці Last.fm"))
    }

    fun disconnect() {
        prefs.edit().remove("lastfmUser").remove("lastfmSession").apply()
    }

    private fun songParams(track: JSONObject): Map<String, String> {
        val params = mutableMapOf(
            "artist" to Lyrics.firstArtist(track.optString("artist")),
            "track" to track.optString("title"),
            "sk" to session,
        )
        track.optJSONObject("album")?.optString("name")?.takeIf { it.isNotEmpty() }?.let { params["album"] = it }
        val duration = track.optDouble("duration", 0.0).toInt()
        if (duration > 0) params["duration"] = duration.toString()
        return params
    }

    fun nowPlaying(track: JSONObject) {
        if (session.isEmpty() || track.optString("title").isEmpty()) return
        val params = songParams(track)
        io.execute { runCatching { call("track.updateNowPlaying", params, true) } }
    }

    fun scrobble(track: JSONObject, startedAt: Long, seconds: Double) {
        if (session.isEmpty()) return
        val duration = track.optDouble("duration", 0.0)
        if (duration <= 30 || (seconds < duration / 2 && seconds < 240)) return
        val params = songParams(track) + ("timestamp" to startedAt.toString())
        io.execute { runCatching { call("track.scrobble", params, true) } }
    }
}
