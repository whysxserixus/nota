package com.nota.mobile

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil.compose.AsyncImage
import kotlin.math.PI
import kotlin.math.sin

fun <T> springFast() = spring<T>(dampingRatio = 0.55f, stiffness = 700f)
fun <T> springStd() = spring<T>(dampingRatio = 0.7f, stiffness = 380f)

@Composable
fun rememberPress(): Pair<MutableInteractionSource, Boolean> {
    val source = remember { MutableInteractionSource() }
    return source to source.collectIsPressedAsState().value
}

@Composable
fun Art(url: String, px: Int, modifier: Modifier, shape: Shape) {
    Box(modifier.clip(shape).background(tone.surfaceHighest)) {
        if (url.isNotEmpty()) AsyncImage(
            model = sized(url, px), contentDescription = null, contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
        )
    }
}

@Composable
fun IconBtn(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 40.dp,
    width: Dp = size,
    active: Boolean = false,
    tint: Color? = null,
    container: Color? = null,
    iconSize: Dp = 24.dp,
) {
    val (source, pressed) = rememberPress()
    val radius by animateDpAsState(if (pressed || active) 12.dp else size / 2, springFast(), label = "r")
    val bg = when {
        active -> tone.secondaryContainer
        container != null -> container
        else -> Color.Transparent
    }
    val fg = when {
        active -> tone.onSecondaryContainer
        tint != null -> tint
        else -> tone.onSurfaceVariant
    }
    Box(
        modifier.size(width, size).clip(RoundedCornerShape(radius)).background(bg)
            .clickable(source, LocalIndication.current, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, description, tint = fg, modifier = Modifier.size(iconSize)) }
}

@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    primary: Boolean = true,
    height: Dp = 56.dp,
) {
    val (source, pressed) = rememberPress()
    val radius by animateDpAsState(if (pressed) 16.dp else height / 2, springFast(), label = "r")
    val bg = if (primary) tone.primary else tone.secondaryContainer
    val fg = if (primary) tone.onPrimary else tone.onSecondaryContainer
    Row(
        modifier.height(height).clip(RoundedCornerShape(radius)).background(bg)
            .clickable(source, LocalIndication.current, onClick = onClick)
            .padding(horizontal = if (height < 48.dp) 16.dp else 28.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) Icon(icon, null, tint = fg, modifier = Modifier.size(22.dp))
        Text(text, style = type(if (height < 48.dp) 14f else 16f, 650), color = fg, maxLines = 1)
    }
}

@Composable
fun TextBtn(text: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Box(
        modifier.height(40.dp).clip(CircleShape).clickable(onClick = onClick).padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, style = type(14f, 650), color = tone.primary) }
}

@Composable
fun Chip(label: String, selected: Boolean, onClick: () -> Unit) {
    val (source, pressed) = rememberPress()
    val radius by animateDpAsState(if (selected) 20.dp else if (pressed) 12.dp else 8.dp, springFast(), label = "r")
    val shape = RoundedCornerShape(radius)
    Box(
        Modifier.height(40.dp).clip(shape)
            .background(if (selected) tone.secondaryContainer else Color.Transparent)
            .then(if (selected) Modifier else Modifier.border(BorderStroke(1.dp, tone.outline), shape))
            .clickable(source, LocalIndication.current, onClick = onClick)
            .padding(horizontal = 18.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = type(14f, 600), color = if (selected) tone.onSecondaryContainer else tone.onSurfaceVariant, maxLines = 1)
    }
}

@Composable
fun <T> ChipRow(options: List<Pair<T, String>>, active: T, onPick: (T) -> Unit, modifier: Modifier = Modifier) {
    LazyRow(modifier, contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(options) { (value, label) -> Chip(label, value == active) { if (value != active) onPick(value) } }
    }
}

@Composable
fun H1(text: String, modifier: Modifier = Modifier) {
    Text(
        text, style = type(32f, 800, 115f, -0.8f, 1.1f), color = tone.onSurface,
        maxLines = 2, overflow = TextOverflow.Ellipsis,
        modifier = modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 24.dp),
    )
}

@Composable
fun SectionHead(text: String) {
    Text(
        text, style = type(24f, 750, 110f, -0.2f, 1.2f), color = tone.onSurface,
        maxLines = 2, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
    )
}

@Composable
fun MediaCard(
    item: ShelfItem,
    current: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onPlay: (() -> Unit)? = null,
    rank: Int? = null,
) {
    val (source, pressed) = rememberPress()
    val artRadius by animateDpAsState(if (pressed) 32.dp else 20.dp, springStd(), label = "r")
    val scale by animateFloatAsState(if (pressed) 0.96f else 1f, springStd(), label = "s")
    val artist = item.type == "artist"
    val shape = if (artist) CircleShape else RoundedCornerShape(artRadius)
    Column(
        modifier.clip(RoundedCornerShape(28.dp)).clickable(source, LocalIndication.current, onClick = onClick)
            .padding(start = 8.dp, end = 8.dp, top = 8.dp, bottom = 12.dp),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f).graphicsLayer { scaleX = scale; scaleY = scale }) {
            val outline = if (current) Modifier.border(3.dp, tone.primary, if (artist) CircleShape else RoundedCornerShape(artRadius + 6.dp)).padding(6.dp) else Modifier
            Art(item.cover, 360, Modifier.fillMaxSize().then(outline), shape)
            if (rank != null) Box(
                Modifier.padding(8.dp).heightIn(min = 32.dp).widthIn(min = 32.dp).clip(CircleShape).background(tone.primary).padding(horizontal = 8.dp),
                contentAlignment = Alignment.Center,
            ) { Text("$rank", style = type(14f, 800), color = tone.onPrimary) }
            if (current && !artist && onPlay != null) {
                val (playSource, playPressed) = rememberPress()
                val r by animateDpAsState(if (playPressed) 26.dp else 16.dp, springFast(), label = "fab")
                Box(
                    Modifier.align(Alignment.BottomEnd).padding(10.dp).size(52.dp)
                        .shadow(6.dp, RoundedCornerShape(r)).clip(RoundedCornerShape(r))
                        .background(if (playPressed) tone.primary else tone.primaryContainer)
                        .clickable(playSource, LocalIndication.current, onClick = onPlay),
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Rounded.PlayArrow, tr("Увімкнути"), tint = if (playPressed) tone.onPrimary else tone.onPrimaryContainer) }
            }
        }
        Text(
            item.title, style = type(16f, 650, lineHeight = 1.3f),
            color = if (current) tone.primary else tone.onSurface,
            maxLines = 2, overflow = TextOverflow.Ellipsis,
            textAlign = if (artist) TextAlign.Center else TextAlign.Start,
            modifier = Modifier.fillMaxWidth().padding(top = 12.dp),
        )
        if (item.subtitle.isNotEmpty()) Text(
            item.subtitle, style = type(13.5f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
            maxLines = 2, overflow = TextOverflow.Ellipsis,
            textAlign = if (artist) TextAlign.Center else TextAlign.Start,
            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
        )
    }
}

@Composable
fun Shelf(items: List<ShelfItem>, currentId: String?, onOpen: (ShelfItem) -> Unit, onPlay: (ShelfItem) -> Unit) {
    LazyRow(contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 16.dp)) {
        items(items) { item ->
            MediaCard(
                item, current = item.type == "track" && item.id == currentId,
                onClick = { onOpen(item) }, onPlay = { onPlay(item) },
                modifier = Modifier.width(164.dp),
            )
        }
    }
}

@Composable
fun CardGrid(items: List<ShelfItem>, columns: Int, currentId: String?, onOpen: (ShelfItem) -> Unit) {
    Column(Modifier.padding(horizontal = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        items.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth()) {
                row.forEach { item ->
                    MediaCard(item, item.type == "track" && item.id == currentId, { onOpen(item) }, Modifier.weight(1f))
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

data class MenuAction(val label: String, val run: () -> Unit)

@Composable
fun TrackRow(
    track: TrackUi,
    first: Boolean,
    last: Boolean,
    current: Boolean,
    onPlay: () -> Unit,
    menu: List<MenuAction>,
    extra: String? = null,
    number: Int? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    val (source, pressed) = rememberPress()
    val round = current || pressed
    val top by animateDpAsState(if (round) (if (current) 28.dp else 20.dp) else if (first) 28.dp else 4.dp, springFast(), label = "t")
    val bottom by animateDpAsState(if (round) (if (current) 28.dp else 20.dp) else if (last) 28.dp else 4.dp, springFast(), label = "b")
    val artRadius by animateDpAsState(if (round) 24.dp else 12.dp, springFast(), label = "a")
    val bg = when {
        current -> tone.secondaryContainer
        pressed -> tone.surfaceHighest
        else -> tone.surfaceLow
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 68.dp)
            .graphicsLayer { alpha = if (UiState.remote || track.local || Downloads.playable(track.videoId)) 1f else 0.4f }
            .clip(RoundedCornerShape(topStart = top.coerceAtLeast(0.dp), topEnd = top.coerceAtLeast(0.dp), bottomStart = bottom.coerceAtLeast(0.dp), bottomEnd = bottom.coerceAtLeast(0.dp)))
            .background(bg)
            .clickable(source, LocalIndication.current, onClick = onPlay)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (number != null) Text(
            "$number", style = type(13f, 600), color = if (current) tone.primary else tone.onSurfaceVariant,
            textAlign = TextAlign.Center, modifier = Modifier.width(24.dp),
        )
        Art(track.cover, 96, Modifier.size(48.dp), RoundedCornerShape(artRadius))
        Column(Modifier.weight(1f)) {
            Text(
                track.title, style = type(15f, 600), maxLines = 1, overflow = TextOverflow.Ellipsis,
                color = if (current) tone.primary else tone.onSurface,
            )
            val sub = listOfNotNull(track.artist.ifEmpty { null }, extra).joinToString(" • ")
            if (sub.isNotEmpty()) Row(verticalAlignment = Alignment.CenterVertically) {
                if (!UiState.remote && Downloads.has(track.videoId)) Icon(
                    Icons.Rounded.DownloadDone, tr("Завантажено"), tint = tone.primary, modifier = Modifier.padding(end = 4.dp).size(14.dp),
                )
                Text(sub, style = type(13f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (trailing != null) trailing()
        else if (menu.isNotEmpty()) {
            var open by remember { mutableStateOf(false) }
            Box {
                IconBtn(Icons.Rounded.MoreVert, tr("Ще"), { open = true })
                DropdownMenu(open, { open = false }, modifier = Modifier.background(tone.surfaceContainer)) {
                    menu.forEach { action ->
                        DropdownMenuItem(
                            text = { Text(action.label, style = type(14f, 500), color = tone.onSurface) },
                            onClick = { open = false; action.run() },
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun StateBox(title: String?, text: String?, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Box(modifier.fillMaxWidth().heightIn(min = 320.dp).padding(horizontal = 24.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (title != null) Text(title, style = type(22f, 750, 110f), color = tone.onSurface, textAlign = TextAlign.Center)
            if (!text.isNullOrEmpty()) Text(text, style = type(14f, lineHeight = 1.5f), color = tone.onSurfaceVariant, textAlign = TextAlign.Center)
            if (action != null) Box(Modifier.padding(top = 8.dp)) { action() }
        }
    }
}

@Composable
fun Spinner(modifier: Modifier = Modifier) {
    val transition = rememberInfiniteTransition(label = "spin")
    val angle by transition.animateFloat(0f, 360f, infiniteRepeatable(tween(1400, easing = LinearEasing)), label = "a")
    val corner by transition.animateFloat(18f, 50f, infiniteRepeatable(tween(700), RepeatMode.Reverse), label = "c")
    Box(modifier.size(48.dp).graphicsLayer { rotationZ = angle }.clip(RoundedCornerShape(corner.toInt())).background(tone.primary))
}

@Composable
fun LoadingBox() {
    Box(Modifier.fillMaxWidth().heightIn(min = 320.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Spinner()
            Text(tr("Завантажую…"), style = type(14f), color = tone.onSurfaceVariant)
        }
    }
}

private fun Modifier.scrub(onMove: (Float) -> Unit, onEnd: (Float) -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val width = size.width.toFloat().coerceAtLeast(1f)
        var ratio = (down.position.x / width).coerceIn(0f, 1f)
        onMove(ratio)
        down.consume()
        while (true) {
            val event = awaitPointerEvent()
            val change = event.changes.firstOrNull { it.id == down.id } ?: break
            if (!change.pressed) break
            ratio = (change.position.x / width).coerceIn(0f, 1f)
            onMove(ratio)
            change.consume()
        }
        onEnd(ratio)
    }
}

@Composable
fun WavyProgress(ratio: () -> Float, playing: Boolean, onSeek: (Float) -> Unit, modifier: Modifier = Modifier, onPreview: (Float) -> Unit = {}) {
    val seek by rememberUpdatedState(onSeek)
    val preview by rememberUpdatedState(onPreview)
    val amplitude by animateFloatAsState(if (playing) 1f else 0f, springStd(), label = "amp")
    val phase = if (playing) {
        rememberInfiniteTransition(label = "wave").animateFloat(0f, 1f, infiniteRepeatable(tween(1100, easing = LinearEasing)), label = "p")
    } else remember { mutableFloatStateOf(0f) }
    var drag by remember { mutableStateOf<Float?>(null) }
    val primary = tone.primary
    val rest = tone.secondaryContainer
    Canvas(
        modifier.fillMaxWidth().height(24.dp).scrub(
            onMove = { drag = it; preview(it) },
            onEnd = { seek(it); drag = null },
        ),
    ) {
        val shown = (drag ?: ratio()).coerceIn(0f, 1f)
        val cy = size.height / 2
        val stroke = 4.dp.toPx()
        val x = shown * size.width
        val restStart = x
        if (restStart < size.width) drawLine(rest, Offset(restStart, cy), Offset(size.width, cy), stroke, StrokeCap.Round)
        drawCircle(primary, 2.dp.toPx(), Offset(size.width - 2.dp.toPx(), cy))
        if (x > 0f) {
            val wave = 24.dp.toPx()
            val amp = 2.6.dp.toPx() * amplitude
            val shift = phase.value * wave
            val path = Path()
            var px = 0f
            path.moveTo(0f, cy + amp * sin(2 * PI * (px - shift) / wave).toFloat())
            val step = 2f
            while (px < x) {
                px = (px + step).coerceAtMost(x)
                path.lineTo(px, cy + amp * sin(2 * PI * (px - shift) / wave).toFloat())
            }
            drawPath(path, primary, style = Stroke(stroke, cap = StrokeCap.Round))
        }
        if (drag != null) drawRoundRect(
            primary, Offset(x - 2.dp.toPx(), 0f), Size(4.dp.toPx(), size.height), CornerRadius(2.dp.toPx()),
        )
    }
}

@Composable
fun PlayButton(playing: Boolean, onClick: () -> Unit, pausedWidth: Dp, playingWidth: Dp, height: Dp, iconSize: Dp = 26.dp, connecting: Boolean = false) {
    val (source, pressed) = rememberPress()
    val width by animateDpAsState(if (playing) playingWidth else pausedWidth, springStd(), label = "w")
    val radius by animateDpAsState(if (pressed) 12.dp else if (playing) height / 2 else 16.dp, springStd(), label = "r")
    val scale by animateFloatAsState(if (pressed) 0.92f else 1f, springFast(), label = "s")
    Box(
        Modifier.size(width, height).graphicsLayer { scaleX = scale; scaleY = scale }
            .clip(RoundedCornerShape(radius)).background(tone.primary)
            .clickable(source, LocalIndication.current, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        if (connecting) androidx.compose.material3.CircularProgressIndicator(Modifier.size(iconSize), color = tone.onPrimary, strokeWidth = 3.dp)
        else Icon(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, tr("Пауза або відтворення"), tint = tone.onPrimary, modifier = Modifier.size(iconSize))
    }
}

fun clock(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "%d:%02d".format(s / 60, s % 60)
}

fun exact(n: Int): String = java.text.NumberFormat.getIntegerInstance(I18n.locale).format(n)
