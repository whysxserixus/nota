package com.nota.mobile

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject

object FanReleases {
    private const val CHANNEL = "releases"
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    suspend fun load(context: Context, backend: Backend): List<JSONObject> {
        val cached = runCatching { JSONObject(prefs.getString("fanReleases", "{}")!!) }.getOrDefault(JSONObject())
        if (System.currentTimeMillis() - cached.optLong("at") < 6 * 3600_000L) return objects(cached.optJSONArray("items"))
        val ids = Stats.topArtistIds(30, 8)
        if (ids.isEmpty()) return emptyList()
        // Without an answer we show the previous ones and do not treat them as fresh.
        val items = objects(backend.call("artistReleases", JSONArray(ids)) as? JSONArray ?: return objects(cached.optJSONArray("items")))
        prefs.edit().putString("fanReleases", JSONObject().put("at", System.currentTimeMillis()).put("items", JSONArray(items)).toString()).apply()
        notifyNew(context, items)
        return items
    }

    private fun notifyNew(context: Context, items: List<JSONObject>) {
        val first = !prefs.contains("fanSeen")
        val seen = prefs.getStringSet("fanSeen", emptySet())!!
        val fresh = items.filter { it.optString("browseId") !in seen }
        prefs.edit().putStringSet("fanSeen", seen + items.map { it.optString("browseId") }).apply()
        if (first || fresh.isEmpty()) return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, tr("Нові релізи"), NotificationManager.IMPORTANCE_DEFAULT))
        val open = PendingIntent.getActivity(context, 7, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val top = fresh.first()
        val title = if (fresh.size == 1) tr("Нове від {artist}", "artist" to top.optString("artistName")) else tr("Нові релізи твоїх виконавців: {n}", "n" to fresh.size)
        val text = fresh.take(3).joinToString(", ") { "«${it.optString("title")}»" }
        manager.notify(
            3,
            NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_nota)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }
}

fun withoutRecent(tracks: List<JSONObject>): List<JSONObject> {
    val recent = Stats.recentIds(3)
    return tracks.filter { it.optString("videoId") !in recent }.takeIf { it.size >= 5 } ?: tracks
}
