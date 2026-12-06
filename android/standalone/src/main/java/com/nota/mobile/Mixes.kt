package com.nota.mobile

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import org.json.JSONObject

class Mix(val title: String, val sub: String, val covers: List<String>, val build: suspend (Backend) -> List<JSONObject>)

data class MixBlock(val mixes: List<Mix>) : Block

fun mixBlock(): MixBlock? {
    val seeds = runCatching { Stats.mixSeeds() }.getOrNull() ?: return null
    val favorites = seeds.favorites
    if (favorites.size < 5) return null
    suspend fun radioOf(backend: Backend, count: Int): List<JSONObject> = coroutineScope {
        favorites.shuffled().take(count).map { seed ->
            async { objects(backend.obj("radio", seed.optString("videoId"))?.optJSONArray("tracks")) }
        }.awaitAll().flatten().let(::withoutRecent)
    }
    fun unique(tracks: List<JSONObject>) = tracks.filter { it.optString("videoId").isNotEmpty() }.distinctBy { it.optString("videoId") }
    fun covers(tracks: List<JSONObject>) = tracks.take(4).map { it.optString("cover") }
    val mixes = mutableListOf(
        Mix(tr("Мікс дня"), tr("Улюблене впереміш зі схожим"), covers(favorites)) { backend ->
            unique((favorites.shuffled().take(15) + radioOf(backend, 2).take(40)).shuffled()).take(40)
        },
        Mix(tr("Відкриття"), tr("Нове, схоже на те, що ти слухаєш"), covers(favorites.drop(4))) { backend ->
            unique(radioOf(backend, 4).filter { it.optString("videoId") !in seeds.known }).shuffled().take(40)
        },
    )
    if (seeds.forgotten.size >= 5) {
        mixes += Mix(tr("Давно не слухав"), tr("Колись крутив часто, а тепер забув"), covers(seeds.forgotten)) { seeds.forgotten.shuffled() }
    }
    return MixBlock(mixes)
}

@Composable
fun MixShelf(ctx: Ctx, block: MixBlock) {
    val context = LocalContext.current
    LazyRow(contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 16.dp)) {
        items(block.mixes) { mix ->
            Column(
                Modifier.width(164.dp).clip(RoundedCornerShape(28.dp))
                    .clickable {
                        Toast.makeText(context, tr("Збираю «{title}»…", "title" to mix.title), Toast.LENGTH_SHORT).show()
                        uiScope.launch {
                            val tracks = runCatching { mix.build(ctx.backend) }.getOrDefault(emptyList())
                            if (tracks.isNotEmpty()) ctx.backend.play(tracks, 0)
                            else Toast.makeText(context, tr("Поки нічого не знайшлося – послухай ще трохи"), Toast.LENGTH_SHORT).show()
                        }
                    }
                    .padding(start = 8.dp, end = 8.dp, top = 8.dp, bottom = 12.dp),
            ) {
                Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(20.dp)).background(tone.surfaceHighest)) {
                    if (mix.covers.size >= 4) {
                        Column(Modifier.fillMaxSize()) {
                            mix.covers.take(4).chunked(2).forEach { row ->
                                Row(Modifier.weight(1f).fillMaxWidth()) {
                                    row.forEach { Art(it, 200, Modifier.weight(1f).fillMaxSize(), RectangleShape) }
                                }
                            }
                        }
                    } else {
                        Art(mix.covers.firstOrNull().orEmpty(), 360, Modifier.fillMaxSize(), RectangleShape)
                    }
                    Box(
                        Modifier.align(Alignment.BottomStart).fillMaxWidth()
                            .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.72f))))
                            .padding(start = 12.dp, end = 12.dp, top = 32.dp, bottom = 12.dp),
                    ) {
                        Text(mix.title, style = type(20f, 800, 112f, lineHeight = 1.1f), color = Color.White, maxLines = 2)
                    }
                }
                Text(mix.title, style = type(16f, 650, lineHeight = 1.3f), color = tone.onSurface, maxLines = 1, modifier = Modifier.padding(top = 10.dp))
                Text(mix.sub, style = type(14f, 400, lineHeight = 1.3f), color = tone.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
