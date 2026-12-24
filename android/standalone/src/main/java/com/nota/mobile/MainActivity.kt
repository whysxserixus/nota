package com.nota.mobile

import android.Manifest
import androidx.compose.foundation.combinedClickable
import androidx.compose.material.icons.outlined.DownloadForOffline
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.ui.draw.blur
import androidx.compose.ui.graphics.graphicsLayer
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BarChart
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material.icons.rounded.ArrowBack
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.VolumeOff
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.input.pointer.pointerInput
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    private val notifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        Net.watch()
        Downloads.init()
        val crash = prefs().getString("lastCrash", null)
        if (crash != null) {
            setContent { CrashScreen(crash) { prefs().edit().remove("lastCrash").apply(); recreate() } }
            return
        }
        try {
            buildUi()
        } catch (e: Throwable) {
            prefs().edit().putString("lastCrash", e.stackTraceToString()).apply()
            setContent { CrashScreen(e.stackTraceToString()) { prefs().edit().remove("lastCrash").apply(); recreate() } }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    private lateinit var backend: Backend
    private var remoteMode = false

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val delta = when (event.keyCode) {
            KeyEvent.KEYCODE_VOLUME_UP -> 5
            KeyEvent.KEYCODE_VOLUME_DOWN -> -5
            else -> 0
        }
        if (!remoteMode || delta == 0 || !::backend.isInitialized) return super.dispatchKeyEvent(event)
        if (event.action == KeyEvent.ACTION_DOWN) {
            val next = (UiState.volume + delta).coerceIn(0, 100)
            UiState.volume = next
            UiState.volumeHintAt = System.currentTimeMillis()
            backend.control("volume", next.toDouble())
        }
        return true
    }

    private var session by mutableStateOf<Pair<Backend, Boolean>?>(null)
    private val switched = { connect() }
    private var pcWatch: Job? = null

    override fun onDestroy() {
        if (Backends.switched === switched) Backends.switched = null
        pcWatch?.cancel()
        super.onDestroy()
    }

    private fun bind(remotePc: Transfer.Pc?) {
        remoteMode = remotePc != null
        UiState.remote = remoteMode
        backend = Backends.obtain(remotePc?.let { "remote:${it.token}" } ?: "local") {
            remotePc?.let { RemoteBackend(applicationContext, it) } ?: LocalBackend(applicationContext)
        }
        session = backend to remoteMode
    }

    /**
     * Choosing the backend. Local mode – at once. "Control the PC" mode – first a quick check that the PC
     * is reachable: alive → remote almost instantly; offline → play locally (the pairing is kept) and wait
     * in the background for the PC to appear, to reconnect automatically. The soft fallback from
     * RemoteBackend works the same way.
     */
    private fun connect() {
        pcWatch?.cancel()
        pcWatch = null
        val remotePc = if (prefs().getString("mode", "local") == "remote") savedPc() else null
        if (remotePc == null) { bind(null); return }
        // Without a network there is nowhere to look for the PC: show the phone at once.
        if (!Net.online && session == null) bind(null)
        pcWatch = uiScope.launch {
            // A PC that is switched off answers only with a timeout: on start we wait for it a
            // moment, then show the phone.
            val probe = async(Dispatchers.IO) { Discovery.reachable(remotePc) }
            val quick = when {
                session == null -> withTimeoutOrNull(600) { probe.await() } == true
                remoteMode -> probe.await()
                else -> false
            }
            if (quick) { bind(remotePc); return@launch }
            bind(null)
            if (probe.await() && !localBusy()) { bind(remotePc); return@launch }
            var wait = 5_000L
            var tries = 0
            while (isActive) {
                delay(wait)
                wait = (wait * 2).coerceAtMost(30_000L)
                tries += 1
                val found = withContext(Dispatchers.IO) {
                    when {
                        Discovery.reachable(remotePc) -> remotePc
                        tries % 4 == 0 -> Discovery.find(applicationContext, remotePc) // now and then a full search, in case the IP changed
                        else -> null
                    }
                }
                if (!isActive) return@launch
                if (found != null) {
                    // Spotify Connect style: do not take over active local playback. The PC stays
                    // available for manual choice in "Play on"; we return automatically once the music is
                    // paused.
                    if (localBusy()) { wait = 5_000L; continue }
                    if (found.base != remotePc.base) prefs().edit().putString("pc_base", found.base).apply()
                    connect()
                    return@launch
                }
            }
        }
    }

    /** The phone is playing or about to play: do not switch to the PC. */
    private fun localBusy() = !remoteMode && (UiState.playing || UiState.connecting)

    private fun buildUi() {
        Backends.switched = switched
        connect()
        uiScope.launch {
            val size = AppUpdate.check(this@MainActivity)?.takeIf { it > 0 } ?: return@launch
            val prefs = getSharedPreferences("nota", MODE_PRIVATE)
            if (prefs.getLong("updateHinted", 0) == size) return@launch
            prefs.edit().putLong("updateHinted", size).apply()
            android.widget.Toast.makeText(this@MainActivity, tr("На ПК нова версія Nota – Налаштування → «Оновлення з ПК»"), android.widget.Toast.LENGTH_LONG).show()
        }
        setContent {
            val active = session
            if (active == null) {
                NotaTheme {
                    Box(Modifier.fillMaxSize().background(tone.surface), contentAlignment = Alignment.Center) {
                        Spinner(Modifier.size(28.dp))
                    }
                }
                return@setContent
            }
            val (current, remote) = active
            NotaTheme {
                NotaApp(
                    backend = current,
                    remoteMode = remote,
                    hasEngine = !remote,
                    onSwitched = { connect() },
                )
            }
        }
    }

    override fun onStart() {
        super.onStart()
        if (!::backend.isInitialized) return
        val wantRemote = prefs().getString("mode", "local") == "remote" && savedPc() != null
        // Back in the app while in fallback mode? Check at once whether the PC has
        // appeared.
        if (wantRemote && !remoteMode) connect() else backend.refresh()
    }

    private fun prefs() = getSharedPreferences("nota", Context.MODE_PRIVATE)
    private fun savedPc(): Transfer.Pc? {
        val base = prefs().getString("pc_base", null) ?: return null
        val token = prefs().getString("pc_token", null) ?: return null
        return Transfer.Pc(base, token)
    }
}

@Composable
fun NotaTheme(content: @Composable () -> Unit) {
    val c = animatedColors(notaColors(UiState.seed))
    val scheme = darkColorScheme(
        primary = c.primary, onPrimary = c.onPrimary,
        primaryContainer = c.primaryContainer, onPrimaryContainer = c.onPrimaryContainer,
        secondary = c.secondary, secondaryContainer = c.secondaryContainer, onSecondaryContainer = c.onSecondaryContainer,
        tertiaryContainer = c.tertiaryContainer, onTertiaryContainer = c.onTertiaryContainer,
        background = c.surface, onBackground = c.onSurface,
        surface = c.surfaceContainer, onSurface = c.onSurface,
        surfaceVariant = c.surfaceHighest, onSurfaceVariant = c.onSurfaceVariant,
        outline = c.outline,
        surfaceContainerLowest = c.surfaceLowest, surfaceContainerLow = c.surfaceLow,
        surfaceContainer = c.surfaceContainer, surfaceContainerHigh = c.surfaceHigh,
        surfaceContainerHighest = c.surfaceHighest, surfaceBright = c.surfaceBright,
    )
    val body = type(14f)
    MaterialTheme(colorScheme = scheme, typography = Typography(bodyLarge = body, bodyMedium = body, labelLarge = type(14f, 600))) {
        CompositionLocalProvider(LocalNota provides c, LocalContentColor provides c.onSurface) { content() }
    }
}

private enum class Tab(val root: Route, val icon: ImageVector, val activeIcon: ImageVector) {
    HOME(Route.Home(), Icons.Outlined.Home, Icons.Rounded.Home),
    SEARCH(Route.Search(), Icons.Rounded.Search, Icons.Rounded.Search),
    LIBRARY(Route.Library(), Icons.Outlined.LibraryMusic, Icons.Rounded.LibraryMusic),
    DOWNLOADS(Route.Downloads(), Icons.Outlined.DownloadForOffline, Icons.Rounded.DownloadForOffline),
    STATS(Route.Stats(), Icons.Outlined.BarChart, Icons.Rounded.BarChart);

    val label: String
        get() = when (this) {
            HOME -> tr("Головна")
            SEARCH -> tr("Пошук")
            LIBRARY -> tr("Бібліотека")
            DOWNLOADS -> tr("Завантажене")
            STATS -> tr("Статистика")
        }
}

@Composable
internal fun NotaApp(
    backend: Backend,
    remoteMode: Boolean,
    hasEngine: Boolean,
    onSwitched: () -> Unit,
) {
    val context = LocalContext.current
    val cover = UiState.track?.cover.orEmpty()
    LaunchedEffect(cover) { UiState.seed = if (cover.isEmpty()) Seed.DEFAULT else seedFromCover(context, cover) }

    var tab by remember { mutableStateOf(if (!remoteMode && !Net.online && Downloads.any) Tab.DOWNLOADS else Tab.HOME) }
    val navs = remember { Tab.values().associateWith { Nav(it.root) } }
    val nav = navs.getValue(tab)
    var nowOpen by remember { mutableStateOf(false) }
    var settingsOpen by remember { mutableStateOf(false) }
    val offeredBefore = remember { Downloads.offered }
    LaunchedEffect(Downloads.offered) {
        if (Downloads.offered == offeredBefore) return@LaunchedEffect
        nowOpen = false
        settingsOpen = false
        navs.getValue(Tab.DOWNLOADS).reset(Tab.DOWNLOADS.root)
        tab = Tab.DOWNLOADS
    }
    var engineLogin by remember { mutableStateOf(false) }
    var devicesOpen by remember { mutableStateOf(false) }
    val ctx = remember(nav, remoteMode) {
        Ctx(backend, nav, remoteMode, openDevices = { devicesOpen = true }) { settingsOpen = true; nowOpen = false }
    }

    BackHandler(enabled = engineLogin || nowOpen || settingsOpen || nav.stack.size > 1 || tab != Tab.HOME) {
        when {
            engineLogin -> { Engine.load(Engine.HOME); engineLogin = false }
            nowOpen -> nowOpen = false
            settingsOpen -> settingsOpen = false
            nav.back() -> Unit
            else -> tab = Tab.HOME
        }
    }

    Box(Modifier.fillMaxSize().background(tone.surface)) {
        if (engineLogin && hasEngine) {
            AndroidView(
                factory = { context -> org.mozilla.geckoview.GeckoView(context).apply { Engine.session?.let { setSession(it) } } },
                onRelease = { it.releaseSession(); Engine.detached() },
                modifier = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars),
            )
            EngineLoginBar { Engine.load(Engine.HOME); engineLogin = false }
            return@Box
        }

        Column(Modifier.fillMaxSize()) {
          var barHeight by remember { mutableStateOf(0.dp) }
          val density = LocalDensity.current
          Box(Modifier.weight(1f).fillMaxWidth()) {
            Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f).fillMaxWidth()) {
                Column(
                    Modifier.fillMaxSize().padding(start = 8.dp, end = 8.dp)
                        .clip(RoundedCornerShape(bottomStart = 28.dp, bottomEnd = 28.dp)).background(tone.surfaceContainer)
                        .windowInsetsPadding(WindowInsets.statusBars),
                ) {
                    TopBar(
                        backend = backend,
                        canBack = settingsOpen || nav.stack.size > 1,
                        onBack = { if (settingsOpen) settingsOpen = false else nav.back() },
                        onSearch = { query ->
                            settingsOpen = false
                            nowOpen = false
                            // Offline, search among the downloads.
                            tab = if (!remoteMode && !Net.online && Downloads.any) Tab.DOWNLOADS else Tab.SEARCH
                            navs.getValue(tab).reset(if (tab == Tab.DOWNLOADS) Route.Downloads(query = query) else Route.Search(query))
                        },
                        onOpen = { item ->
                            settingsOpen = false
                            nowOpen = false
                            ctx.open(ShelfItem.from(item))
                        },
                        onSettings = { settingsOpen = true; nowOpen = false },
                    ) { Column(Modifier.fillMaxSize()) {
                        if (nav.route !is Route.Downloads) ConnectionBar(backend)
                        if (settingsOpen) {
                            SettingsView(
                                ctx, hasEngine = hasEngine,
                                onLoginHere = { Engine.load(Engine.LOGIN); engineLogin = true },
                            )
                        } else {
                            val route = nav.route
                            key(tab, nav.stack.size, route::class) {
                                // The statistics are shared with the PC and do not depend
                                // on the enabled service.
                                if (UiState.spotify && route !is Route.Stats && route !is Route.Wrapped && route !is Route.Downloads) {
                                    StateBox(tr("На ПК увімкнено Spotify"), tr("Звідси можна керувати музикою й чергою. Пошук і бібліотека Spotify – у Nota на ПК."))
                                } else when (route) {
                                    is Route.Home -> HomeView(ctx, route)
                                    is Route.Search -> SearchView(ctx, route)
                                    is Route.Library -> LibraryView(ctx, route)
                                    is Route.Stats -> StatsView(ctx, route)
                                    is Route.Wrapped -> WrappedView(ctx, route)
                                    is Route.Page -> PageView(ctx, route)
                                    is Route.Downloads -> DownloadsView(ctx, route)
                                }
                            }
                        }
                    } }
                }
            }
            Spacer(Modifier.height(barHeight))
            }
            NowLayer(nowOpen, ctx, barHeight) { nowOpen = false }
            Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().onSizeChanged { barHeight = with(density) { it.height.toDp() } }) {
                PlayerBar(backend, onDevices = { devicesOpen = true }) { nowOpen = !nowOpen }
            }
          }
            NavBar(tab) { picked ->
                nowOpen = false
                settingsOpen = false
                if (picked == tab) navs.getValue(picked).reset(picked.root) else tab = picked
            }
        }
        SongMenuSheet(ctx) { nowOpen = false; settingsOpen = false }
        if (devicesOpen) DevicesSheet(ctx, onDismiss = { devicesOpen = false }, onSwitched = { devicesOpen = false; onSwitched() })
        if (remoteMode) VolumeHint(Modifier.align(Alignment.TopCenter))
    }
}

@Composable
private fun VolumeHint(modifier: Modifier) {
    val at = UiState.volumeHintAt
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(at) {
        if (at == 0L) return@LaunchedEffect
        visible = true
        delay(1500)
        visible = false
    }
    AnimatedVisibility(
        visible,
        modifier.windowInsetsPadding(WindowInsets.statusBars).padding(top = 12.dp),
        enter = fadeIn() + slideInVertically { -it },
        exit = fadeOut() + slideOutVertically { -it },
    ) {
        Row(
            Modifier.shadow(8.dp, CircleShape).clip(CircleShape).background(tone.surfaceHigh)
                .padding(start = 14.dp, end = 18.dp, top = 10.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(if (UiState.volume == 0) Icons.Rounded.VolumeOff else Icons.Rounded.VolumeUp, null, tint = tone.primary, modifier = Modifier.size(20.dp))
            Text(tr("ПК · {volume}%", "volume" to UiState.volume), style = type(14f, 650), color = tone.onSurface)
        }
    }
}

@Composable
private fun NowLayer(visible: Boolean, ctx: Ctx, bottomInset: androidx.compose.ui.unit.Dp, onClose: () -> Unit) {
    val rise = with(LocalDensity.current) { 48.dp.roundToPx() }
    AnimatedVisibility(
        visible,
        enter = slideInVertically(springStd()) { rise } + fadeIn() + scaleIn(springStd(), initialScale = 0.98f),
        exit = slideOutVertically { rise } + fadeOut(),
    ) { NowView(ctx, bottomInset, onClose) }
}

@Composable
private fun TopBar(
    backend: Backend,
    canBack: Boolean,
    onBack: () -> Unit,
    onSearch: (String) -> Unit,
    onOpen: (JSONObject) -> Unit,
    onSettings: () -> Unit,
    content: @Composable () -> Unit,
) {
    var text by remember { mutableStateOf("") }
    var focused by remember { mutableStateOf(false) }
    var suggestions by remember { mutableStateOf<List<Suggestion>>(emptyList()) }
    var historyVersion by remember { mutableIntStateOf(0) }
    val focus = LocalFocusManager.current
    LaunchedEffect(text, focused, historyVersion) {
        val query = text.trim()
        if (!focused) { suggestions = emptyList(); return@LaunchedEffect }
        val history = SearchHistory.all()
        if (query.length < 2) { suggestions = history.take(8).map { Suggestion(it, past = true) }; return@LaunchedEffect }
        val past = history.filter { it.startsWith(query, ignoreCase = true) && !it.equals(query, ignoreCase = true) }.take(3)
        suggestions = past.map { Suggestion(it, past = true) }
        delay(220)
        val result = backend.call("suggestions", query) as? JSONObject
        val queries = result?.optJSONArray("queries").let { a -> (0 until (a?.length() ?: 0)).mapNotNull { a?.optString(it)?.ifEmpty { null } } }
        suggestions = past.map { Suggestion(it, past = true) } +
            queries.filter { s -> past.none { it.equals(s, ignoreCase = true) } }.map { Suggestion(it) } +
            objects(result?.optJSONArray("items")).map { Suggestion(it.optString("title"), item = it) }
    }
    fun run(query: String) {
        if (query.isBlank()) return
        text = query
        suggestions = emptyList()
        SearchHistory.add(query.trim())
        focus.clearFocus()
        onSearch(query.trim())
    }
    val open = suggestions.isNotEmpty()
    val bottomRadius by animateDpAsState(if (open) 0.dp else 24.dp, springFast(), label = "search")

    Row(
        Modifier.fillMaxWidth().padding(start = 8.dp, end = 12.dp, top = 12.dp, bottom = if (open) 0.dp else 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (canBack) IconBtn(Icons.Rounded.ArrowBack, tr("Назад"), onBack)
        Row(
            Modifier.weight(1f).padding(start = if (canBack) 0.dp else 8.dp).height(48.dp)
                .clip(RoundedCornerShape(24.dp, 24.dp, bottomRadius.coerceAtLeast(0.dp), bottomRadius.coerceAtLeast(0.dp)))
                .background(if (focused) tone.surfaceBright else tone.surfaceHighest)
                .padding(start = 16.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Rounded.Search, null, tint = if (focused) tone.onSurface else tone.onSurfaceVariant, modifier = Modifier.size(24.dp))
            Box(Modifier.weight(1f).padding(start = 12.dp), contentAlignment = Alignment.CenterStart) {
                if (text.isEmpty()) Text(tr("Треки, виконавці, альбоми"), style = type(16f), color = tone.onSurfaceVariant, maxLines = 1)
                BasicTextField(
                    value = text, onValueChange = { text = it }, singleLine = true,
                    textStyle = type(16f).copy(color = tone.onSurface),
                    cursorBrush = SolidColor(tone.primary),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { run(text) }),
                    modifier = Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused },
                )
            }
            if (text.isNotEmpty()) IconBtn(Icons.Rounded.Close, tr("Очистити"), { text = "" }, size = 36.dp, iconSize = 20.dp)
        }
        IconBtn(Icons.Rounded.Settings, tr("Налаштування"), onSettings)
    }
    Box(Modifier.fillMaxSize()) {
        content()
        if (open) LazyColumn(
            Modifier.padding(start = if (canBack) 52.dp else 16.dp, end = 56.dp)
                .clip(RoundedCornerShape(bottomStart = 24.dp, bottomEnd = 24.dp))
                .background(tone.surfaceBright).padding(bottom = 8.dp),
        ) {
            items(suggestions.size) { i ->
                val s = suggestions[i]
                val item = s.item
                if (item != null) {
                    val shelf = ShelfItem.from(item)
                    Row(
                        Modifier.fillMaxWidth().clickable {
                            suggestions = emptyList()
                            focus.clearFocus()
                            onOpen(item)
                        }.padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val shape = if (shelf.type == "artist") CircleShape else RoundedCornerShape(8.dp)
                        Art(shelf.cover, 120, Modifier.size(40.dp), shape)
                        Column(Modifier.weight(1f).padding(start = 12.dp)) {
                            Text(shelf.title, style = type(15f), color = tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(shelf.subtitle, style = type(13f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    return@items
                }
                Row(
                    Modifier.fillMaxWidth().clickable { run(s.label) }.padding(start = 16.dp, end = 4.dp, top = if (s.past) 4.dp else 12.dp, bottom = if (s.past) 4.dp else 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(if (s.past) Icons.Rounded.History else Icons.Rounded.Search, null, tint = tone.onSurfaceVariant, modifier = Modifier.size(20.dp))
                    Text(s.label, style = type(15f), color = tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(start = 12.dp))
                    if (s.past) IconBtn(Icons.Rounded.Close, tr("Прибрати з історії"), { SearchHistory.remove(s.label); historyVersion++ }, size = 40.dp, iconSize = 18.dp)
                }
            }
        }
    }
}

private data class Suggestion(val label: String, val past: Boolean = false, val item: JSONObject? = null)

@Composable
private fun PlayerBar(backend: Backend, onDevices: () -> Unit, onOpen: () -> Unit) {
    val track = UiState.track
    val shape = RoundedCornerShape(28.dp)
    Box(
        Modifier.padding(start = 8.dp, end = 8.dp, top = 8.dp).fillMaxWidth()
            .shadow(8.dp, shape).clip(shape).background(tone.surfaceHigh),
    ) {
        if (track != null) GlassCover(track.cover, Modifier.matchParentSize())
        Column(Modifier.fillMaxWidth()) {
            val scope = rememberCoroutineScope()
            val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
            val slide = remember { androidx.compose.animation.core.Animatable(0f) }
            val threshold = with(LocalDensity.current) { 72.dp.toPx() }
            var lift by remember { mutableFloatStateOf(0f) }
            Row(
                Modifier.fillMaxWidth().height(68.dp).padding(start = 10.dp, end = 8.dp)
                    .pointerInput(backend) {
                        detectDragGestures(
                            onDragStart = { lift = 0f },
                            onDragEnd = {
                                val x = slide.value
                                val action = when {
                                    lift < -threshold && -lift > kotlin.math.abs(x) -> "open"
                                    x <= -threshold -> "next"
                                    x >= threshold -> "previous"
                                    else -> null
                                }
                                if (action != null) haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
                                when (action) {
                                    "open" -> onOpen()
                                    "next", "previous" -> backend.control(action)
                                }
                                lift = 0f
                                scope.launch { slide.animateTo(0f, springStd()) }
                            },
                            onDragCancel = { lift = 0f; scope.launch { slide.animateTo(0f, springStd()) } },
                        ) { change, drag ->
                            change.consume()
                            lift += drag.y
                            scope.launch { slide.snapTo(slide.value + drag.x) }
                        }
                    },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier.weight(1f).graphicsLayer {
                        translationX = slide.value * 0.6f
                        alpha = 1f - (kotlin.math.abs(slide.value) / (threshold * 2.5f)).coerceIn(0f, 0.6f)
                    }.clip(RoundedCornerShape(16.dp))
                        .combinedClickable(onLongClick = { track?.let { SongMenu.show(it) } }, onClick = onOpen).padding(end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Art(track?.cover.orEmpty(), 112, Modifier.size(48.dp), RoundedCornerShape(14.dp))
                    Column(Modifier.padding(start = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(track?.title ?: tr("Нічого не грає"), style = type(16f, 700), color = tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            when {
                                UiState.ad -> tr("Реклама YouTube")
                                UiState.connecting -> tr("З'єднуюся…")
                                track != null -> track.artist
                                else -> tr("Обери трек")
                            },
                            style = type(13f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                IconBtn(
                    if (UiState.remote) Icons.Rounded.Computer else Icons.Rounded.Devices, tr("Де грати"), onDevices,
                    size = 44.dp, tint = if (UiState.remote) tone.primary else tone.onSurfaceVariant,
                )
                IconBtn(Icons.Rounded.SkipPrevious, tr("Попередній / на початок"), { backend.control("previous") }, size = 44.dp, width = 44.dp, tint = tone.onSurface)
                PlayButton(UiState.playing, { backend.control("toggle") }, pausedWidth = 56.dp, playingWidth = 48.dp, height = 44.dp, connecting = UiState.connecting)
                Spacer(Modifier.width(4.dp))
                IconBtn(Icons.Rounded.SkipNext, tr("Наступний"), { backend.control("next") }, size = 44.dp, width = 52.dp, tint = tone.onSurface)
            }
            val durationMs = UiState.durationMs
            Row(Modifier.height(48.dp).padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                BarTime { clock(UiState.displayedPositionMs()) }
                WavyProgress(
                    ratio = { if (durationMs > 0) UiState.displayedPositionMs().toFloat() / durationMs else 0f },
                    playing = UiState.playing,
                    onPreview = { UiState.previewPosition((it * durationMs).toLong()) },
                    onSeek = { if (durationMs > 0) backend.control("seek", it * durationMs / 1000.0) },
                    modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
                )
                BarTime { if (durationMs > 0) clock(durationMs) else "–:––" }
                if (track != null) MenuButton({ SongMenu.show(track) }) else Spacer(Modifier.width(16.dp))
            }
        }
    }
}

@Composable
private fun BarTime(text: () -> String) {
    Text(
        text(), style = type(11.5f, 600).copy(fontFeatureSettings = "tnum"), color = tone.onSurfaceVariant, maxLines = 1,
    )
}

@Composable
fun GlassCover(cover: String, modifier: Modifier, alpha: Float = 0.5f) {
    val context = androidx.compose.ui.platform.LocalContext.current
    Box(modifier) {
        coil.compose.AsyncImage(
            model = coil.request.ImageRequest.Builder(context).data(sized(cover, 60)).size(16).build(),
            contentDescription = null,
            contentScale = androidx.compose.ui.layout.ContentScale.Crop,
            modifier = Modifier.fillMaxSize().graphicsLayer { this.alpha = alpha; scaleX = 1.3f; scaleY = 1.3f }
                .then(if (android.os.Build.VERSION.SDK_INT >= 31) Modifier.blur(24.dp) else Modifier),
        )
        Box(Modifier.fillMaxSize().background(tone.surfaceHigh.copy(alpha = 0.55f)))
    }
}

@Composable
private fun NavBar(tab: Tab, onPick: (Tab) -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(top = 8.dp).background(tone.surfaceContainer)
            .windowInsetsPadding(WindowInsets.navigationBars).padding(top = 12.dp, bottom = 16.dp),
    ) {
        Tab.values().forEach { t ->
            val active = t == tab
            val source = remember { MutableInteractionSource() }
            Column(
                Modifier.weight(1f).clickable(source, indication = null) { onPick(t) },
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                val width by animateDpAsState(if (active) 56.dp else 32.dp, springStd(), label = "pill")
                Box(
                    Modifier.size(width, 32.dp).clip(CircleShape)
                        .background(if (active) tone.secondaryContainer else Color.Transparent)
                        .clickable(source, LocalIndication.current) { onPick(t) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        if (active) t.activeIcon else t.icon, t.label,
                        tint = if (active) tone.onSecondaryContainer else tone.onSurfaceVariant,
                        modifier = Modifier.size(24.dp),
                    )
                }
                Text(t.label, style = type(12f, 650), color = if (active) tone.onSurface else tone.onSurfaceVariant, maxLines = 1)
            }
        }
    }
}

@Composable
private fun EngineLoginBar(onDone: () -> Unit) {
    Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.navigationBars)) {
        Row(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().background(tone.surfaceHigh).padding(12.dp),
            horizontalArrangement = Arrangement.Center,
        ) { PillButton(tr("Готово – назад до Nota"), onDone, height = 48.dp) }
    }
}

@Composable
private fun CrashScreen(trace: String, onClear: () -> Unit) {
    NotaTheme {
        Column(
            Modifier.fillMaxSize().background(tone.surface).windowInsetsPadding(WindowInsets.systemBars).padding(16.dp),
        ) {
            Text(tr("Nota Mobile впала"), style = type(22f, 750, 110f), color = tone.onSurface)
            Text(tr("Зроби скриншот для звіту про помилку, потім «Очистити»."), style = type(14f), color = tone.onSurfaceVariant, modifier = Modifier.padding(vertical = 8.dp))
            PillButton(tr("Очистити й спробувати ще"), onClear, height = 48.dp)
            LazyColumn(Modifier.fillMaxSize().padding(top = 12.dp)) { item { Text(trace, style = type(11f), color = tone.onSurface) } }
        }
    }
}

