package com.nota.mobile

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder

/** Spotify Web API from the phone: only what the trial needs. */
object SpotifyApi {
    private const val API = "https://api.spotify.com/v1"

    class Page(val tracks: List<JSONObject>, val next: Int?)

    suspend fun request(method: String, path: String, query: Map<String, Any> = emptyMap(), body: JSONObject? = null): JSONObject {
        val url = API + path + if (query.isEmpty()) "" else query.entries.joinToString("&", "?") { (key, value) -> "$key=${URLEncoder.encode(value.toString(), "UTF-8")}" }
        var rejected: String? = null
        var waits = 0
        while (true) {
            val token = SpotifyAuth.token(rejected)
            val headers = buildMap {
                put("Authorization", "Bearer $token")
                if (body != null) put("Content-Type", "application/json")
            }
            val reply = withContext(Dispatchers.IO) { http(method, url, headers, body?.toString()?.toByteArray()) }
            if (reply.code in 200..299) return runCatching { JSONObject(reply.body) }.getOrDefault(JSONObject())
            val error = runCatching { JSONObject(reply.body).optJSONObject("error") }.getOrNull()
            val said = "${error?.optString("reason").orEmpty()} ${error?.optString("message") ?: reply.body}".trim()
            val trouble = trouble(reply.code, said)
            when {
                trouble == Trouble.SignedOut && rejected == null -> rejected = token
                trouble == Trouble.Limited && reply.wait <= 10 && waits++ < 3 -> delay(maxOf(1, reply.wait) * 1000)
                else -> {
                    SpotifyLog.add("$method $path: HTTP ${reply.code} $said")
                    throw SpotifyFault(trouble, reply.wait)
                }
            }
        }
    }

    internal fun trouble(code: Int, said: String) = when {
        code == 401 -> Trouble.SignedOut
        code == 403 && said.contains("premium", ignoreCase = true) -> Trouble.Premium
        code == 403 && (said.contains("registered", ignoreCase = true) || said.contains("developer", ignoreCase = true)) -> Trouble.Blocked
        code == 403 -> Trouble.Restricted
        code == 404 -> Trouble.NotFound
        code == 429 -> Trouble.Limited
        code >= 500 -> Trouble.Server
        else -> Trouble.Refused
    }

    suspend fun profile(): String = request("GET", "/me").let { it.optString("display_name").takeIf { name -> name.isNotEmpty() && name != "null" } ?: it.optString("id") }

    suspend fun liked(offset: Int) = page(request("GET", "/me/tracks", mapOf("limit" to 50, "offset" to offset)), offset) { it.optJSONObject("track") ?: it.optJSONObject("item") }

    suspend fun search(query: String, offset: Int) =
        page(request("GET", "/search", mapOf("q" to query, "type" to "track", "limit" to 10, "offset" to offset)).optJSONObject("tracks") ?: JSONObject(), offset) { it }

    private fun page(data: JSONObject, offset: Int, pick: (JSONObject) -> JSONObject?): Page {
        val items = objects(data.optJSONArray("items"))
        val more = !data.isNull("next") && data.optString("next").isNotEmpty() && offset < 950
        return Page(items.mapNotNull(pick).mapNotNull(::track), if (more) offset + data.optInt("limit", items.size) else null)
    }

    /** The same track shape as everywhere in Nota. Podcasts, local files and removed items are skipped. */
    internal fun track(raw: JSONObject): JSONObject? {
        val id = raw.optString("id")
        if (id.length != 22 || raw.optBoolean("is_local") || raw.optString("type", "track") != "track") return null
        val artists = objects(raw.optJSONArray("artists"))
        val album = raw.optJSONObject("album")
        val covers = objects(album?.optJSONArray("images"))
        return JSONObject().put("type", "track").put("source", "spotify").put("videoId", id).put("title", raw.optString("name"))
            .put("artist", artists.joinToString(", ") { it.optString("name") })
            .put("artists", JSONArray(artists.map { JSONObject().put("name", it.optString("name")).put("id", it.optString("id")) }))
            .put("album", album?.let { JSONObject().put("name", it.optString("name")).put("id", it.optString("id")) } ?: JSONObject.NULL)
            .put("duration", raw.optDouble("duration_ms", 0.0) / 1000)
            .put("cover", (covers.firstOrNull { it.optInt("width") in 200..640 } ?: covers.firstOrNull())?.optString("url").orEmpty())
            .put("unavailable", raw.has("is_playable") && !raw.optBoolean("is_playable", true) || raw.has("restrictions"))
    }

    suspend fun play(device: String, id: String, fromMs: Long) {
        request("PUT", "/me/player/play", mapOf("device_id" to device), JSONObject().put("uris", JSONArray().put("spotify:track:$id")).put("position_ms", fromMs))
    }
}
