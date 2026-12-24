package com.nota.mobile

import android.os.Build
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbUp
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material.icons.outlined.ThumbDown
import androidx.compose.material.icons.outlined.ThumbUp
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.zIndex
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.foundation.border
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import coil.compose.AsyncImage
import coil.request.ImageRequest
import kotlinx.coroutines.delay

@Composable
fun NowView(ctx: Ctx, bottomInset: androidx.compose.ui.unit.Dp, onClose: () -> Unit) {
    val track = UiState.track
    var showQueue by remember { mutableStateOf(false) }
    val view = androidx.compose.ui.platform.LocalView.current
    DisposableEffect(showQueue) {
        view.keepScreenOn = !showQueue
        onDispose { view.keepScreenOn = false }
    }
    Box(
        Modifier.fillMaxSize().clipToBounds().background(tone.surfaceLowest)
            .clickable(remember { androidx.compose.foundation.interaction.MutableInteractionSource() }, indication = null) {},
    ) {
        if (track != null) Backdrop(track.cover)
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.statusBars).padding(start = 16.dp, end = 16.dp, bottom = bottomInset)) {
            if (track == null) {
                Row(Modifier.padding(top = 12.dp)) { GlassPill { IconBtn(Icons.Rounded.KeyboardArrowDown, tr("Закрити"), onClose, size = 40.dp, iconSize = 22.dp, tint = tone.onSurface) } }
                StateBox(null, tr("Увімкни трек – і тут з'явиться текст"), Modifier.weight(1f))
                return@Column
            }
            val coverMode = !showQueue && UiState.lyrics.status in setOf("none", "instrumental", "error")
            if (coverMode) {
                NowActions(ctx, track, showQueue, { showQueue = !showQueue }, onClose)
                CoverPane(ctx, track, onClose, Modifier.weight(1f).fillMaxWidth())
                return@Column
            }
            NowHeader(ctx, track, onClose)
            NowActions(ctx, track, showQueue, { showQueue = !showQueue }, onClose)
            Box(Modifier.weight(1f).fillMaxWidth().padding(top = 8.dp)) {
                if (showQueue) QueuePane(ctx) else LyricsPane(ctx)
            }
        }
    }
}

@Composable
private fun GlassPill(content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) {
    Row(
        Modifier.clip(CircleShape).background(tone.surfaceHigh.copy(alpha = 0.45f))
            .border(1.dp, Color.White.copy(alpha = 0.08f), CircleShape).padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
private fun Backdrop(cover: String) {
    val context = LocalContext.current
    val saturate = remember { ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(1.5f) }) }
    AsyncImage(
        model = ImageRequest.Builder(context).data(sized(cover, 60)).size(24).build(),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        colorFilter = saturate,
        modifier = Modifier.fillMaxSize()
            .graphicsLayer { scaleX = 1.4f; scaleY = 1.4f; alpha = 0.65f }
            .then(if (Build.VERSION.SDK_INT >= 31) Modifier.blur(48.dp, BlurredEdgeTreatment.Unbounded) else Modifier),
    )
    Box(
        Modifier.fillMaxSize().background(
            Brush.verticalGradient(listOf(tone.surfaceLowest.copy(alpha = 0.15f), tone.surfaceLowest.copy(alpha = 0.55f), tone.surfaceLowest.copy(alpha = 0.8f))),
        ),
    )
}

internal fun albumId(track: TrackUi): String = track.raw.optJSONObject("album")?.optString("id").orEmpty()

internal fun artistId(track: TrackUi): String {
    val artists = track.raw.optJSONArray("artists") ?: return ""
    return (0 until artists.length()).firstNotNullOfOrNull { artists.optJSONObject(it)?.optString("id")?.ifEmpty { null } }.orEmpty()
}

private fun Modifier.opens(ctx: Ctx, id: String, kind: String, onClose: () -> Unit): Modifier =
    if (id.isEmpty() || UiState.ad) this
    else clip(RoundedCornerShape(8.dp)).clickable { onClose(); ctx.nav.go(Route.Page(id, kind)) }

@Composable
private fun TrackTitle(ctx: Ctx, track: TrackUi, onClose: () -> Unit, size: Float, center: Boolean) {
    val align = if (center) TextAlign.Center else TextAlign.Start
    Text(
        track.title, style = type(size, 850, 115f, -0.5f, 1.12f), color = tone.onSurface, textAlign = align,
        maxLines = 3, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.opens(ctx, albumId(track), "album", onClose),
    )
    Text(
        if (UiState.ad) tr("Реклама YouTube") else track.artist,
        style = type(15f, 600), color = tone.primary, textAlign = align, maxLines = 1, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(top = 8.dp).opens(ctx, artistId(track), "artist", onClose),
    )
}

@Composable
private fun NowHeader(ctx: Ctx, track: TrackUi, onClose: () -> Unit) {
    val radius by animateDpAsState(if (UiState.playing) 36.dp else 28.dp, springStd(), label = "cover")
    Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Art(track.cover, 240, Modifier.size(88.dp), RoundedCornerShape(radius))
        Column(Modifier.weight(1f).padding(start = 16.dp)) { TrackTitle(ctx, track, onClose, 22f, center = false) }
        MenuButton({ SongMenu.show(track) })
    }
}

@Composable
private fun CoverPane(ctx: Ctx, track: TrackUi, onClose: () -> Unit, modifier: Modifier) {
    val radius by animateDpAsState(if (UiState.playing) 56.dp else 32.dp, springStd(), label = "bigcover")
    val position by produceState(UiState.displayedPositionMs()) {
        while (true) {
            value = UiState.displayedPositionMs()
            delay(250)
        }
    }
    val durationMs = UiState.durationMs
    Column(modifier.padding(top = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            Art(track.cover, 720, Modifier.size(minOf(maxWidth, maxHeight)), RoundedCornerShape(radius))
        }
        Row(Modifier.fillMaxWidth().padding(top = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.width(48.dp))
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) { TrackTitle(ctx, track, onClose, 24f, center = true) }
            MenuButton({ SongMenu.show(track) })
        }
        WavyProgress(
            ratio = { if (durationMs > 0) UiState.displayedPositionMs().toFloat() / durationMs else 0f },
            playing = UiState.playing,
            onPreview = { UiState.previewPosition((it * durationMs).toLong()) },
            onSeek = { if (durationMs > 0) ctx.backend.control("seek", it * durationMs / 1000.0) },
            modifier = Modifier.padding(top = 16.dp, start = 4.dp, end = 4.dp),
        )
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
            Text(clock(position), style = type(12f, 600), color = tone.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
            Text(clock(durationMs), style = type(12f, 600), color = tone.onSurfaceVariant)
        }
        Row(
            Modifier.padding(top = 8.dp, bottom = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconBtn(Icons.Rounded.SkipPrevious, tr("Попередній / на початок"), { ctx.backend.control("previous") }, size = 64.dp, iconSize = 32.dp, tint = tone.onSurface)
            PlayButton(UiState.playing, { ctx.backend.control("toggle") }, pausedWidth = 96.dp, playingWidth = 72.dp, height = 72.dp, iconSize = 36.dp, connecting = UiState.connecting)
            IconBtn(Icons.Rounded.SkipNext, tr("Наступний"), { ctx.backend.control("next") }, size = 64.dp, iconSize = 32.dp, tint = tone.onSurface)
        }
    }
}

@Composable
private fun NowActions(ctx: Ctx, track: TrackUi, showQueue: Boolean, toggleQueue: () -> Unit, onClose: () -> Unit) {
    var rating by remember(track.videoId) { mutableStateOf("INDIFFERENT") }
    val rated = UiState.loggedIn && !track.local
    LaunchedEffect(track.videoId, rated) {
        if (rated) rating = ctx.backend.obj("rating", track.videoId)?.optString("status")?.ifEmpty { null } ?: "INDIFFERENT"
    }
    val size = 40.dp
    val icon = 20.dp
    Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        GlassPill {
            IconBtn(Icons.Rounded.KeyboardArrowDown, tr("Закрити"), onClose, size = size, iconSize = 24.dp, tint = tone.onSurface)
            if (rated) {
                fun rate(value: String) {
                    val next = if (rating == value) "INDIFFERENT" else value
                    rating = next
                    ctx.backend.rate(track.videoId, next)
                }
                val liked = rating == "LIKE"
                IconBtn(
                    if (liked) Icons.Rounded.ThumbUp else Icons.Outlined.ThumbUp, tr("Подобається"), { rate("LIKE") },
                    size = size, iconSize = icon, container = if (liked) tone.primaryContainer else null,
                    tint = if (liked) tone.onPrimaryContainer else tone.onSurfaceVariant,
                )
                IconBtn(
                    if (rating == "DISLIKE") Icons.Rounded.ThumbDown else Icons.Outlined.ThumbDown, tr("Не подобається"), { rate("DISLIKE") },
                    size = size, iconSize = icon, active = rating == "DISLIKE",
                )
            }
        }
        Spacer(Modifier.weight(1f))
        GlassPill {
            IconBtn(Icons.Rounded.Translate, tr("Переклад тексту"), { UiState.translate = !UiState.translate }, size = size, iconSize = icon, active = UiState.translate)
            IconBtn(Icons.Rounded.Shuffle, tr("Перемішати"), { ctx.backend.control("shuffle") }, size = size, iconSize = icon, active = UiState.shuffle)
            IconBtn(
                if (UiState.repeat == "one") Icons.Rounded.RepeatOne else Icons.Rounded.Repeat, tr("Повтор"), { ctx.backend.control("repeat") },
                size = size, iconSize = icon, active = UiState.repeat != "off",
            )
            IconBtn(Icons.Rounded.Devices, tr("Де грати"), ctx.openDevices, size = size, iconSize = icon)
            IconBtn(
                if (showQueue) Icons.Rounded.Lyrics else Icons.Rounded.QueueMusic, if (showQueue) tr("Текст") else tr("Черга"),
                toggleQueue, size = size, iconSize = icon, active = showQueue,
            )
        }
    }
    if (UiState.lyrics.status == "synced" && !showQueue) {
        LyricOffset.version
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Текст"), style = type(13f, 600), color = tone.onSurfaceVariant, modifier = Modifier.padding(end = 8.dp))
            GlassPill {
                IconBtn(Icons.Rounded.Remove, tr("Текст раніше на 0.5 с"), { LyricOffset.shift(track.videoId, -0.5) }, size = 32.dp, iconSize = 16.dp)
                Text(
                    LyricOffset.label(track.videoId), style = type(12f, 650), color = tone.onSurfaceVariant,
                    modifier = Modifier.clip(CircleShape).clickable { LyricOffset.reset(track.videoId) }.padding(horizontal = 6.dp, vertical = 4.dp),
                )
                IconBtn(Icons.Rounded.Add, tr("Текст пізніше на 0.5 с"), { LyricOffset.shift(track.videoId, 0.5) }, size = 32.dp, iconSize = 16.dp)
            }
        }
    }
}

private fun lyricMessage(status: String): String = when (status) {
    "idle" -> tr("Увімкни трек – і тут з'явиться текст")
    "loading" -> tr("Шукаю текст…")
    "none" -> tr("Тексту для цього треку не знайшлося")
    "instrumental" -> tr("Інструментал – без слів")
    "error" -> tr("Не вдалося завантажити текст")
    else -> ""
}

private class TimedWord(val word: String, val from: Double, val to: Double, val space: Boolean = true)
private class LineModel(val start: Double, val words: List<TimedWord>) {
    val text: String get() = buildString { words.forEach { append(it.word); if (it.space) append(' ') } }.trim()
}

private fun buildLineModels(lines: List<LyricLine>, duration: Double): List<LineModel> = lines.mapIndexed { index, line ->
    val start = line.t
    if (line.words.isNotEmpty()) return@mapIndexed LineModel(start, line.words.map { TimedWord(it.text, it.t, it.t + it.d, it.space) })
    val nextStart = if (index + 1 < lines.size) lines[index + 1].t else maxOf(start + 4, if (duration > 0) duration else start + 4)
    val words = line.text.split(Regex("\\s+")).filter { it.isNotEmpty() }
    val letters = words.sumOf { it.length }
    val gap = maxOf(0.4, nextStart - start)
    val natural = words.size * 0.32 + letters * 0.05 + 0.3
    val sung = if (gap <= natural * 1.8) gap * 0.94 else natural * 1.25
    val weights = words.map { it.length + 2 }
    val total = weights.sum().coerceAtLeast(1)
    var cursor = start
    val timed = words.mapIndexed { i, word ->
        val length = sung * weights[i] / total
        TimedWord(word, cursor, cursor + length).also { cursor += length }
    }
    LineModel(start, timed)
}

private fun findLine(models: List<LineModel>, time: Double): Int {
    var lo = 0
    var hi = models.lastIndex
    var found = -1
    while (lo <= hi) {
        val mid = (lo + hi) ushr 1
        if (models[mid].start <= time + 0.12) { found = mid; lo = mid + 1 } else hi = mid - 1
    }
    return found
}

@Composable
private fun rememberPlaybackSeconds(): State<Double> = produceState(UiState.displayedPositionMs() / 1000.0) {
    while (true) {
        if (UiState.playing) withFrameMillis { } else delay(200)
        value = UiState.displayedPositionMs() / 1000.0 + LyricOffset.of(UiState.track?.videoId)
    }
}

@Composable
private fun LyricsPane(ctx: Ctx) {
    val ly = UiState.lyrics
    val translation = rememberTranslation(ly)
    when {
        ly.status == "synced" && ly.lines.isNotEmpty() -> SyncedLyrics(ctx, ly, translation)
        ly.status == "plain" && ly.plain.isNotEmpty() -> LazyColumn(Modifier.fillMaxSize().fadeEdges(), contentPadding = PaddingValues(top = 24.dp, bottom = 80.dp)) {
            item { Text(tr("Для цього треку є лише текст без синхронізації."), style = type(12.5f), color = tone.outline, modifier = Modifier.padding(start = 12.dp, bottom = 20.dp)) }
            if (translation.isEmpty()) {
                item { Text(ly.plain, style = type(22f, 600, lineHeight = 1.7f), color = tone.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp)) }
            } else itemsIndexed(ly.plain.split('\n')) { i, line ->
                Column(Modifier.padding(horizontal = 12.dp)) {
                    Text(line, style = type(22f, 600, lineHeight = 1.5f), color = tone.onSurfaceVariant)
                    translation.getOrNull(i)?.takeIf { it.isNotEmpty() && !it.equals(line.trim(), true) }?.let {
                        Text(it, style = type(15f, 600, lineHeight = 1.3f), color = tone.outline, modifier = Modifier.padding(bottom = 10.dp))
                    }
                }
            }
            if (ly.source.isNotEmpty()) item { LyricsSource(ly.source) }
        }
        else -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(
                lyricMessage(ly.status), style = type(18f), color = tone.onSurfaceVariant,
                textAlign = TextAlign.Center, modifier = Modifier.padding(24.dp),
            )
        }
    }
}

@Composable
private fun rememberTranslation(ly: LyricsUi): List<String> {
    val context = LocalContext.current
    val on = UiState.translate
    val texts = remember(ly) {
        when (ly.status) {
            "synced" -> ly.lines.map { it.text }
            "plain" -> ly.plain.split('\n')
            else -> emptyList()
        }
    }
    return produceState(emptyList<String>(), texts, on, I18n.lang) {
        if (!on || texts.isEmpty()) { value = emptyList(); return@produceState }
        val result = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { Lyrics.translate(texts) }
        when {
            result == null -> android.widget.Toast.makeText(context, tr("Не вдалося перекласти"), android.widget.Toast.LENGTH_SHORT).show()
            result.first -> android.widget.Toast.makeText(context, tr("Пісня вже твоєю мовою"), android.widget.Toast.LENGTH_SHORT).show()
            else -> value = result.second
        }
    }.value
}

@Composable
private fun LyricsSource(source: String) {
    Text(tr("Джерело тексту: {source}", "source" to source), style = type(12.5f), color = tone.outline, modifier = Modifier.padding(start = 12.dp, top = 24.dp))
}

private fun Modifier.fadeEdges(): Modifier = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    drawRect(
        Brush.verticalGradient(0f to Color.Transparent, 0.12f to Color.Black, 0.8f to Color.Black, 1f to Color.Transparent),
        blendMode = BlendMode.DstIn,
    )
}

@Composable
private fun SyncedLyrics(ctx: Ctx, ly: LyricsUi, translation: List<String>) {
    val duration = UiState.durationMs / 1000.0
    val models = remember(ly, duration > 0) { buildLineModels(ly.lines, duration) }
    val time = rememberPlaybackSeconds()
    val active by remember(models) { derivedStateOf { findLine(models, time.value) } }
    val listState = rememberLazyListState()
    var follow by remember { mutableStateOf(true) }
    val dragged by listState.interactionSource.collectIsDraggedAsState()
    LaunchedEffect(dragged) { if (dragged) follow = false }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val viewport = maxHeight
        val viewportPx = constraints.maxHeight
        LaunchedEffect(listState.isScrollInProgress) {
            if (listState.isScrollInProgress || follow) return@LaunchedEffect
            val line = listState.layoutInfo.visibleItemsInfo.firstOrNull { it.index == maxOf(active, 0) } ?: return@LaunchedEffect
            if (line.offset in (-viewportPx * 0.15f).toInt()..(viewportPx * 0.35f).toInt()) follow = true
        }
        LaunchedEffect(active, models, follow) { if (follow) listState.animateScrollToItem(maxOf(active, 0)) }
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize().fadeEdges(),
            contentPadding = PaddingValues(top = viewport * 0.22f, bottom = viewport * 0.7f),
        ) {
            itemsIndexed(models) { i, model ->
                val trans = translation.getOrNull(i)?.takeIf { it.isNotEmpty() && !it.equals(model.text, true) }.orEmpty()
                LyricLineView(model, i == active, i < active, time, trans) { follow = true; ctx.backend.control("seek", model.start) }
            }
            if (ly.source.isNotEmpty()) item { LyricsSource(ly.source) }
        }
        androidx.compose.animation.AnimatedVisibility(
            !follow,
            Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp),
            enter = androidx.compose.animation.fadeIn() + androidx.compose.animation.scaleIn(springStd()),
            exit = androidx.compose.animation.fadeOut() + androidx.compose.animation.scaleOut(),
        ) {
            PillButton(tr("До поточного рядка"), { follow = true }, icon = Icons.Rounded.Lyrics, primary = false, height = 44.dp)
        }
    }
}

@Composable
private fun LyricLineView(model: LineModel, active: Boolean, past: Boolean, time: State<Double>, translation: String, onSeek: () -> Unit) {
    val onSurface = tone.onSurface
    val base by animateColorAsState(
        onSurface.copy(alpha = if (past) 0.22f else 0.32f), tween(400), label = "ly",
    )
    val scale by animateFloatAsState(if (active) 1.04f else 1f, springStd(), label = "lys")
    val style = type(24f, 800, 112f, -0.4f, 1.22f)
    val modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).clickable(onClick = onSeek)
        .padding(horizontal = 12.dp, vertical = 8.dp)
        .graphicsLayer { scaleX = scale; scaleY = scale; transformOrigin = TransformOrigin(0f, 0.5f) }
    Column(modifier) {
        when {
            model.words.isEmpty() -> Text("♪", style = style, color = if (active) onSurface else base)
            !active -> Text(model.text, style = style, color = base)
            else -> {
                val dim = onSurface.copy(alpha = 0.36f)
                // The text is laid out anew only when the shade of some word changed, not
                // on every frame.
                val text by remember(model, onSurface) { derivedStateOf { val now = time.value; buildAnnotatedString {
                    model.words.forEachIndexed { i, w ->
                        if (i > 0 && model.words[i - 1].space) append(" ")
                        val span = w.to - w.from
                        val p = if (span > 0) (((now - w.from) / span).coerceIn(0.0, 1.0) * 10).toInt() / 10f else 1f
                        withStyle(SpanStyle(color = Color(
                            lerp(dim.red, onSurface.red, p), lerp(dim.green, onSurface.green, p),
                            lerp(dim.blue, onSurface.blue, p), lerp(dim.alpha, onSurface.alpha, p),
                        ))) { append(w.word) }
                    }
                } } }
                Text(text, style = style)
            }
        }
        if (translation.isNotEmpty()) Text(
            translation, style = type(15f, 600, lineHeight = 1.3f),
            color = tone.onSurfaceVariant.copy(alpha = if (active) 0.9f else 0.6f), modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun QueuePane(ctx: Ctx) {
    val queue = UiState.queue
    val context = LocalContext.current
    Column(Modifier.fillMaxSize().padding(bottom = 16.dp).clip(RoundedCornerShape(32.dp)).background(tone.surfaceContainer.copy(alpha = 0.8f))) {
        Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp, top = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Черга"), style = type(20f, 750, 110f), color = tone.onSurface, modifier = Modifier.weight(1f))
            if (queue.isNotEmpty()) TextBtn(tr("Зберегти"), {
                val title = tr("Черга Nota – {date}", "date" to java.text.SimpleDateFormat("d MMMM yyyy", I18n.locale).format(java.util.Date()))
                val ids = org.json.JSONArray(queue.map { it.videoId })
                uiScope.launch {
                    val result = ctx.backend.obj("playlistCreate", title, ids)
                    val text = if (result != null) tr("Збережено плейлист «{title}»", "title" to title) else tr("Не вдалося зберегти – чи увійшов ти в Google?")
                    android.widget.Toast.makeText(context, text, android.widget.Toast.LENGTH_SHORT).show()
                }
            })
            if (queue.size > 1) TextBtn(tr("Очистити"), { ctx.backend.queueClear() })
        }
        if (queue.isEmpty()) {
            Text(tr("Черга порожня"), style = type(14f), color = tone.onSurfaceVariant, modifier = Modifier.padding(24.dp))
            return@Column
        }
        val listState = rememberLazyListState(initialFirstVisibleItemIndex = maxOf(UiState.queueIndex, 0))
        var dragging by remember { mutableIntStateOf(-1) }
        var offset by remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
        var rowHeight by remember { androidx.compose.runtime.mutableFloatStateOf(1f) }
        LazyColumn(state = listState, contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 12.dp)) {
            itemsIndexed(queue, key = { i, t -> "$i:${t.videoId}" }) { i, t ->
                Box(
                    Modifier.padding(vertical = 1.dp)
                        .onSizeChanged { rowHeight = it.height.toFloat().coerceAtLeast(1f) }
                        .zIndex(if (i == dragging) 1f else 0f)
                        .graphicsLayer { translationY = if (i == dragging) offset else 0f },
                ) {
                    TrackRow(
                        t, first = i == 0, last = i == queue.lastIndex, current = i == UiState.queueIndex,
                        onPlay = { ctx.backend.queuePlay(i) }, queueIndex = i,
                        trailing = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(
                                    Icons.Rounded.DragHandle, tr("Перетягнути"), tint = tone.onSurfaceVariant,
                                    modifier = Modifier.size(40.dp).padding(8.dp).pointerInput(i, queue.size) {
                                        detectVerticalDragGestures(
                                            onDragStart = { dragging = i; offset = 0f },
                                            onDragEnd = {
                                                val to = (i + kotlin.math.round(offset / rowHeight).toInt()).coerceIn(0, queue.lastIndex)
                                                dragging = -1
                                                offset = 0f
                                                if (to != i) ctx.backend.queueMove(i, to)
                                            },
                                            onDragCancel = { dragging = -1; offset = 0f },
                                        ) { change, dy ->
                                            change.consume()
                                            offset += dy
                                        }
                                    },
                                )
                            }
                        },
                    )
                }
            }
        }
    }
}
