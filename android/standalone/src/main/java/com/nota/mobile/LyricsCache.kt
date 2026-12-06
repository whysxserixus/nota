package com.nota.mobile

import android.content.Context
import org.json.JSONObject
import java.io.File

object LyricsCache {
    private const val LIMIT = 500
    private val FINAL = setOf("synced", "plain", "none", "instrumental")

    private fun dir(context: Context) = File(context.filesDir, "lyrics").apply { mkdirs() }
    private fun file(context: Context, id: String) = File(dir(context), id.replace(Regex("[^A-Za-z0-9_-]"), "_") + ".json")

    fun get(context: Context, id: String): JSONObject? {
        val f = file(context, id)
        if (!f.exists()) return null
        return runCatching { JSONObject(f.readText()) }.getOrNull()?.also { f.setLastModified(System.currentTimeMillis()) }
    }

    fun has(context: Context, id: String) = file(context, id).exists()

    fun put(context: Context, id: String, lyrics: JSONObject) {
        if (lyrics.optString("status") !in FINAL) return
        runCatching {
            file(context, id).writeText(lyrics.toString())
            val files = dir(context).listFiles().orEmpty()
            if (files.size > LIMIT) files.sortedBy { it.lastModified() }.take(files.size - LIMIT).forEach { it.delete() }
        }
    }
}
