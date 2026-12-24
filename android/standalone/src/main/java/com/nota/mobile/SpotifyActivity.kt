package com.nota.mobile

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.media.MediaDrm
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.util.UUID

/** Trial: Spotify plays on the phone itself. A separate screen until it is clear that the sound really
    survives with the screen off. */
class SpotifyActivity : ComponentActivity() {
    private val notifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(SystemBarStyle.dark(AndroidColor.TRANSPARENT), SystemBarStyle.dark(AndroidColor.TRANSPARENT))
        super.onCreate(savedInstanceState)
        // The screen can also be opened by a link from the browser: while experiments are
        // off, it does not exist.
        if (!Experiments.on) return finish()
        SpotifyAuth.restore()
        if (savedInstanceState == null) greet()
        setContent { NotaTheme { SpotifyScreen(SpotifyAuth.name) } }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun greet() {
        val widevine = runCatching {
            val drm = MediaDrm(UUID(-0x121074568629b532L, -0x5c37d8232ae2de13L))
            try { drm.getPropertyString("securityLevel") } finally { drm.close() }
        }.getOrElse { it.javaClass.simpleName }
        val free = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
        SpotifyLog.add("екран відкрито: ${SpotifyLog.device()}, Widevine $widevine, батарея ${if (free) "без обмежень" else "з обмеженнями"}, вхід ${if (SpotifyAuth.name == null) "нема" else "є"}")
    }
}

@Composable
internal fun SpotifyScreen(
    name: String?,
    liked: suspend (Int) -> SpotifyApi.Page = SpotifyApi::liked,
    search: suspend (String, Int) -> SpotifyApi.Page = SpotifyApi::search,
) {
    Column(Modifier.fillMaxSize().background(tone.surface).systemBarsPadding().imePadding()) {
        val context = LocalContext.current
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Image(painterResource(R.drawable.spotify_logo), "Spotify", Modifier.height(26.dp))
            Spacer(Modifier.weight(1f))
            TextBtn(tr("Журнал"), { SpotifyLog.share(context) })
            if (name != null) TextBtn(tr("Вийти"), {
                SpotifyPlayer.clear()
                SpotifyService.stop(context)
                SpotifyAuth.signOut()
            })
        }
        if (name == null) SpotifySignIn() else {
            SpotifyTracks(liked, search, Modifier.weight(1f))
            SpotifyBar()
        }
    }
}

@Composable
private fun SpotifySignIn() {
    val context = LocalContext.current
    var client by remember { mutableStateOf("") }
    val signing = SpotifyAuth.signing
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(tr("Spotify на телефоні"), style = type(30f, 800, 115f), color = tone.onSurface)
        Text(
            tr("Потрібні Spotify Premium і власний Client ID – той самий, що й для Nota на ПК. У Dashboard має бути така адреса повернення (Redirect URI):"),
            style = type(14f, lineHeight = 1.5f), color = tone.onSurfaceVariant,
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(SpotifyAuth.REDIRECT, style = type(14f, 650), color = tone.onSurface, modifier = Modifier.weight(1f))
            TextBtn(tr("Скопіювати"), { context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("", SpotifyAuth.REDIRECT)) })
        }
        OutlinedTextField(client, { client = it.trim().take(64) }, singleLine = true, label = { Text("Client ID") }, modifier = Modifier.fillMaxWidth())
        val valid = client.length == 32 && client.all { it in '0'..'9' || it in 'a'..'f' }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PillButton(if (signing == null) tr("Увійти в браузері") else tr("Чекаю на браузер…"), { if (valid) SpotifyAuth.begin(context, client) }, Modifier.alpha(if (valid && signing == null) 1f else 0.5f), height = 48.dp)
            if (signing != null) PillButton(tr("Скасувати"), { signing.cancel() }, primary = false, height = 48.dp)
        }
        if (client.isNotEmpty() && !valid) Text(tr("Client ID – це 32 символи: цифри й літери a–f."), style = type(13f), color = tone.onSurfaceVariant)
        SpotifyAuth.refusal?.let { Text(it, style = type(14f, 600, lineHeight = 1.5f), color = tone.primary) }
    }
}

@Composable
private fun SpotifyTracks(liked: suspend (Int) -> SpotifyApi.Page, search: suspend (String, Int) -> SpotifyApi.Page, modifier: Modifier) {
    val focus = LocalFocusManager.current
    var text by remember { mutableStateOf("") }
    var query by remember { mutableStateOf("") }
    var nonce by remember { mutableIntStateOf(0) }
    val load: suspend (Int) -> SpotifyApi.Page = { from -> if (query.isEmpty()) liked(from) else search(query, from) }
    val state = load(query to nonce) { load(0) }
    var tracks by remember(state) { mutableStateOf((state as? Load.Ready)?.value?.tracks.orEmpty()) }
    var next by remember(state) { mutableStateOf((state as? Load.Ready)?.value?.next) }
    var busy by remember(state) { mutableStateOf(false) }
    val currentId = SpotifyPlayer.current?.optString("videoId")
    LazyColumn(modifier.fillMaxWidth(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item(key = "battery") { BackgroundRow() }
        item(key = "search") {
            OutlinedTextField(
                text, { text = it; if (it.isBlank()) query = "" }, singleLine = true, placeholder = { Text(tr("Пошук у Spotify")) },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { query = text.trim(); focus.clearFocus() }),
                modifier = Modifier.fillMaxWidth().padding(16.dp),
            )
        }
        item(key = "head") { SectionHead(if (query.isEmpty()) tr("Улюблені пісні") else "«$query»") }
        stateItems(state) { nonce++ }
        if (state is Load.Ready && tracks.isEmpty()) item(key = "empty") { StateBox(tr("Тут порожньо"), null) }
        itemsIndexed(tracks, key = { i, _ -> i }) { i, raw ->
            val gone = raw.optBoolean("unavailable")
            val track = remember(raw) { TrackUi.from(raw) }
            Box(Modifier.padding(horizontal = 16.dp, vertical = 1.dp).alpha(if (gone) 0.45f else 1f)) {
                TrackRow(
                    track, first = i == 0, last = i == tracks.lastIndex, current = track.videoId == currentId,
                    onPlay = { if (!gone) tracks.filter { !it.optBoolean("unavailable") }.let { SpotifyPlayer.play(it, it.indexOf(raw)) } }, menu = false,
                )
            }
        }
        next?.let { from ->
            item(key = "more") {
                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                    PillButton(if (busy) tr("Завантажую…") else tr("Показати ще"), {
                        if (!busy) {
                            busy = true
                            uiScope.launch {
                                try {
                                    val page = load(from)
                                    tracks = tracks + page.tracks
                                    next = page.next
                                } catch (e: SpotifyFault) {
                                    android.widget.Toast.makeText(App.context, e.message, android.widget.Toast.LENGTH_LONG).show()
                                }
                                busy = false
                            }
                        }
                    }, primary = false, height = 40.dp)
                }
            }
        }
    }
}

@Composable
private fun SpotifyBar() {
    val track: JSONObject = SpotifyPlayer.current ?: return
    val phase = SpotifyPlayer.phase
    var position by remember { mutableDoubleStateOf(SpotifyPlayer.position()) }
    LaunchedEffect(phase, track) { while (true) { position = SpotifyPlayer.position(); delay(300) } }
    val duration = SpotifyPlayer.duration
    Column(Modifier.fillMaxWidth().padding(8.dp).clip(RoundedCornerShape(28.dp)).background(tone.surfaceContainer).padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Art(track.optString("cover"), 160, Modifier.size(52.dp), RoundedCornerShape(12.dp))
            Column(Modifier.weight(1f)) {
                Text(track.optString("title"), style = type(16f, 650), color = tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val note = SpotifyPlayer.error ?: if (phase == SpotifyPlayer.Phase.Loading) tr("Вмикаю…") else track.optString("artist")
                Text(note, style = type(13f), color = if (SpotifyPlayer.error != null) tone.primary else tone.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        WavyProgress({ if (duration > 0) (position / duration).toFloat() else 0f }, phase == SpotifyPlayer.Phase.Playing, { SpotifyPlayer.seek(it * SpotifyPlayer.duration) })
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(clock((position * 1000).toLong()), style = type(12f, 600), color = tone.onSurfaceVariant, modifier = Modifier.weight(1f))
            IconBtn(Icons.Rounded.SkipPrevious, tr("Попередній"), SpotifyPlayer::previous, size = 48.dp)
            Spacer(Modifier.width(8.dp))
            PlayButton(SpotifyPlayer.wanted, SpotifyPlayer::toggle, 72.dp, 88.dp, 52.dp, connecting = phase == SpotifyPlayer.Phase.Loading)
            Spacer(Modifier.width(8.dp))
            IconBtn(Icons.Rounded.SkipNext, tr("Наступний"), SpotifyPlayer::next, size = 48.dp)
            Text(clock((duration * 1000).toLong()), style = type(12f, 600), color = tone.onSurfaceVariant, textAlign = androidx.compose.ui.text.style.TextAlign.End, modifier = Modifier.weight(1f))
        }
    }
}
