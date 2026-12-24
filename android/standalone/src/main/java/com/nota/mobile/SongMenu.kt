package com.nota.mobile

import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ThumbDown
import androidx.compose.material.icons.outlined.ThumbUp
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** The three-dots menu: one for the whole app, so rows of long lists hold nothing extra. */
object SongMenu {
    class Target(val item: ShelfItem, val queueIndex: Int?)

    var target by mutableStateOf<Target?>(null)

    fun has(item: ShelfItem) = item.type == "track" || item.type == "album" || item.type == "playlist"

    fun show(track: TrackUi, queueIndex: Int? = null) {
        target = Target(ShelfItem("track", track.videoId, track.title, track.artist, track.cover, track.raw), queueIndex)
    }

    fun show(item: ShelfItem) {
        if (has(item)) target = Target(item, null)
    }
}

/** Menu button: it looks small, but all 48 dp are tappable. */
@Composable
fun MenuButton(onClick: () -> Unit, modifier: Modifier = Modifier, onCover: Boolean = false) {
    if (!onCover) return IconBtn(Icons.Rounded.MoreVert, tr("Ще"), onClick, modifier, size = 48.dp)
    Box(modifier.size(48.dp).clip(CircleShape).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Box(Modifier.size(32.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f)), contentAlignment = Alignment.Center) {
            Icon(Icons.Rounded.MoreVert, tr("Ще"), tint = Color.White, modifier = Modifier.size(20.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SongMenuSheet(ctx: Ctx, onNavigate: () -> Unit) {
    val target = SongMenu.target ?: return
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val close: () -> Unit = { scope.launch { state.hide() }.invokeOnCompletion { SongMenu.target = null } }
    ModalBottomSheet(onDismissRequest = { SongMenu.target = null }, sheetState = state, containerColor = tone.surfaceContainer) {
        key(target) {
            var picking by remember { mutableStateOf(false) }
            if (picking) PlaylistPicker(ctx, target.item, close)
            else Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
                Head(target.item)
                if (target.item.type == "track") TrackItems(ctx, target, close, { picking = true }) { id, kind ->
                    SongMenu.target = null
                    onNavigate()
                    ctx.nav.go(Route.Page(id, kind))
                } else CollectionItems(ctx, target.item, close)
            }
        }
    }
}

@Composable
private fun Head(item: ShelfItem) = Row(
    Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically,
) {
    Art(item.cover, 112, Modifier.size(56.dp), RoundedCornerShape(14.dp))
    Column(Modifier.weight(1f).padding(start = 16.dp)) {
        Text(item.title, style = type(17f, 700), color = tone.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
        if (item.subtitle.isNotEmpty()) Text(item.subtitle, style = type(14f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** `blocked` – why it is not possible now: the item stays in place but is dimmed. */
@Composable
private fun Item(icon: ImageVector, text: String, blocked: String? = null, note: String? = null, onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(enabled = blocked == null, onClick = onClick)
        .padding(horizontal = 24.dp, vertical = 6.dp).alpha(if (blocked == null) 1f else 0.45f),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(20.dp),
) {
    Icon(icon, null, tint = tone.onSurfaceVariant, modifier = Modifier.size(24.dp))
    Column(Modifier.weight(1f)) {
        Text(text, style = type(16f, 550), color = tone.onSurface)
        (blocked ?: note)?.let { Text(it, style = type(13f), color = tone.onSurfaceVariant) }
    }
}

/** Why a request to YouTube Music is pointless right now. */
private fun Ctx.noNetwork(): String? = if (!remoteMode && !Net.online) tr("Потрібен інтернет") else null

@Composable
private fun TrackItems(ctx: Ctx, target: SongMenu.Target, close: () -> Unit, onPick: () -> Unit, open: (id: String, kind: String) -> Unit) {
    val context = LocalContext.current
    val track = remember(target) { TrackUi.from(target.item.raw) }
    val id = track.videoId
    // A file from the PC and a Spotify song are not in the YouTube Music catalogue: only queue
    // actions are left for them.
    val youtube = !track.local && !(ctx.remoteMode && UiState.spotify) && track.raw.optString("source") != "spotify"
    val offline = ctx.noNetwork()
    val silent = if (ctx.remoteMode || track.local || Downloads.playable(id)) null else tr("Не завантажено")
    fun act(run: () -> Unit): () -> Unit = { close(); run() }

    if (youtube && UiState.loggedIn) RatingRow(ctx, id, offline)
    Item(Icons.Rounded.PlaylistPlay, tr("Грати наступною"), silent, onClick = act { ctx.backend.queueAdd(listOf(track.raw), true) })
    Item(Icons.Rounded.QueueMusic, tr("Додати в чергу"), silent, onClick = act { ctx.backend.queueAdd(listOf(track.raw), false) })
    if (youtube && !ctx.remoteMode) {
        val copy = Downloads.copies[id]
        when {
            Downloads.has(id) -> Item(Icons.Rounded.Delete, tr("Видалити із завантажень"), onClick = act { Downloads.remove(listOf(id)) })
            Downloads.waiting.any { Player.id(it) == id } -> {
                val percent = copy?.takeIf { it.total > 0 }?.let { "${it.bytes * 100 / it.total} %" }
                Item(Icons.Rounded.Close, tr("Скасувати завантаження"), note = Downloads.problem ?: percent ?: tr("У черзі на завантаження"), onClick = act { Downloads.remove(listOf(id)) })
            }
            else -> Item(Icons.Rounded.Download, tr("Завантажити"), offline, onClick = act { Downloads.add(listOf(track.raw)) })
        }
    }
    if (youtube) {
        Item(Icons.Rounded.Radio, tr("Радіо від пісні"), offline, onClick = act { playRadio(ctx.backend, track.raw) })
        if (UiState.loggedIn) Item(Icons.Rounded.PlaylistAdd, tr("Додати в плейлист"), offline, onClick = onPick)
        albumId(track).takeIf { it.isNotEmpty() }?.let { Item(Icons.Rounded.Album, tr("До альбому"), offline) { open(it, "album") } }
        artistId(track).takeIf { it.isNotEmpty() }?.let { Item(Icons.Rounded.Person, tr("До виконавця"), offline) { open(it, "artist") } }
        Item(Icons.Rounded.Share, tr("Поділитися"), onClick = act { share(context, "${track.title} – ${track.artist}\nhttps://music.youtube.com/watch?v=$id") })
    }
    target.queueIndex?.let { index ->
        Item(Icons.Rounded.RemoveCircleOutline, tr("Прибрати з черги"), onClick = act {
            // The queue may have moved on while the menu was open.
            if (UiState.queue.getOrNull(index)?.videoId == id) ctx.backend.queueRemove(index)
        })
    }
}

@Composable
private fun RatingRow(ctx: Ctx, id: String, offline: String?) {
    var rating by remember(id) { mutableStateOf("") }
    LaunchedEffect(id, offline) {
        if (offline == null) rating = ctx.backend.obj("rating", id)?.optString("status").orEmpty()
    }
    fun rate(value: String) {
        val next = if (rating == value) "INDIFFERENT" else value
        rating = next
        ctx.backend.rate(id, next)
    }
    // While the rating is unknown, a tap could remove a like instead of adding it.
    val ready = offline == null && rating.isNotEmpty()
    Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 8.dp).alpha(if (ready) 1f else 0.45f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        RateButton(tr("Подобається"), if (rating == "LIKE") Icons.Rounded.ThumbUp else Icons.Outlined.ThumbUp, rating == "LIKE", ready) { rate("LIKE") }
        RateButton(tr("Не подобається"), if (rating == "DISLIKE") Icons.Rounded.ThumbDown else Icons.Outlined.ThumbDown, rating == "DISLIKE", ready) { rate("DISLIKE") }
    }
    if (offline != null) Text(offline, style = type(13f), color = tone.onSurfaceVariant, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
}

@Composable
private fun RowScope.RateButton(text: String, icon: ImageVector, on: Boolean, enabled: Boolean, onClick: () -> Unit) = Row(
    Modifier.weight(1f).height(48.dp).clip(CircleShape).background(if (on) tone.primaryContainer else tone.surfaceHighest)
        .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 12.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
) {
    val color = if (on) tone.onPrimaryContainer else tone.onSurface
    Icon(icon, null, tint = color, modifier = Modifier.size(20.dp))
    Text(text, style = type(14f, 600), color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun CollectionItems(ctx: Ctx, item: ShelfItem, close: () -> Unit) {
    val context = LocalContext.current
    val group = Downloads.groups.firstOrNull { it.id == item.id }.takeIf { !ctx.remoteMode }
    val offline = ctx.noNetwork()
    val silent = if (group == null) offline else null
    fun with(run: (List<JSONObject>) -> Unit): () -> Unit = {
        close()
        uiScope.launch {
            val tracks = runCatching {
                if (offline != null) group?.ids.orEmpty().mapNotNull { Downloads.copies[it]?.takeIf { copy -> copy.ready }?.track }
                else tracksOf(ctx.backend.page(item.id, item.type))
            }.getOrDefault(emptyList())
            if (tracks.isEmpty()) Toast.makeText(context, tr("Не вдалося завантажити"), Toast.LENGTH_SHORT).show() else run(tracks)
        }
    }
    Item(Icons.Rounded.PlayArrow, tr("Слухати"), silent, onClick = with { ctx.backend.play(it, 0) })
    Item(Icons.Rounded.Shuffle, tr("Перемішати"), silent, onClick = with { ctx.backend.play(it.shuffled(), 0) })
    Item(Icons.Rounded.PlaylistPlay, tr("Грати далі"), silent, onClick = with { ctx.backend.queueAdd(it, true) })
    Item(Icons.Rounded.QueueMusic, tr("Додати в чергу"), silent, onClick = with { ctx.backend.queueAdd(it, false) })
    if (!ctx.remoteMode) {
        Item(Icons.Rounded.Download, tr("Завантажити все"), offline, onClick = with { tracks ->
            Downloads.add(tracks, Downloads.Group(item.id, item.type, item.title, item.cover, tracks.map { Player.id(it) }))
        })
        if (group != null) Item(Icons.Rounded.Delete, tr("Видалити із завантажень")) { close(); Downloads.remove(group.ids) }
    }
    Item(Icons.Rounded.Share, tr("Поділитися")) {
        close()
        val link = if (item.type == "album") "browse/${item.id}" else "playlist?list=${item.id.removePrefix("VL")}"
        share(context, "${item.title}\nhttps://music.youtube.com/$link")
    }
}

@Composable
private fun PlaylistPicker(ctx: Ctx, item: ShelfItem, close: () -> Unit) {
    val context = LocalContext.current
    val found by produceState<List<JSONObject>?>(null, item.id) { value = objects(ctx.backend.call("playlists", item.id) as? JSONArray) }
    Text(tr("Додати в плейлист"), style = type(20f, 750, 110f), color = tone.onSurface, modifier = Modifier.padding(start = 24.dp, bottom = 12.dp))
    val lists = found
    when {
        lists == null -> Box(Modifier.fillMaxWidth().height(160.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(color = tone.primary) }
        lists.isEmpty() -> Text(tr("YouTube Music не повернув плейлистів."), style = type(14f), color = tone.onSurfaceVariant, modifier = Modifier.padding(start = 24.dp, bottom = 32.dp))
        else -> LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
            items(lists, key = { it.optString("playlistId") }) { list ->
                val inside = list.optBoolean("contains")
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 64.dp).clickable(enabled = !inside) {
                        close()
                        uiScope.launch {
                            val result = ctx.backend.call("playlistAdd", list.optString("playlistId"), item.id, "") as? JSONObject
                            val text = when {
                                result?.optBoolean("already") == true -> tr("Ця пісня вже є в «{title}»", "title" to list.optString("title"))
                                result?.optBoolean("added") == true -> tr("Додано в «{title}»", "title" to list.optString("title"))
                                else -> tr("YouTube Music не додав пісню")
                            }
                            Toast.makeText(context, text, Toast.LENGTH_SHORT).show()
                        }
                    }.padding(horizontal = 24.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Art(list.optString("cover"), 96, Modifier.size(48.dp), RoundedCornerShape(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(list.optString("title"), style = type(16f, 600), color = tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val sub = if (inside) tr("Пісня вже тут") else list.optString("subtitle")
                        if (sub.isNotEmpty()) Text(sub, style = type(13f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (inside) Icon(Icons.Rounded.Check, null, tint = tone.primary)
                }
            }
        }
    }
}

private fun share(context: Context, text: String) {
    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))
}
