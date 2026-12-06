package com.nota.mobile

import android.content.Context
import org.json.JSONArray

object SearchHistory {
    private const val KEY = "searchHistory"
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    fun all(): List<String> = runCatching {
        val array = JSONArray(prefs.getString(KEY, "[]"))
        (0 until array.length()).map { array.getString(it) }
    }.getOrDefault(emptyList())

    fun add(query: String) = save(listOf(query) + all().filterNot { it.equals(query, ignoreCase = true) })

    fun remove(query: String) = save(all().filterNot { it == query })

    private fun save(list: List<String>) {
        prefs.edit().putString(KEY, JSONArray(list.take(15)).toString()).apply()
    }
}
