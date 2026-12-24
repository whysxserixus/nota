package com.nota.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject

private fun songs(n: Int) = "$n ${plural(n, "пісня", "пісні", "пісень")}"

private fun day(seconds: Long): String =
    java.time.Instant.ofEpochSecond(seconds).atZone(java.time.ZoneId.systemDefault()).toLocalDate()
        .format(java.time.format.DateTimeFormatter.ofPattern("d MMMM", I18n.locale))

/** "Download" for a list: how many songs and how much space, then the progress. */
@Composable
fun DownloadRow(ctx: Ctx, tracks: List<JSONObject>, group: Downloads.Group, modifier: Modifier = Modifier) {
    if (ctx.remoteMode) return
    val copies = Downloads.copies
    val (long, missing) = remember(tracks, copies) { Downloads.missing(tracks).partition(Downloads::long) }
    val queued = remember(tracks, Downloads.waiting) {
        val ids = Downloads.waiting.mapTo(HashSet()) { Player.id(it) }
        tracks.count { Player.id(it) in ids }
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when {
            missing.isEmpty() -> PillButton(tr("Завантажено"), {}, icon = Icons.Rounded.DownloadDone, primary = false, height = 48.dp)
            queued > 0 -> PillButton(tr("Завантажую: лишилось {n}", "n" to queued), {}, icon = Icons.Rounded.Download, primary = false, height = 48.dp)
            else -> PillButton(
                tr("Завантажити {n} · {size}", "n" to missing.size, "size" to Downloads.size(Downloads.estimate(missing))),
                { Downloads.add(tracks, group) }, icon = Icons.Rounded.Download, primary = false, height = 48.dp,
            )
        }
        if (long.isNotEmpty()) Text(
            tr("Довгі записи ({n}, близько {size}) завантажуй окремо – з меню біля треку.", "n" to long.size, "size" to Downloads.size(Downloads.estimate(long))),
            style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
        )
    }
}

@Composable
private fun Card(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) = Column(
    modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp))
        .background(tone.surfaceHigh).padding(16.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp), content = content,
)

@Composable
private fun Progress() {
    val left = Downloads.waiting.size
    val failed = Downloads.failed.size
    if (left > 0) Card {
        val done = Downloads.batch - left
        Text(tr("Завантажую {done} з {all}", "done" to done, "all" to Downloads.batch), style = type(16f, 700), color = tone.onSurface)
        LinearProgressIndicator(
            progress = { done.toFloat() / Downloads.batch.coerceAtLeast(1) },
            modifier = Modifier.fillMaxWidth().height(8.dp).clip(CircleShape), color = tone.primary, trackColor = tone.surfaceHighest, drawStopIndicator = {},
        )
        Text(
            Downloads.problem ?: tr("Екран можна вимкнути. Не закривай Nota зі списку застосунків."),
            style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(
                if (Downloads.paused) tr("Продовжити") else tr("Пауза"), { Downloads.pause(!Downloads.paused) },
                icon = if (Downloads.paused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause, primary = false, height = 40.dp,
            )
            PillButton(tr("Скасувати"), { Downloads.cancel() }, icon = Icons.Rounded.Close, primary = false, height = 40.dp)
        }
    } else if (failed > 0) Card {
        Text(tr("Не завантажилось: {n}", "n" to songs(failed)), style = type(16f, 700), color = tone.onSurface)
        Text(tr("YouTube Music не віддав ці пісні. Завантаження працюють лише з передплатою, а деякі пісні автор не дозволяє завантажувати."), style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant)
        PillButton(tr("Спробувати ще раз"), { Downloads.retry() }, icon = Icons.Rounded.Refresh, primary = false, height = 40.dp)
    }
}

/** How many there are, how much space they take and until what day they are valid. */
@Composable
private fun Summary(count: Int) {
    val until = Downloads.expires
    Column(Modifier.padding(start = 24.dp, end = 24.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            listOfNotNull(songs(count), Downloads.size(Downloads.bytes), until?.let { tr("діють до {day}", "day" to day(it)) }).joinToString(" · "),
            style = type(14f), color = tone.onSurfaceVariant,
        )
        if (Downloads.expiring) Text(
            tr("Скоро копії перестануть грати. Відкрий Nota з інтернетом хоч на кілька хвилин – YouTube Music продовжить їх."),
            style = type(14f, 600, lineHeight = 1.4f), color = tone.primary,
        )
        if (Downloads.persisted == false) Text(
            tr("Якщо на телефоні скінчиться місце, копії можуть зникнути – тримай вільним хоча б 1 ГБ."),
            style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
        )
    }
}

@Composable
fun DownloadsView(ctx: Ctx, route: Route.Downloads) {
    val copies = Downloads.copies
    val group = Downloads.groups.firstOrNull { it.id == route.group }
    val query = route.query.trim()
    LaunchedEffect(Unit) { Downloads.countPlays() }
    val all = remember(copies, Downloads.plays) { Downloads.tracks }
    val tracks = remember(all, group, query) {
        when {
            group != null -> all.associateBy { it.videoId }.let { map -> group.ids.mapNotNull(map::get) }
            query.isNotEmpty() -> all.filter { "${it.title} ${it.artist}".contains(query, ignoreCase = true) }
            else -> all
        }
    }
    val currentId = UiState.track?.videoId
    val root = group == null && query.isEmpty()
    var clearing by remember { mutableStateOf(false) }
    if (clearing) AlertDialog(
        onDismissRequest = { clearing = false },
        containerColor = tone.surfaceContainer,
        title = { Text(tr("Видалити все завантажене?"), style = type(20f, 700), color = tone.onSurface) },
        text = { Text(tr("Без інтернету ці пісні вже не зіграють. Лайки й плейлисти лишаться."), style = type(14f, lineHeight = 1.4f), color = tone.onSurfaceVariant) },
        confirmButton = { TextBtn(tr("Видалити"), { clearing = false; Downloads.clear() }) },
        dismissButton = { TextBtn(tr("Скасувати"), { clearing = false }) },
    )
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = 4.dp, bottom = 32.dp)) {
        item(key = "h1") { H1(group?.title ?: if (query.isNotEmpty()) "«$query»" else tr("Завантажене")) }
        if (ctx.remoteMode) item(key = "remote") {
            Card {
                Text(tr("Зараз Nota керує ПК, а ці пісні грають на телефоні. Перемкни «Де грати» на цей телефон."), style = type(14f, lineHeight = 1.4f), color = tone.onSurface)
                PillButton(tr("Де грати"), ctx.openDevices, icon = Icons.Rounded.Devices, primary = false, height = 40.dp)
            }
        }
        if (root && !ctx.remoteMode && !Resume.begun && currentId != null && Downloads.has(currentId)) item(key = "continue") { ContinueCard(ctx.backend) }
        if (tracks.isNotEmpty()) item(key = "play") {
            Row(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PillButton(tr("Слухати"), { ctx.backend.play(tracks.map { it.raw }, 0) }, icon = Icons.Rounded.PlayArrow)
                PillButton(tr("Перемішати"), { ctx.backend.play(tracks.shuffled().map { it.raw }, 0) }, icon = Icons.Rounded.Shuffle, primary = false)
            }
        }
        if (root && all.isNotEmpty()) item(key = "summary") { Summary(all.size) }
        if (root) item(key = "progress") { Progress() }
        if (root && !ctx.remoteMode && Net.online) item(key = "liked") { LikedCard(ctx, all.isEmpty()) }
        if (root && Downloads.groups.isNotEmpty()) item(key = "groups") {
            SectionHead(tr("Альбоми й плейлисти"))
            Shelf(
                Downloads.groups.map { ShelfItem(it.type, it.id, it.title, songs(it.ids.count(Downloads::has)), it.cover, JSONObject()) }, null,
                onOpen = { ctx.nav.go(Route.Downloads(it.id)) },
                onPlay = { item -> Downloads.groups.firstOrNull { it.id == item.id }?.ids?.mapNotNull { copies[it]?.takeIf { c -> c.ready }?.track }?.takeIf { it.isNotEmpty() }?.let { ctx.backend.play(it, 0) } },
            )
            Spacer(Modifier.height(24.dp))
        }
        if (tracks.isEmpty() && !(root && Net.online)) item(key = "empty") {
            StateBox(
                if (query.isNotEmpty()) tr("Нічого не знайшлося") else tr("Тут порожньо"),
                if (query.isNotEmpty()) tr("Без інтернету пошук бачить лише завантажене.") else tr("Коли з'явиться інтернет, завантаж пісні – і вони гратимуть без нього."),
            )
        }
        val raws = tracks.map { it.raw }
        itemsIndexed(tracks, key = { _, t -> "copy:${t.videoId}" }) { i, t ->
            Swipe({ Downloads.remove(listOf(t.videoId)) }, Modifier.animateItem().padding(horizontal = 16.dp, vertical = 1.dp)) {
                TrackRow(t, first = i == 0, last = i == tracks.lastIndex, current = t.videoId == currentId, onPlay = { ctx.backend.play(raws, i) })
            }
        }
        if (group != null) item(key = "drop") {
            PillButton(tr("Прибрати із завантаженого"), { Downloads.remove(group.ids); ctx.nav.back() }, Modifier.padding(16.dp), primary = false, height = 48.dp)
        }
        if (root && (all.isNotEmpty() || Downloads.waiting.isNotEmpty())) item(key = "settings") {
            Spacer(Modifier.height(24.dp))
            Card {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(tr("Завантажувати лише через Wi-Fi"), style = type(15f, 600), color = tone.onSurface)
                        Text(tr("Вільно на телефоні: {free}", "free" to Downloads.size(remember(copies.size) { Downloads.free() })), style = type(13f), color = tone.onSurfaceVariant)
                    }
                    Switch(Downloads.wifiOnly, { Downloads.onlyWifi(it) })
                }
                PillButton(tr("Видалити все"), { clearing = true }, primary = false, height = 40.dp)
            }
        }
    }
}

/** Swiping left removes the copy; the song stays in YouTube Music. */
@Composable
private fun Swipe(onRemove: () -> Unit, modifier: Modifier, content: @Composable () -> Unit) {
    val state = rememberSwipeToDismissBoxState(positionalThreshold = { it * 0.4f })
    SwipeToDismissBox(
        state, modifier = modifier, enableDismissFromStartToEnd = false, onDismiss = { onRemove() },
        backgroundContent = {
            // At rest the background is not drawn: it would show from under the rounded
            // corners of the row.
            if (state.dismissDirection == SwipeToDismissBoxValue.EndToStart) Row(
                Modifier.fillMaxSize().clip(RoundedCornerShape(20.dp)).background(tone.secondaryContainer).padding(end = 24.dp),
                horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically,
            ) { Text(tr("Прибрати"), style = type(14f, 650), color = tone.onSecondaryContainer) }
        },
    ) { content() }
}

/** The shortest way to music for the road: all liked songs in one tap. */
@Composable
private fun LikedCard(ctx: Ctx, empty: Boolean) {
    var loading by remember { mutableStateOf(false) }
    var liked by remember { mutableStateOf<List<JSONObject>?>(null) }
    val scope = rememberCoroutineScope()
    val missing = remember(liked, Downloads.copies) { liked?.let(Downloads::missing)?.filterNot(Downloads::long) }
    if (missing?.isEmpty() == true && !empty || Downloads.waiting.isNotEmpty()) return
    Card {
        Text(tr("Музика без інтернету"), style = type(16f, 700), color = tone.onSurface)
        Text(
            tr("Завантаж улюблені пісні одразу або відкрий альбом чи плейлист і натисни «Завантажити». Потрібна передплата YouTube Premium. Раз на 30 днів Nota треба відкрити з інтернетом."),
            style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
        )
        val list = liked
        if (list != null && list.isNotEmpty()) DownloadRow(
            ctx, list, Downloads.Group("VLLM", "playlist", tr("Улюблені треки"), list.first().optString("cover"), list.map { Player.id(it) }),
        ) else PillButton(if (loading) tr("Рахую улюблені пісні…") else tr("Улюблені пісні"), {
            if (!loading) scope.launch {
                loading = true
                runCatching { ctx.backend.page("VLLM", "playlist") }
                    .onSuccess { data -> liked = objects(data.optJSONArray("sections")).flatMap { TrackUi.list(it.optJSONArray("items")) }.filter { !it.raw.optBoolean("unavailable") }.map { it.raw } }
                    .onFailure { Downloads.toast(it.message ?: tr("Не вдалося завантажити")) }
                loading = false
            }
        }, icon = Icons.Rounded.Download, height = 48.dp)
    }
}
