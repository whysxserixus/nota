package com.nota.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import kotlin.coroutines.resume

private const val CONNECT_MS = 25_000L
private const val ANSWER_MS = 30_000L

/** Waits until the backend can answer. Throws with the reason if it cannot. */
private suspend fun Backend.awaitLink(limit: Long) {
    val status = withTimeoutOrNull(limit) { snapshotFlow { link }.first { it != EngineStatus.Starting } }
    if (status is EngineStatus.Failed) error(status.reason)
    if (status == null) error(tr("YouTube Music довго не відкривається"))
}

private suspend fun Backend.ask(method: String, args: Array<out Any?>): Any? {
    val array = JSONArray()
    args.forEach { array.put(it ?: JSONObject.NULL) }
    val (ok, data) = withTimeoutOrNull(ANSWER_MS) {
        suspendCancellableCoroutine<Pair<Boolean, Any?>> { cont ->
            ytRaw(method, array) { ok, data -> if (cont.isActive) cont.resume(ok to data) }
        }
    } ?: error(tr("YouTube Music не відповів"))
    if (!ok) error((data as? String)?.ifEmpty { null } ?: tr("YouTube Music не відповів"))
    return data
}

/** null – no answer, whatever the reason. */
suspend fun Backend.call(method: String, vararg args: Any?): Any? = try {
    awaitLink(CONNECT_MS)
    ask(method, args)
} catch (e: CancellationException) {
    throw e
} catch (_: Exception) {
    null
}

/** For taps made before the engine is ready: waits long and does not give up after the first failure. */
suspend fun Backend.patient(method: String, vararg args: Any?): JSONObject? {
    withTimeoutOrNull(120_000) { snapshotFlow { link }.first { it == EngineStatus.Ready } } ?: return null
    return call(method, *args) as? JSONObject
}

suspend fun Backend.obj(method: String, vararg args: Any?): JSONObject? = call(method, *args) as? JSONObject

/** Like `obj`, but a failure is an exception with a reason for the screen. */
suspend fun Backend.need(method: String, vararg args: Any?): JSONObject {
    awaitLink(CONNECT_MS)
    return ask(method, args) as? JSONObject ?: error(tr("YouTube Music не відповів"))
}

/** Screen content: `value` stays even when refreshing it failed. */
data class Fetch<T>(val value: T?, val error: String?, val loading: Boolean)

/**
 * First the saved copy (`cached`), then the fresh one. Retries a failure by itself: after
 * 3, 6, 12… 60 s, and at once when the connection comes back.
 */
@Composable
fun <T : Any> fetch(backend: Backend, key: Any, cached: () -> T? = { null }, fresh: () -> Boolean = { false }, block: suspend () -> T): Fetch<T> {
    var state by remember(key) { mutableStateOf(Fetch<T>(null, null, true)) }
    LaunchedEffect(key) {
        val saved = withContext(Dispatchers.IO) { runCatching(cached).getOrNull() }
        if (saved != null && fresh()) {
            state = Fetch(saved, null, false)
            return@LaunchedEffect
        }
        state = Fetch(saved, null, true)
        var pause = 3_000L
        while (true) {
            try {
                state = Fetch(block(), null, false)
                return@LaunchedEffect
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                state = Fetch(state.value, e.message ?: tr("Не вдалося завантажити"), false)
            }
            if (backend.link == EngineStatus.Ready) {
                kotlinx.coroutines.delay(pause)
                pause = (pause * 2).coerceAtMost(60_000)
            } else snapshotFlow { backend.link }.first { it == EngineStatus.Ready }
        }
    }
    return state
}

/** State shown below the saved content or instead of it. When there is no connection, the strip at the
    top already gives the reason. */
fun LazyListScope.fetchItems(backend: Backend, state: Fetch<*>, retry: () -> Unit) {
    val again: @Composable () -> Unit = { PillButton(tr("Спробувати ще раз"), { Engine.retryIfFailed(backend); retry() }, primary = false, height = 40.dp) }
    when {
        state.error != null && state.value == null -> item(key = "failed") { StateBox(tr("Не вдалося завантажити"), state.error + "\n" + tr("Пробую ще раз сам."), action = again) }
        state.error != null && backend.link == EngineStatus.Ready -> item(key = "failed") {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(tr("Показую збережене: {reason}", "reason" to state.error), style = type(13f), color = tone.onSurfaceVariant, modifier = Modifier.weight(1f).padding(end = 12.dp))
                again()
            }
        }
        state.value == null -> item(key = "loading") { LoadingBox() }
    }
}

fun Engine.retryIfFailed(backend: Backend) {
    if (backend is LocalBackend && status is EngineStatus.Failed) retry()
}

/** Strip above the content: what exactly is wrong with the connection now. Absent when all is well. */
@Composable
fun ConnectionBar(backend: Backend) {
    val link = backend.link
    if (link == EngineStatus.Ready) return
    val failed = link as? EngineStatus.Failed
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).clip(RoundedCornerShape(20.dp))
            .background(tone.surfaceHighest).padding(start = 16.dp, end = 8.dp, top = 6.dp, bottom = 6.dp).heightIn(min = 40.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (failed == null) CircularProgressIndicator(Modifier.size(18.dp), color = tone.primary, strokeWidth = 2.5.dp)
        else Icon(Icons.Rounded.CloudOff, null, tint = tone.onSurfaceVariant, modifier = Modifier.size(20.dp))
        val reason = failed?.reason ?: tr("З'єднуюся з YouTube Music…")
        Text(
            if (UiState.connecting && !Downloads.has(UiState.track?.videoId.orEmpty())) "${reason.removeSuffix(".").removeSuffix("…")}. ${tr("Музика ввімкнеться сама.")}" else reason,
            style = type(14f, 550, lineHeight = 1.3f), color = tone.onSurface, maxLines = 3, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(vertical = 4.dp),
        )
        if (failed != null && Net.online) PillButton(tr("Повторити"), { Engine.retry() }, primary = false, height = 40.dp)
    }
}

/** The first thing seen after launch: one tap continues from the same place. */
@Composable
fun ContinueCard(backend: Backend) {
    val track = UiState.track ?: return
    val connecting = UiState.connecting
    val shape = RoundedCornerShape(28.dp)
    Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp)) {
        Row(
            Modifier.fillMaxWidth().clip(shape).background(tone.primaryContainer).clickable { backend.control("toggle") }.padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Art(track.cover, 240, Modifier.size(84.dp), RoundedCornerShape(20.dp))
            Column(Modifier.weight(1f).padding(horizontal = 14.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                val at = UiState.displayedPositionMs()
                Text(
                    when {
                        connecting -> tr("З'єднуюся…")
                        at > 0 -> tr("Продовжити з {time}", "time" to clock(at))
                        else -> tr("Продовжити")
                    },
                    style = type(13f, 700), color = tone.onPrimaryContainer.copy(alpha = 0.8f), maxLines = 1,
                )
                Text(track.title, style = type(18f, 750), color = tone.onPrimaryContainer, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(track.artist, style = type(14f), color = tone.onPrimaryContainer.copy(alpha = 0.8f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            PlayButton(false, { backend.control("toggle") }, pausedWidth = 72.dp, playingWidth = 72.dp, height = 72.dp, iconSize = 34.dp, connecting = connecting)
        }
        val other = Resume.other ?: return@Column
        val item = other.tracks.first()
        Row(
            Modifier.padding(top = 8.dp).fillMaxWidth().clip(CircleShape).background(tone.surfaceHigh).clickable {
                Resume.other = null
                Handoff.pending = other.copy(paused = false)
                Player.listeners.toList().forEach { it() }
            }.padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(Icons.Rounded.Devices, null, tint = tone.onSurfaceVariant, modifier = Modifier.size(20.dp))
            Text(
                tr("З іншого пристрою: {title}", "title" to item.optString("title")), style = type(14f, 600), color = tone.onSurface,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
