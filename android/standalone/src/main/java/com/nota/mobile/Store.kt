package com.nota.mobile

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executors

/**
 * The last successful answers and the queue on disk: the app opens with them without waiting
 * for the engine. Lives in `filesDir`, not `cacheDir`: the system does not clear it, and an APK
 * update leaves it alone.
 */
object Store {
    private const val PAGES = 60
    private val io = Executors.newSingleThreadExecutor()
    private val dir get() = File(App.context.filesDir, "store").apply { mkdirs() }

    private fun file(name: String) = File(dir, name.replace(Regex("[^A-Za-z0-9_-]"), "_") + ".json")

    fun read(name: String): JSONObject? = runCatching { JSONObject(file(name).readText()) }.getOrNull()

    fun age(name: String): Long = System.currentTimeMillis() - file(name).lastModified()

    fun write(name: String, value: JSONObject) = io.execute {
        runCatching {
            val target = file(name)
            val tmp = File(target.path + ".tmp")
            tmp.writeText(value.toString())
            tmp.renameTo(target)
            if (name.startsWith("page-")) prune()
        }
    }

    private fun prune() {
        val pages = dir.listFiles { f -> f.name.startsWith("page-") } ?: return
        if (pages.size > PAGES) pages.sortedBy { it.lastModified() }.take(pages.size - PAGES).forEach { it.delete() }
    }
}

/** Screen blocks ↔ JSON. A card carries its own captions, because they may have been composed here and not
    in YouTube Music. */
object Blocks {
    private fun card(item: ShelfItem) = JSONObject(item.raw.toString())
        .put("type", item.type).put(if (item.type == "track") "videoId" else "browseId", item.id)
        .put("title", item.title).put("subtitle", item.subtitle).put("cover", item.cover)

    fun cards(items: List<ShelfItem>) = JSONArray(items.map(::card))

    private fun save(block: Block): JSONObject? = when (block) {
        is ShelfBlock -> JSONObject().put("kind", "shelf").put("title", block.title).put("items", cards(block.items))
        is TracksBlock -> JSONObject().put("kind", "tracks").put("title", block.title).put("items", JSONArray(block.tracks.map { it.raw }))
            .put("numbered", block.numbered).put("radio", block.radio)
        is PicksBlock -> JSONObject().put("kind", "picks").put("items", JSONArray(block.tracks))
        else -> null
    }

    fun save(blocks: List<Block>) = JSONArray(blocks.mapNotNull(::save))

    fun load(array: JSONArray?): List<Block> = objects(array).mapNotNull {
        val items = it.optJSONArray("items")
        when (it.optString("kind")) {
            "shelf" -> ShelfBlock(it.optString("title"), ShelfItem.list(items))
            "tracks" -> TracksBlock(it.optString("title"), TrackUi.list(items), it.optBoolean("numbered"), radio = it.optBoolean("radio"))
            "picks" -> PicksBlock(objects(items))
            else -> null
        }
    }
}
