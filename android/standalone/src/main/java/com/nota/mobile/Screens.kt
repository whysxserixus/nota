package com.nota.mobile

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import kotlin.coroutines.resume

data class ShelfItem(val type: String, val id: String, val title: String, val subtitle: String, val cover: String, val raw: JSONObject) {
    companion object {
        fun from(json: JSONObject): ShelfItem {
            val type = json.optString("type").ifEmpty { "track" }
            val track = type == "track"
            val subtitle = json.optString("subtitle").ifEmpty {
                if (track) listOf(tr("Пісня"), json.optString("artist"), json.optString("plays")).filter { it.isNotEmpty() }.joinToString(" • ") else ""
            }
            val id = if (track) json.optString("videoId") else json.optString("browseId")
            return ShelfItem(type, id, json.optString("title"), subtitle, json.optString("cover"), json)
        }

        fun list(array: JSONArray?): List<ShelfItem> = objects(array).map(::from).filter { it.id.isNotEmpty() && it.title.isNotEmpty() }
    }
}

fun objects(array: JSONArray?): List<JSONObject> = (0 until (array?.length() ?: 0)).mapNotNull { array?.optJSONObject(it) }

sealed interface Block
data class ShelfBlock(val title: String, val items: List<ShelfItem>) : Block
data class TracksBlock(val title: String, val tracks: List<TrackUi>, val numbered: Boolean = false, val extras: List<String?> = emptyList(), val radio: Boolean = false) : Block
data class PicksBlock(val tracks: List<JSONObject>) : Block

fun blockOf(section: JSONObject, numbered: Boolean = false, radio: Boolean = false): Block? {
    val items = objects(section.optJSONArray("items"))
    if (items.isEmpty()) return null
    val tracks = items.filter { it.optString("type").ifEmpty { "track" } == "track" }
    val title = section.optString("title")
    if (tracks.isNotEmpty() && tracks.size >= items.size / 2.0 && tracks.any { it.optDouble("duration", 0.0) > 0 || it.optJSONObject("album") != null }) {
        return TracksBlock(title, TrackUi.list(JSONArray(tracks)), numbered, radio = radio)
    }
    val cards = ShelfItem.list(JSONArray(items))
    return if (cards.isEmpty()) null else ShelfBlock(title, cards)
}

suspend fun Backend.recentTracks(limit: Int): List<JSONObject> = withTimeoutOrNull(15_000) {
    suspendCancellableCoroutine { cont -> recent(limit) { if (cont.isActive) cont.resume(objects(it)) } }
} ?: emptyList()

suspend fun Backend.statsFor(days: Int): JSONObject = withTimeoutOrNull(15_000) {
    val offset = java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / -60000
    suspendCancellableCoroutine { cont -> stats(days, offset) { if (cont.isActive) cont.resume(it) } }
} ?: error(tr("Немає відповіді"))

suspend fun Backend.page(id: String, kind: String): JSONObject {
    val page = if (kind == "playlist") need("page", id, JSONObject().put("all", true)) else need("page", id)
    if (this is LocalBackend) Store.write("page-$id", page)
    return page
}

/** The saved copy belongs to YouTube Music on this phone: it does not suit the PC remote. */
private fun Backend.saved(name: String): JSONObject? = if (this is LocalBackend) Store.read(name) else null

sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data class Ready<T>(val value: T) : Load<T>
    data class Failed(val message: String) : Load<Nothing>
}

@Composable
fun <T> load(key: Any, block: suspend () -> T): Load<T> {
    var state by remember(key) { mutableStateOf<Load<T>>(Load.Loading) }
    LaunchedEffect(key) {
        state = Load.Loading
        state = try {
            Load.Ready(block())
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Load.Failed(e.message ?: tr("Не вдалося завантажити"))
        }
    }
    return state
}

sealed interface Route {
    data class Home(val mood: String = "", val nonce: Int = 0) : Route
    data class Search(val query: String = "") : Route
    data class Library(val tab: String = "playlists") : Route
    data class Stats(val days: Int = 30) : Route
    data class Wrapped(val period: String = "month") : Route
    data class Page(val id: String, val kind: String) : Route
    data class Downloads(val group: String = "", val query: String = "") : Route
}

class Nav(root: Route) {
    val stack: SnapshotStateList<Route> = mutableStateListOf(root)
    val route: Route get() = stack.last()
    fun go(route: Route) { stack.add(route) }
    fun replace(route: Route) { stack[stack.lastIndex] = route }
    fun reset(route: Route) { stack.clear(); stack.add(route) }
    fun back(): Boolean {
        if (stack.size <= 1) return false
        stack.removeAt(stack.lastIndex)
        return true
    }
}

class Ctx(
    val backend: Backend,
    val nav: Nav,
    val remoteMode: Boolean,
    val openDevices: () -> Unit,
    val openSettings: () -> Unit,
)

val uiScope = MainScope()

fun playRadio(backend: Backend, track: JSONObject) {
    val id = track.optString("videoId")
    if (UiState.track?.videoId == id) {
        backend.queueClear()
        if (!UiState.playing && !UiState.connecting) backend.control("toggle")
    } else backend.play(listOf(track), 0)
    uiScope.launch {
        val data = backend.patient("radio", id) ?: return@launch
        val similar = withoutRecent(objects(data.optJSONArray("tracks")).filter { it.optString("videoId") != id })
        if (similar.isNotEmpty() && UiState.track?.videoId == id) backend.queueAdd(similar, false)
    }
}

internal fun tracksOf(data: JSONObject): List<JSONObject> =
    objects(data.optJSONArray("sections")).flatMap { objects(it.optJSONArray("items")) }
        .filter { it.optString("type").ifEmpty { "track" } == "track" && !it.optBoolean("unavailable") }

fun playCollection(backend: Backend, item: ShelfItem, shuffle: Boolean = false) {
    uiScope.launch {
        // The first page plays at once, without waiting for all continuations: a big
        // mix/playlist with all=true pulled dozens of requests through the engine (up to a
        // minute before the start). A saved page plays even before the engine is ready.
        val saved = withContext(Dispatchers.IO) { backend.saved("page-${item.id}") }
        var tracks = tracksOf(saved ?: backend.patient("page", item.id) ?: return@launch)
        if (tracks.isEmpty()) return@launch
        if (shuffle) tracks = tracks.shuffled()
        backend.play(tracks, 0)
        // The rest of the playlist is loaded in the background and added to the queue (without
        // shuffling – the order is kept).
        if (item.type == "playlist" && !shuffle && saved == null) {
            uiScope.launch {
                val full = runCatching { backend.page(item.id, item.type) }.getOrNull() ?: return@launch
                val rest = tracksOf(full).drop(tracks.size)
                if (rest.isNotEmpty()) backend.queueAdd(rest, false)
            }
        }
    }
}

fun Ctx.open(item: ShelfItem) {
    if (item.type == "track") playRadio(backend, item.raw) else nav.go(Route.Page(item.id, item.type))
}

fun Ctx.playItem(item: ShelfItem) {
    if (item.type == "track") playRadio(backend, item.raw) else playCollection(backend, item)
}

fun LazyListScope.trackItems(ctx: Ctx, tracks: List<TrackUi>, currentId: String?, numbered: Boolean = false, extras: List<String?> = emptyList(), keyPrefix: String, radio: Boolean = false) {
    itemsIndexed(tracks, key = { i, t -> "$keyPrefix:$i:${t.videoId}" }) { i, t ->
        Box(Modifier.padding(horizontal = 16.dp, vertical = 1.dp)) {
            TrackRow(
                t, first = i == 0, last = i == tracks.lastIndex, current = t.videoId == currentId,
                onPlay = { if (radio) playRadio(ctx.backend, t.raw) else ctx.backend.play(tracks.map { it.raw }, i) },
                extra = extras.getOrNull(i), number = if (numbered) i + 1 else null,
            )
        }
    }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
fun LazyListScope.blockItems(ctx: Ctx, block: Block, index: Int, currentId: String?) {
    when (block) {
        is ShelfBlock -> {
            item(key = "h$index") { SectionHead(block.title) }
            item(key = "s$index") {
                Shelf(block.items, currentId, onOpen = { ctx.open(it) }, onPlay = { ctx.playItem(it) })
                Spacer(Modifier.height(24.dp))
            }
        }
        is TracksBlock -> {
            if (block.title.isNotEmpty()) item(key = "h$index") { SectionHead(block.title) }
            trackItems(ctx, block.tracks, currentId, block.numbered, block.extras, "t$index", block.radio)
            item(key = "e$index") { Spacer(Modifier.height(40.dp)) }
        }
        is PicksBlock -> {
            item(key = "h$index") {
                Row(Modifier.fillMaxWidth().padding(end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) { SectionHead(tr("Швидкий вибір")) }
                    Box(Modifier.padding(bottom = 16.dp)) {
                        PillButton(tr("Перемішати"), { ctx.backend.play(block.tracks.shuffled(), 0) }, icon = Icons.Rounded.Shuffle, primary = false, height = 36.dp)
                    }
                }
            }
            item(key = "p$index") {
                val columns = block.tracks.chunked(3)
                val state = androidx.compose.foundation.lazy.rememberLazyListState()
                androidx.compose.foundation.lazy.LazyRow(
                    state = state,
                    flingBehavior = androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior(state),
                    contentPadding = PaddingValues(start = 10.dp, end = 10.dp, bottom = 24.dp),
                ) {
                    items(columns.size) { c ->
                        Column(Modifier.fillParentMaxWidth(0.88f)) {
                            columns[c].forEach { t ->
                                val current = t.optString("videoId") == currentId
                                Row(
                                    Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                                        .combinedClickable(onLongClick = { SongMenu.show(ShelfItem.from(t)) }) { playRadio(ctx.backend, t) }.padding(start = 6.dp, top = 6.dp, bottom = 6.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Art(t.optString("cover"), 120, Modifier.size(52.dp), RoundedCornerShape(8.dp))
                                    Column(Modifier.weight(1f).padding(start = 12.dp)) {
                                        Text(t.optString("title"), style = type(15f, 600), color = if (current) tone.primary else tone.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        Text(t.optString("artist"), style = type(13f), color = tone.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    }
                                    MenuButton({ SongMenu.show(ShelfItem.from(t)) })
                                }
                            }
                        }
                    }
                }
            }
        }
        is MixBlock -> {
            item(key = "h$index") { SectionHead(tr("Твої мікси")) }
            item(key = "m$index") {
                MixShelf(ctx, block)
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

fun LazyListScope.stateItems(state: Load<*>, retry: () -> Unit) {
    when (state) {
        Load.Loading -> item { LoadingBox() }
        is Load.Failed -> item {
            StateBox(tr("Не вдалося завантажити"), state.message) { PillButton(tr("Спробувати ще раз"), retry, primary = false) }
        }
        is Load.Ready<*> -> Unit
    }
}

private val viewPadding = PaddingValues(top = 4.dp, bottom = 32.dp)

data class HomeData(val moods: List<Pair<String, String>>, val blocks: List<Block>)

private suspend fun personalRadios(backend: Backend): List<Pair<JSONObject, List<JSONObject>>> = coroutineScope {
    val seeds = backend.recentTracks(50).shuffled().take(3)
    seeds.map { seed ->
        async {
            val id = seed.optString("videoId")
            val data = backend.obj("radio", id) ?: return@async null
            val tracks = objects(data.optJSONArray("tracks")).filter { it.optString("videoId") != id && !it.optBoolean("unavailable") }.shuffled()
            if (tracks.size < 4) null else seed to tracks
        }
    }.awaitAll().filterNotNull()
}

private suspend fun loadHome(backend: Backend, mood: String): HomeData = coroutineScope {
    val home = async { backend.need("home", mood) }
    val fresh = async { if (mood.isEmpty()) backend.obj("releases") else null }
    val radios = async { if (mood.isEmpty()) runCatching { personalRadios(backend) }.getOrDefault(emptyList()) else emptyList() }
    val data = home.await()
    var sections = objects(data.optJSONArray("sections"))
    // Extras do not hold up Home: whatever is late is left out this time.
    val personal = withTimeoutOrNull(8_000) { radios.await() } ?: emptyList()
    radios.cancel()
    var picks: PicksBlock? = null
    if (mood.isEmpty()) {
        val isTrack = { it: JSONObject -> it.optString("type").ifEmpty { "track" } == "track" }
        val at = sections.indexOfFirst { s -> objects(s.optJSONArray("items")).let { items -> items.count(isTrack) >= items.size / 2.0 } }
        val site = if (at >= 0) objects(sections[at].optJSONArray("items")).filter(isTrack) else emptyList()
        if (at >= 0) sections = sections.filterIndexed { i, _ -> i != at }
        val pool = (site + personal.flatMap { it.second.take(15) }).filter { !it.optBoolean("unavailable") }.distinctBy { it.optString("videoId") }
        val tracks = withoutRecent(pool).shuffled().take(27)
        if (tracks.size >= 6) picks = PicksBlock(tracks)
    }
    sections = sections.map { s ->
        val items = objects(s.optJSONArray("items"))
        if (items.none { it.optString("type").ifEmpty { "track" } == "track" }) JSONObject(s.toString()).put("items", JSONArray(items.shuffled())) else s
    }
    sections = sections.take(2) + sections.drop(2).shuffled()
    val blocks = sections.mapNotNull { blockOf(it, radio = true) }.toMutableList()
    val extra = personal.take(2).map { (seed, tracks) -> ShelfBlock(tr("Бо ти слухав «{title}»", "title" to seed.optString("title")), ShelfItem.list(JSONArray(tracks.take(12)))) }.toMutableList<Block>()
    val releases = withTimeoutOrNull(8_000) { fresh.await() }
    fresh.cancel()
    releases?.let { r ->
        ShelfItem.list(r.optJSONArray("albums")).takeIf { it.isNotEmpty() }?.let { extra.add(ShelfBlock(tr("Нові релізи"), it)) }
    }
    blocks.addAll(minOf(1, blocks.size), extra)
    picks?.let { blocks.add(0, it) }
    val moods = listOf("" to tr("Для тебе")) + objects(data.optJSONArray("moods")).map { it.optString("params") to it.optString("title") }.filter { it.second.isNotEmpty() }
    if (backend is LocalBackend && blocks.isNotEmpty()) {
        val pairs = moods.map { (params, title) -> JSONObject().put("params", params).put("title", title) }
        Store.write("home-$mood", JSONObject().put("moods", JSONArray(pairs)).put("blocks", Blocks.save(blocks)))
    }
    HomeData(moods, blocks)
}

private fun savedHome(backend: Backend, mood: String): HomeData? {
    val data = backend.saved("home-$mood") ?: return null
    val blocks = Blocks.load(data.optJSONArray("blocks"))
    return if (blocks.isEmpty()) null else HomeData(objects(data.optJSONArray("moods")).map { it.optString("params") to it.optString("title") }, blocks)
}

/** While Home is very recent, a restart or switching tabs does not reshuffle it. */
private const val HOME_FRESH_MS = 10 * 60_000L

@Composable
fun HomeView(ctx: Ctx, route: Route.Home) {
    val state = fetch(
        ctx.backend, route to I18n.lang, { savedHome(ctx.backend, route.mood) },
        fresh = { route.nonce == 0 && Store.age("home-${route.mood}") < HOME_FRESH_MS },
    ) { loadHome(ctx.backend, route.mood) }
    // Mixes and recent tracks are put together by the phone itself – they are always there,
    // whatever happens to YouTube Music.
    val mixes by produceState<MixBlock?>(null, route.nonce, I18n.lang) { value = withContext(Dispatchers.IO) { mixBlock() } }
    val recent by produceState(emptyList<ShelfItem>(), ctx.backend, UiState.track == null) {
        value = ctx.backend.recentTracks(20).map { ShelfItem.from(it) }.filter { it.id.isNotEmpty() }
    }
    var moods by remember { mutableStateOf(listOf("" to tr("Для тебе"))) }
    state.value?.let { moods = it.moods }
    var fans by remember(route) { mutableStateOf<List<ShelfItem>>(emptyList()) }
    val context = androidx.compose.ui.platform.LocalContext.current
    LaunchedEffect(route, ctx.backend.link) {
        if (route.mood.isEmpty() && ctx.backend.link == EngineStatus.Ready) fans = runCatching { ShelfItem.list(JSONArray(FanReleases.load(context, ctx.backend))) }.getOrDefault(emptyList())
    }
    val currentId = UiState.track?.videoId
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item(key = "head") {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(tr("Головна"), style = type(32f, 800, 115f, -0.8f, 1.1f), color = tone.onSurface, modifier = Modifier.weight(1f))
                PillButton(tr("Оновити"), { ctx.nav.replace(route.copy(nonce = route.nonce + 1)) }, icon = Icons.Rounded.Refresh, primary = false, height = 40.dp)
            }
        }
        if (!ctx.remoteMode && !Resume.begun && UiState.track != null) item(key = "continue") { ContinueCard(ctx.backend) }
        item(key = "moods") { ChipRow(moods, route.mood, { ctx.nav.replace(Route.Home(it)) }, Modifier.padding(top = 10.dp, bottom = 28.dp)) }
        val loaded = state.value?.blocks
        val blocks = loaded.orEmpty().toMutableList()
        if (route.mood.isEmpty()) blocks.addAll(blocks.takeWhile { it is PicksBlock }.size, listOfNotNull(
            mixes,
            recent.takeIf { it.isNotEmpty() }?.let { ShelfBlock(tr("Нещодавно слухали"), it) },
            fans.takeIf { it.isNotEmpty() }?.let { ShelfBlock(tr("Нове від твоїх виконавців"), it) },
        ))
        blocks.forEachIndexed { i, block -> blockItems(ctx, block, i, currentId) }
        fetchItems(ctx.backend, state) { ctx.nav.replace(route.copy(nonce = route.nonce + 1)) }
        if (loaded?.isEmpty() == true) item { StateBox(tr("Порожньо"), tr("YouTube Music не повернув рекомендацій.")) }
    }
}

@Composable
fun SearchView(ctx: Ctx, route: Route.Search) {
    val query = route.query.trim()
    if (query.isEmpty()) {
        StateBox(tr("Пошук"), tr("Введи назву треку, виконавця чи альбому вгорі."), Modifier.fillMaxSize())
        return
    }
    var nonce by remember { mutableIntStateOf(0) }
    val state = fetch(ctx.backend, Triple(query, nonce, I18n.lang)) { ctx.backend.need("search", query) }
    val currentId = UiState.track?.videoId
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item { H1("«$query»") }
        fetchItems(ctx.backend, state) { nonce++ }
        state.value?.let { data ->
            val tracks = TrackUi.list(data.optJSONArray("tracks")).take(30)
            val blocks = buildList<Block> {
                if (tracks.isNotEmpty()) add(TracksBlock(tr("Треки"), tracks, radio = true))
                ShelfItem.list(data.optJSONArray("artists")).takeIf { it.isNotEmpty() }?.let { add(ShelfBlock(tr("Виконавці"), it)) }
                ShelfItem.list(data.optJSONArray("albums")).takeIf { it.isNotEmpty() }?.let { add(ShelfBlock(tr("Альбоми"), it)) }
                ShelfItem.list(data.optJSONArray("playlists")).takeIf { it.isNotEmpty() }?.let { add(ShelfBlock(tr("Плейлисти"), it)) }
            }
            if (blocks.isEmpty()) item { StateBox(tr("Нічого не знайшлося"), tr("Спробуй інший запит.")) }
            blocks.forEachIndexed { i, block -> blockItems(ctx, block, i, currentId) }
        }
    }
}

private val LIBRARY_TABS get() = listOf(
    "playlists" to tr("Плейлисти"), "songs" to tr("Улюблені пісні"), "albums" to tr("Альбоми"),
    "artists" to tr("Виконавці"), "subscriptions" to tr("Підписки"), "history" to tr("Історія"),
)
private fun libraryEmpty(tab: String): String? = when (tab) {
    "playlists" -> tr("Створи або збережи плейлист у YouTube Music.")
    "albums" -> tr("Збережи альбом у бібліотеку в YouTube Music.")
    "artists" -> tr("Тут з'являться виконавці треків з твоєї бібліотеки.")
    "subscriptions" -> tr("Підпишись на виконавця в YouTube Music.")
    else -> null
}

private sealed interface LibraryData
private data class LibrarySongs(val tracks: List<TrackUi>) : LibraryData
private data class LibraryHistory(val days: List<TracksBlock>) : LibraryData
private data class LibraryCards(val items: List<ShelfItem>) : LibraryData

private fun librarySongs(data: JSONObject) = LibrarySongs(objects(data.optJSONArray("sections")).flatMap { TrackUi.list(it.optJSONArray("items")) })

private fun libraryHistory(data: JSONObject) = LibraryHistory(objects(data.optJSONArray("sections")).mapNotNull { s ->
    TrackUi.list(s.optJSONArray("items")).takeIf { it.isNotEmpty() }?.let { TracksBlock(s.optString("title"), it) }
})

private fun libraryCards(data: JSONObject, tab: String): LibraryCards {
    val wanted = mapOf("playlists" to "playlist", "albums" to "album", "artists" to "artist", "subscriptions" to "artist")[tab]
    val items = objects(data.optJSONArray("sections")).flatMap { ShelfItem.list(it.optJSONArray("items")) }.filter { it.type == wanted }
    if (tab != "playlists") return LibraryCards(items)
    val likedCover = items.firstOrNull { it.id == "VLLM" }?.cover.orEmpty()
    val liked = ShelfItem("playlist", "VLLM", tr("Улюблені треки"), tr("Автоплейлист"), likedCover, JSONObject().put("type", "playlist").put("browseId", "VLLM"))
    return LibraryCards(listOf(liked) + items.filter { it.id != "VLLM" })
}

private fun savedLibrary(backend: Backend, tab: String): LibraryData? = when (tab) {
    "songs" -> backend.saved("page-VLLM")?.let(::librarySongs)
    "history" -> backend.saved("library-history")?.let(::libraryHistory)
    else -> backend.saved("library-$tab")?.let { libraryCards(it, tab) }
}

@Composable
fun LibraryView(ctx: Ctx, route: Route.Library) {
    val tab = route.tab
    var nonce by remember { mutableIntStateOf(0) }
    val currentId = UiState.track?.videoId
    // Only a ready engine knows whether the user is signed in; until then show the saved
    // library.
    if (!UiState.loggedIn && ctx.backend.link == EngineStatus.Ready && (ctx.remoteMode || UiState.ready)) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
            item { H1(tr("Бібліотека")) }
            item {
                StateBox(tr("Потрібен вхід у Google"), tr("Тут будуть твої плейлисти, улюблені пісні, альбоми, виконавці й історія з YouTube Music.")) {
                    PillButton(tr("Увійти"), ctx.openSettings)
                }
            }
        }
        return
    }
    val state = fetch(ctx.backend, Triple(tab, nonce, I18n.lang), { savedLibrary(ctx.backend, tab) }) {
        when (tab) {
            "songs" -> {
                val data = ctx.backend.page("VLLM", "playlist")
                librarySongs(data)
            }
            "history" -> {
                val data = ctx.backend.need("library", tab)
                if (ctx.backend is LocalBackend) Store.write("library-$tab", data)
                libraryHistory(data)
            }
            else -> {
                val data = ctx.backend.need("library", tab)
                if (ctx.backend is LocalBackend) Store.write("library-$tab", data)
                libraryCards(data, tab)
            }
        }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item(key = "h1") { H1(tr("Бібліотека")) }
        item(key = "tabs") { ChipRow(LIBRARY_TABS, tab, { ctx.nav.replace(Route.Library(it)) }, Modifier.padding(top = 0.dp, bottom = 28.dp)) }
        fetchItems(ctx.backend, state) { nonce++ }
        when (val data = state.value) {
            null -> Unit
            is LibrarySongs -> {
                if (data.tracks.isEmpty()) item { StateBox(tr("Тут порожньо"), tr("Лайкни трек – і він з'явиться тут.")) }
                else {
                    item(key = "actions") {
                        Row(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 24.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            PillButton(tr("Слухати"), { ctx.backend.play(data.tracks.map { it.raw }, 0) }, icon = Icons.Rounded.PlayArrow, height = 48.dp)
                            PillButton(tr("Перемішати"), { ctx.backend.play(data.tracks.shuffled().map { it.raw }, 0) }, icon = Icons.Rounded.Shuffle, primary = false, height = 48.dp)
                        }
                        DownloadRow(ctx, data.tracks.map { it.raw }, Downloads.Group("VLLM", "playlist", tr("Улюблені треки"), data.tracks.first().cover, data.tracks.map { it.videoId }), Modifier.padding(start = 16.dp, end = 16.dp, bottom = 20.dp))
                        Text(
                            "${data.tracks.size} ${plural(data.tracks.size, "трек", "треки", "треків")}",
                            style = type(14f), color = tone.onSurfaceVariant, modifier = Modifier.padding(start = 24.dp, bottom = 12.dp),
                        )
                    }
                    trackItems(ctx, data.tracks, currentId, keyPrefix = "songs")
                }
            }
            is LibraryHistory -> {
                if (data.days.isEmpty()) item { StateBox(tr("Історія порожня"), tr("Тут з'являться треки, які ти слухав у YouTube Music.")) }
                data.days.forEachIndexed { i, day -> blockItems(ctx, day, i, currentId) }
            }
            is LibraryCards -> {
                if (data.items.isEmpty()) item { StateBox(tr("Тут порожньо"), libraryEmpty(tab)) }
                else item(key = "grid") {
                    BoxWithConstraints {
                        val columns = maxOf(2, ((maxWidth - 32.dp + 16.dp) / 156.dp).toInt())
                        CardGrid(data.items, columns, currentId) { ctx.open(it) }
                    }
                }
            }
        }
    }
}

private val STAT_PERIODS get() = listOf(7 to tr("7 днів"), 30 to tr("30 днів"), 365 to tr("Рік"), 0 to tr("Весь час"))

@Composable
fun StatsView(ctx: Ctx, route: Route.Stats) {
    var nonce by remember { mutableIntStateOf(0) }
    val state = load(route.days to nonce) { ctx.backend.statsFor(route.days) }
    val currentId = UiState.track?.videoId
    val where = if (ctx.remoteMode) tr("Статистика зберігається лише на ПК.") else tr("Статистика зберігається лише на цьому телефоні.")
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item(key = "h1") { H1(tr("Статистика")) }
        item(key = "wrapped") {
            Row(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PillButton(tr("Підсумок місяця"), { ctx.nav.go(Route.Wrapped("month")) }, icon = Icons.Rounded.AutoAwesome, height = 48.dp)
                PillButton(tr("Року"), { ctx.nav.go(Route.Wrapped("year")) }, primary = false, height = 48.dp)
            }
        }
        item(key = "periods") { ChipRow(STAT_PERIODS, route.days, { ctx.nav.replace(Route.Stats(it)) }, Modifier.padding(bottom = 28.dp)) }
        stateItems(state) { nonce++ }
        if (state is Load.Ready) {
            val d = state.value
            if (d.optInt("plays") == 0) {
                item { StateBox(tr("Ще нічого не пораховано"), tr("Трек зараховується, коли пограв 30 секунд або половину.") + " " + where) }
                return@LazyColumn
            }
            item(key = "big") {
                Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 40.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    val minutes = d.optInt("minutes")
                    val plays = d.optInt("plays")
                    val tracks = d.optInt("tracks")
                    val artists = d.optInt("artists")
                    BigStat(0, exact(minutes), plural(minutes, "хвилина музики", "хвилини музики", "хвилин музики"))
                    BigStat(1, exact(plays), plural(plays, "прослуховування", "прослуховування", "прослуховувань"))
                    BigStat(2, exact(tracks), plural(tracks, "різний трек", "різні треки", "різних треків"))
                    BigStat(3, exact(artists), plural(artists, "виконавець", "виконавці", "виконавців"))
                }
            }
            val topArtists = objects(d.optJSONArray("topArtists"))
            if (topArtists.isNotEmpty()) {
                item(key = "ah") { SectionHead(tr("Топ виконавців")) }
                item(key = "as") {
                    androidx.compose.foundation.lazy.LazyRow(contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 16.dp)) {
                        itemsIndexed(topArtists) { i, a ->
                            val plays = a.optInt("plays")
                            val item = ShelfItem(
                                "artist", a.optString("id"), a.optString("name"),
                                "$plays ${plural(plays, "прослуховування", "прослуховування", "прослуховувань")} · ${tr("{n} хв", "n" to exact(a.optInt("minutes")))}",
                                a.optString("cover"), a,
                            )
                            MediaCard(item, false, { if (item.id.isNotEmpty()) ctx.nav.go(Route.Page(item.id, "artist")) }, Modifier.width(164.dp), rank = i + 1)
                        }
                    }
                    Spacer(Modifier.height(24.dp))
                }
            }
            val top = objects(d.optJSONArray("topTracks"))
            if (top.isNotEmpty()) {
                item(key = "th") { SectionHead(tr("Топ треків")) }
                val tracks = top.map { TrackUi.from(it.optJSONObject("track") ?: JSONObject()) }
                val extras = top.map { val n = it.optInt("plays"); "$n ${plural(n, "раз", "рази", "разів")}" }
                trackItems(ctx, tracks, currentId, numbered = true, extras = extras, keyPrefix = "top")
                item(key = "te") { Spacer(Modifier.height(40.dp)) }
            }
            item(key = "hh") { SectionHead(tr("Коли ти слухаєш")) }
            item(key = "hours") { HoursChart(d.optJSONArray("byHour")) }
            if (!d.isNull("since")) item(key = "note") {
                val since = java.text.SimpleDateFormat("d MMMM yyyy", I18n.locale).format(java.util.Date(d.optLong("since") * 1000))
                Text(
                    tr("Рахуємо з {date}.", "date" to since) + " " + where,
                    style = type(13f), color = tone.outline, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 24.dp),
                )
            }
        }
    }
}

@Composable
private fun BigStat(index: Int, value: String, label: String) {
    val shape = when (index) {
        0 -> RoundedCornerShape(topStart = 48.dp, topEnd = 16.dp, bottomEnd = 48.dp, bottomStart = 16.dp)
        2 -> CircleShape
        else -> RoundedCornerShape(28.dp)
    }
    val (bg, fg) = when (index) {
        0 -> tone.primaryContainer to tone.onPrimaryContainer
        1 -> tone.secondaryContainer to tone.onSecondaryContainer
        2 -> tone.tertiaryContainer to tone.onTertiaryContainer
        else -> tone.surfaceHigh to tone.onSurface
    }
    val center = index == 2
    Column(
        Modifier.fillMaxWidth().heightIn(min = 156.dp).clip(shape).background(bg).padding(horizontal = 24.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.Bottom,
        horizontalAlignment = if (center) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Text(value, style = type(52f, 850, 120f, -1f, 1f), color = fg)
        Text(label, style = type(14f, 600), color = fg, textAlign = if (center) TextAlign.Center else TextAlign.Start, modifier = Modifier.padding(top = 8.dp).alpha(0.85f))
    }
}

@Composable
private fun HoursChart(byHour: JSONArray?) {
    val values = (0 until 24).map { byHour?.optInt(it) ?: 0 }
    val max = maxOf(values.maxOrNull() ?: 0, 1)
    val peak = values.indexOf(values.maxOrNull() ?: 0)
    Column(Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(tone.surfaceLow).padding(24.dp)) {
        Text(tr("Найбільше – о {h}:00", "h" to peak), style = type(14f, 600), color = tone.onSurfaceVariant, modifier = Modifier.padding(bottom = 16.dp))
        Row(Modifier.fillMaxWidth().height(180.dp), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.Bottom) {
            values.forEachIndexed { hour, minutes ->
                Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.Bottom, horizontalAlignment = Alignment.CenterHorizontally) {
                    val height = maxOf(6f, minutes.toFloat() / max * 180f - 22f)
                    Box(Modifier.fillMaxWidth().height(height.dp).clip(CircleShape).background(if (hour == peak) tone.primary else tone.secondaryContainer))
                    Spacer(Modifier.height(6.dp))
                    Box(Modifier.height(16.dp), contentAlignment = Alignment.Center) {
                        if (hour % 6 == 0) Text("$hour", style = type(11f, lineHeight = 1f), color = tone.onSurfaceVariant, maxLines = 1, softWrap = false)
                    }
                }
            }
        }
    }
}

private val WRAPPED_PERIODS get() = listOf("month" to tr("Цей місяць"), "year" to tr("Цей рік"))

private data class Bounds(val from: Long, val to: Long, val label: String, val period: String)

fun comparison(change: Int, period: String): String {
    val n = "${if (change > 0) "+" else "−"}${kotlin.math.abs(change)}"
    return if (period == "year") {
        if (change == 0) tr("стільки ж, як минулим роком") else tr("{n} % порівняно з минулим роком", "n" to n)
    } else {
        if (change == 0) tr("стільки ж, як минулим місяцем") else tr("{n} % порівняно з минулим місяцем", "n" to n)
    }
}

private fun wrappedBounds(period: String): Bounds {
    val c = java.util.Calendar.getInstance()
    val year = c.get(java.util.Calendar.YEAR)
    val month = c.get(java.util.Calendar.MONTH)
    c.clear()
    return if (period == "year") {
        c.set(year, 0, 1)
        val from = c.timeInMillis / 1000
        c.set(year + 1, 0, 1)
        Bounds(from, c.timeInMillis / 1000, tr("{year} рік", "year" to year), "year")
    } else {
        c.set(year, month, 1)
        val from = c.timeInMillis / 1000
        c.add(java.util.Calendar.MONTH, 1)
        val label = java.text.SimpleDateFormat("LLLL yyyy", I18n.locale).format(java.util.Date(from * 1000)).replaceFirstChar { it.titlecase(I18n.locale) }
        Bounds(from, c.timeInMillis / 1000, label, "month")
    }
}

private fun persona(byHour: JSONArray?): Pair<String, String> {
    val values = (0 until 24).map { byHour?.optInt(it) ?: 0 }
    val peak = values.indexOf(values.maxOrNull() ?: 0)
    val at = tr("Найбільше музики – о {h}:00.", "h" to peak)
    return when (peak) {
        in 5..10 -> tr("Ранкова пташка") to "$at ${tr("День починається з музики.")}"
        in 11..16 -> tr("Денний слухач") to "$at ${tr("Музика – фон для справ і дороги.")}"
        in 17..22 -> tr("Вечірній слухач") to "$at ${tr("Музика – щоб видихнути після дня.")}"
        else -> tr("Нічна сова") to "$at ${tr("Найкраща музика – коли всі сплять.")}"
    }
}

suspend fun Backend.wrappedFor(from: Long, to: Long): JSONObject = withTimeoutOrNull(15_000) {
    val offset = java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / -60000
    suspendCancellableCoroutine { cont -> wrapped(from, to, offset) { if (cont.isActive) cont.resume(it) } }
} ?: error(tr("Немає відповіді"))

@Composable
fun WrappedView(ctx: Ctx, route: Route.Wrapped) {
    val bounds = remember(route.period, I18n.lang) { wrappedBounds(route.period) }
    var nonce by remember { mutableIntStateOf(0) }
    val state = load(route to nonce) { ctx.backend.wrappedFor(bounds.from, bounds.to) }
    val currentId = UiState.track?.videoId
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item(key = "periods") { ChipRow(WRAPPED_PERIODS, route.period, { ctx.nav.replace(Route.Wrapped(it)) }, Modifier.padding(top = 8.dp, bottom = 20.dp)) }
        stateItems(state) { nonce++ }
        if (state !is Load.Ready) return@LazyColumn
        val d = state.value
        val minutes = d.optInt("minutes")
        if (d.optInt("plays") == 0) {
            item { StateBox(bounds.label, tr("У цьому періоді ще нічого не слухали. Трек зараховується після 30 секунд або половини.")) }
            return@LazyColumn
        }
        item(key = "hero") {
            val previous = d.optInt("previousMinutes")
            val compare = if (previous > 0) {
                val change = Math.round((minutes - previous) * 100.0 / previous).toInt()
                comparison(change, bounds.period)
            } else null
            Column(
                Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(48.dp))
                    .background(androidx.compose.ui.graphics.Brush.linearGradient(listOf(tone.primaryContainer, tone.tertiaryContainer)))
                    .padding(24.dp),
            ) {
                Kicker(tr("Твій підсумок"), tone.onPrimaryContainer.copy(alpha = 0.16f), tone.onPrimaryContainer)
                Text(bounds.label, style = type(26f, 750, 112f), color = tone.onPrimaryContainer, modifier = Modifier.padding(top = 16.dp, bottom = 4.dp))
                Text(exact(minutes), style = type(76f, 900, 125f, -2f, 1f), color = tone.onPrimaryContainer)
                val plays = d.optInt("plays")
                Text(
                    "${plural(minutes, "хвилина музики", "хвилини музики", "хвилин музики")} · ${exact(plays)} ${plural(plays, "прослуховування", "прослуховування", "прослуховувань")}",
                    style = type(15f, 600), color = tone.onPrimaryContainer.copy(alpha = 0.85f), modifier = Modifier.padding(top = 8.dp),
                )
                if (compare != null) Box(Modifier.padding(top = 16.dp)) { Kicker(compare, tone.onPrimaryContainer.copy(alpha = 0.14f), tone.onPrimaryContainer) }
            }
            Spacer(Modifier.height(24.dp))
        }
        objects(d.optJSONArray("topArtists")).firstOrNull()?.let { a ->
            item(key = "artist") {
                val id = a.optString("id")
                val plays = a.optInt("plays")
                Column(
                    Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(48.dp)).background(tone.surfaceHigh)
                        .then(if (id.isNotEmpty()) Modifier.clickable { ctx.nav.go(Route.Page(id, "artist")) } else Modifier)
                        .padding(24.dp),
                ) {
                    Art(a.optString("cover"), 480, Modifier.size(120.dp), CircleShape)
                    Box(Modifier.padding(top = 16.dp)) { Kicker(tr("Твій виконавець"), tone.tertiaryContainer, tone.onTertiaryContainer) }
                    Text(a.optString("name"), style = type(28f, 850, 115f, lineHeight = 1.1f), color = tone.onSurface, modifier = Modifier.padding(top = 12.dp))
                    Text(
                        "${tr("{n} хв", "n" to exact(a.optInt("minutes")))} · $plays ${plural(plays, "прослуховування", "прослуховування", "прослуховувань")}",
                        style = type(15f, 600), color = tone.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp),
                    )
                }
                Spacer(Modifier.height(32.dp))
            }
        }
        val top = objects(d.optJSONArray("topTracks"))
        if (top.isNotEmpty()) {
            item(key = "th") { SectionHead(tr("Твій топ-5")) }
            val five = top.take(5)
            trackItems(
                ctx, five.map { TrackUi.from(it.optJSONObject("track") ?: JSONObject()) }, currentId, numbered = true,
                extras = five.map { val n = it.optInt("plays"); "$n ${plural(n, "раз", "рази", "разів")}" }, keyPrefix = "w",
            )
            item(key = "play") {
                val context = androidx.compose.ui.platform.LocalContext.current
                val colors = tone
                var busy by remember { mutableStateOf(false) }
                Row(Modifier.padding(start = 16.dp, top = 16.dp, bottom = 32.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PillButton(tr("Слухати топ"), { ctx.backend.play(top.mapNotNull { it.optJSONObject("track") }, 0) }, icon = Icons.Rounded.PlayArrow, height = 48.dp)
                    PillButton(if (busy) tr("Малюю…") else tr("Поділитися"), {
                        if (busy) return@PillButton
                        busy = true
                        uiScope.launch {
                            runCatching { WrappedShare.share(context, colors, bounds.label, bounds.period, d, persona(d.optJSONArray("byHour")).first) }
                                .onFailure { android.widget.Toast.makeText(context, tr("Не вдалося зробити картинку"), android.widget.Toast.LENGTH_SHORT).show() }
                            busy = false
                        }
                    }, icon = Icons.Rounded.Image, primary = false, height = 48.dp)
                }
            }
        }
        item(key = "facts") {
            SectionHead(tr("Факти"))
            Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                d.optJSONObject("bestDay")?.let { day ->
                    val date = java.text.SimpleDateFormat("d MMMM", I18n.locale).format(java.util.Date(day.optLong("date") * 1000))
                    BigStat(0, exact(day.optInt("minutes")), tr("хвилин {date} – найактивніший день", "date" to date))
                }
                val streak = d.optInt("streak")
                BigStat(1, "$streak", "${plural(streak, "день", "дні", "днів")} ${tr("поспіль з музикою")}")
                val fresh = d.optInt("newArtists")
                BigStat(2, exact(fresh), plural(fresh, "новий виконавець", "нові виконавці", "нових виконавців"))
                val tracks = d.optInt("tracks")
                BigStat(3, exact(tracks), plural(tracks, "різний трек", "різні треки", "різних треків"))
            }
        }
        item(key = "persona") {
            val (title, text) = persona(d.optJSONArray("byHour"))
            Column(Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(48.dp)).background(tone.secondaryContainer).padding(24.dp)) {
                Kicker(tr("Хто ти як слухач"), tone.onSecondaryContainer.copy(alpha = 0.14f), tone.onSecondaryContainer)
                Text(title, style = type(28f, 850, 115f, lineHeight = 1.1f), color = tone.onSecondaryContainer, modifier = Modifier.padding(top = 12.dp))
                Text(text, style = type(15f, 600, lineHeight = 1.4f), color = tone.onSecondaryContainer.copy(alpha = 0.85f), modifier = Modifier.padding(top = 4.dp))
            }
        }
    }
}

@Composable
private fun Kicker(text: String, background: androidx.compose.ui.graphics.Color, color: androidx.compose.ui.graphics.Color) {
    Box(Modifier.clip(CircleShape).background(background).padding(horizontal = 12.dp, vertical = 4.dp)) {
        Text(text, style = type(12f, 700, spacing = 0.4f), color = color)
    }
}

@Composable
fun PageView(ctx: Ctx, route: Route.Page) {
    var nonce by remember { mutableIntStateOf(0) }
    val state = fetch(ctx.backend, Triple(route, nonce, I18n.lang), { ctx.backend.saved("page-${route.id}") }) { ctx.backend.page(route.id, route.kind) }
    val currentId = UiState.track?.videoId
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        fetchItems(ctx.backend, state) { nonce++ }
        val data = state.value ?: return@LazyColumn
        val sections = objects(data.optJSONArray("sections"))
        val allTracks = sections.flatMap { objects(it.optJSONArray("items")) }
            .filter { it.optString("type").ifEmpty { "track" } == "track" && !it.optBoolean("unavailable") }
        val header = data.optJSONObject("header")
        if (header != null) item(key = "hero") {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(20.dp)) {
                Art(header.optString("cover"), 480, Modifier.size(180.dp).shadow(16.dp, RoundedCornerShape(28.dp)), RoundedCornerShape(28.dp))
                Column {
                    val kicker = mapOf("album" to tr("Альбом"), "playlist" to tr("Плейлист"), "artist" to tr("Виконавець"))[route.kind]
                    if (kicker != null) Box(Modifier.clip(CircleShape).background(tone.tertiaryContainer).padding(horizontal = 12.dp, vertical = 4.dp)) {
                        Text(kicker, style = type(12f, 700, spacing = 0.4f), color = tone.onTertiaryContainer)
                    }
                    Text(
                        header.optString("title"), style = type(32f, 850, 118f, -1f, 1.05f), color = tone.onSurface,
                        maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 12.dp, bottom = 8.dp),
                    )
                    val sub = listOf("artist", "subtitle", "secondSubtitle").map { header.optString(it) }.filter { it.isNotEmpty() }.joinToString(" · ")
                    var released by remember(route.id) { mutableStateOf("") }
                    LaunchedEffect(route.id) {
                        val first = allTracks.firstOrNull()?.optString("videoId")
                        if (route.kind == "album" && first != null) released = ctx.backend.obj("stats", first)?.optString("released").orEmpty()
                    }
                    val shown = runCatching {
                        val date = java.time.LocalDate.parse(released)
                        val full = date.format(java.time.format.DateTimeFormatter.ofPattern("d MMMM yyyy", I18n.locale))
                        sub.replaceFirst(Regex("\\b${date.year}\\b"), full)
                    }.getOrDefault(sub)
                    if (shown.isNotEmpty()) Text(shown, style = type(15f, lineHeight = 1.5f), color = tone.onSurfaceVariant)
                    val desc = header.optString("description")
                    if (desc.isNotEmpty()) Text(desc, style = type(13f, lineHeight = 1.5f), color = tone.outline, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
                    if (allTracks.isNotEmpty()) Row(Modifier.padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PillButton(tr("Слухати"), { ctx.backend.play(allTracks, 0) }, icon = Icons.Rounded.PlayArrow)
                        PillButton(tr("Перемішати"), { ctx.backend.play(allTracks.shuffled(), 0) }, icon = Icons.Rounded.Shuffle, primary = false)
                    }
                    if (allTracks.isNotEmpty() && route.kind != "artist") DownloadRow(
                        ctx, allTracks,
                        Downloads.Group(route.id, route.kind, header.optString("title"), header.optString("cover"), allTracks.map { it.optString("videoId") }),
                        Modifier.padding(top = 12.dp),
                    )
                }
            }
        }
        if (sections.isEmpty()) item {
            StateBox(tr("Тут порожньо"), if (UiState.loggedIn) "" else tr("Можливо, цей список видно лише після входу в акаунт."))
        }
        sections.forEachIndexed { i, s ->
            blockOf(s, numbered = route.kind == "album" && i == 0)?.let { blockItems(ctx, it, i, currentId) }
        }
    }
}

@Composable
fun SettingsView(
    ctx: Ctx,
    hasEngine: Boolean,
    onLoginHere: () -> Unit,
) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = viewPadding) {
        item { H1(tr("Налаштування"), Modifier.pointerInput(Unit) { detectTapGestures(onTap = { Experiments.tap() }) }) }
        item {
            SettingGroup {
                SettingRow(
                    tr("Де грати"),
                    if (ctx.remoteMode) tr("Звук грає на ПК, телефон – пульт") else tr("Звук грає на цьому телефоні. ПК з Nota в мережі знаходиться сам."),
                    first = true, last = true,
                ) { PillButton(tr("Вибрати"), ctx.openDevices, icon = Icons.Rounded.Devices, primary = false, height = 40.dp) }
            }
        }
        item {
            Box(Modifier.padding(top = 12.dp)) {
                SettingGroup {
                    Column(Modifier.fillMaxWidth().background(tone.surfaceLow).padding(top = 12.dp, bottom = 16.dp)) {
                        Text(tr("Мова"), style = type(15f, 600), color = tone.onSurface, modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 10.dp))
                        ChipRow(I18n.CHOICES, I18n.selected, { I18n.set(it) })
                    }
                }
            }
        }
        item { BackgroundRow() }
        if (Experiments.on) item {
            val context = androidx.compose.ui.platform.LocalContext.current
            Box(Modifier.padding(top = 12.dp)) {
                SettingGroup {
                    SettingRow(
                        tr("Spotify на цьому телефоні – проба"),
                        tr("Окремий екран: вхід і музика зі Spotify Premium. YouTube Music працює, як і раніше."),
                        first = true, last = true,
                    ) { PillButton(tr("Відкрити"), { context.startActivity(android.content.Intent(context, SpotifyActivity::class.java)) }, primary = false, height = 40.dp) }
                }
            }
        }
        item {
            val context = androidx.compose.ui.platform.LocalContext.current
            var size by remember { mutableStateOf<Long?>(null) }
            var checked by remember { mutableStateOf(false) }
            var progress by remember { mutableIntStateOf(-1) }
            LaunchedEffect(Unit) { size = AppUpdate.check(context); checked = true }
            Box(Modifier.padding(top = 12.dp)) {
                SettingGroup {
                    SettingRow(
                        tr("Оновлення з ПК"),
                        when {
                            progress in 0..99 -> tr("Завантажую… {p} %", "p" to progress)
                            size == -1L -> tr("ПК не відповів – Nota на ПК має бути запущена в тій самій Wi-Fi мережі.")
                            size != null -> tr("На ПК нова версія Nota ({mb} МБ). Дані й вхід лишаться.", "mb" to size!! / 1_048_576)
                            checked -> tr("Стоїть та сама версія, що й на ПК.")
                            else -> tr("Перевіряю ПК…")
                        },
                        first = true, last = true,
                    ) {
                        if (size != null && size != -1L && progress !in 0..99) PillButton(tr("Оновити зараз"), {
                            progress = 0
                            uiScope.launch {
                                val started = runCatching { AppUpdate.install(context) { progress = it } }
                                    .onFailure { android.widget.Toast.makeText(context, tr("Не вдалося завантажити з ПК"), android.widget.Toast.LENGTH_SHORT).show() }
                                    .getOrDefault(false)
                                if (!started) android.widget.Toast.makeText(context, tr("Дозволь Nota встановлювати застосунки й натисни «Оновити зараз» ще раз"), android.widget.Toast.LENGTH_LONG).show()
                                progress = -1
                            }
                        }, height = 40.dp)
                    }
                }
            }
        }
        if (!ctx.remoteMode) item { SyncSetting() }
        item {
            val context = androidx.compose.ui.platform.LocalContext.current
            var on by remember { mutableStateOf(LyricNotification.enabled(context)) }
            Box(Modifier.padding(top = 12.dp)) {
                SettingGroup {
                    SettingRow(tr("Рядок тексту в плеєрі"), tr("Поточний рядок пісні замість виконавця в плеєрі шторки й екрана блокування."), first = true, last = true) {
                        androidx.compose.material3.Switch(on, { on = it; LyricNotification.setEnabled(context, it) })
                    }
                }
            }
        }
        item {
            var compressor by remember { mutableStateOf(false) }
            var eq by remember { mutableStateOf("off") }
            var crossfade by remember { mutableIntStateOf(3) }
            LaunchedEffect(ctx.remoteMode) {
                ctx.backend.sound { compressor = it.optBoolean("compressor"); eq = it.optString("eq", "off"); crossfade = it.optInt("crossfade", 3) }
            }
            Column(Modifier.padding(top = 24.dp)) {
                SectionHead(if (ctx.remoteMode) tr("Звук на ПК") else tr("Звук"))
                SettingGroup {
                    SettingRow(tr("Вирівнювати гучність"), tr("Тихі й гучні треки звучать на одному рівні."), first = true, last = false) {
                        androidx.compose.material3.Switch(compressor, { compressor = it; ctx.backend.setCompressor(it) })
                    }
                    Column(Modifier.fillMaxWidth().padding(top = 2.dp).background(tone.surfaceLow).padding(top = 12.dp, bottom = 16.dp)) {
                        Text(tr("Еквалайзер"), style = type(15f, 600), color = tone.onSurface, modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 10.dp))
                        ChipRow(Sound.PRESETS, eq, { eq = it; ctx.backend.setEq(it) })
                    }
                    Column(Modifier.fillMaxWidth().padding(top = 2.dp).background(tone.surfaceLow).padding(top = 12.dp, bottom = 16.dp)) {
                        Text(tr("Плавний перехід між треками"), style = type(15f, 600), color = tone.onSurface, modifier = Modifier.padding(horizontal = 20.dp))
                        Text(
                            tr("Кінець треку стихає, наступний наростає – без різких стиків."), style = type(13f, lineHeight = 1.4f),
                            color = tone.onSurfaceVariant, modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 10.dp),
                        )
                        ChipRow(Sound.CROSSFADE, crossfade, { crossfade = it; ctx.backend.setCrossfade(it) })
                    }
                    if (!ctx.remoteMode) {
                        val context = androidx.compose.ui.platform.LocalContext.current
                        var resume by remember { mutableStateOf(AuxResume.enabled(context)) }
                        Box(Modifier.padding(top = 2.dp)) {
                            SettingRow(
                                tr("Продовжувати при підключенні"), tr("Висмикнув AUX чи вимкнув Bluetooth – пауза; підключив знову – грає далі з того ж місця."),
                                first = false, last = true,
                            ) { androidx.compose.material3.Switch(resume, { resume = it; AuxResume.setEnabled(context, it) }) }
                        }
                    }
                }
            }
        }
        if (!ctx.remoteMode) item {
            val context = androidx.compose.ui.platform.LocalContext.current
            var user by remember { mutableStateOf(LastFm.user) }
            var waiting by remember { mutableStateOf(false) }
            Box(Modifier.padding(top = 12.dp)) {
                SettingGroup {
                    SettingRow(
                        "Last.fm",
                        when {
                            waiting -> tr("У браузері відкрилась сторінка Last.fm – натисни «Allow access» і повернись сюди.")
                            user.isNotEmpty() -> tr("Підключено: {user} – скробли й «Зараз слухає», коли грає телефон.", "user" to user)
                            else -> tr("Скроблінг і «Зараз слухає», коли грає телефон (на ПК – окремо, у налаштуваннях Nota).")
                        },
                        first = true, last = true,
                    ) {
                        PillButton(if (user.isNotEmpty()) tr("Відключити") else tr("Підключити"), {
                            if (user.isNotEmpty()) {
                                LastFm.disconnect()
                                user = ""
                            } else if (!waiting) {
                                waiting = true
                                uiScope.launch {
                                    runCatching { LastFm.connect(context) }
                                        .onSuccess { user = it }
                                        .onFailure { android.widget.Toast.makeText(context, it.message ?: tr("Last.fm не відповів"), android.widget.Toast.LENGTH_SHORT).show() }
                                    waiting = false
                                }
                            }
                        }, primary = false, height = 40.dp)
                    }
                }
            }
        }
        if (!ctx.remoteMode && hasEngine) item {
            Column(Modifier.padding(top = 24.dp)) {
                SectionHead(tr("Вхід у Google"))
                Text(
                    if (UiState.loggedIn) tr("Ти увійшов – бібліотека й лайки працюють.") else tr("Щоб грати тут, увійди в Google на цьому телефоні – окремим входом, не копією сесії з ПК."),
                    style = type(14f, lineHeight = 1.5f), color = tone.onSurfaceVariant, modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                )
                Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PillButton(if (UiState.loggedIn) tr("Увійти знову") else tr("Увійти"), onLoginHere, height = 48.dp)
                }
            }
        }
    }
}

@Composable
private fun SyncSetting() {
    val context = androidx.compose.ui.platform.LocalContext.current
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    var key by remember { mutableStateOf(Sync.key()) }
    var entering by remember { mutableStateOf(false) }
    var draft by remember { mutableStateOf("") }
    Box(Modifier.padding(top = 12.dp)) {
        SettingGroup {
            Column(Modifier.fillMaxWidth().background(tone.surfaceLow).padding(20.dp)) {
                Text(tr("Синхронізація між пристроями"), style = type(15f, 600), color = tone.onSurface)
                Text(
                    tr("Nota на іншому пристрої продовжить з того ж треку й місця. Один ключ на всіх пристроях."),
                    style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant,
                    modifier = Modifier.padding(top = 2.dp, bottom = 12.dp),
                )
                if (key.isNotEmpty() && !entering) {
                    Text(
                        key,
                        style = type(13f, 600).copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace),
                        color = tone.onSurface,
                        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(tone.surface)
                            .clickable {
                                clipboard.setText(androidx.compose.ui.text.AnnotatedString(key))
                                android.widget.Toast.makeText(context, tr("Ключ скопійовано"), android.widget.Toast.LENGTH_SHORT).show()
                            }
                            .padding(12.dp),
                    )
                }
                if (entering) {
                    androidx.compose.material3.OutlinedTextField(
                        value = draft, onValueChange = { draft = it }, singleLine = true,
                        placeholder = { Text(tr("Встав ключ з іншого пристрою")) },
                        modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                    )
                }
                Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (entering) {
                        PillButton(tr("Застосувати"), {
                            val k = draft.trim()
                            if (k.isEmpty() || Sync.valid(k)) {
                                Sync.setKey(k); key = Sync.key(); entering = false; draft = ""
                            } else {
                                android.widget.Toast.makeText(context, tr("Невірний ключ синхронізації"), android.widget.Toast.LENGTH_SHORT).show()
                            }
                        }, height = 40.dp)
                        PillButton(tr("Скасувати"), { entering = false; draft = "" }, primary = false, height = 40.dp)
                    } else {
                        PillButton(if (key.isEmpty()) tr("Створити ключ") else tr("Створити новий"), { key = Sync.generate() }, primary = key.isEmpty(), height = 40.dp)
                        if (key.isEmpty()) PillButton(tr("Ввести ключ"), { entering = true; draft = "" }, primary = false, height = 40.dp)
                        else PillButton(tr("Вимкнути"), { Sync.setKey(""); key = "" }, primary = false, height = 40.dp)
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingGroup(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp).clip(RoundedCornerShape(28.dp)), verticalArrangement = Arrangement.spacedBy(0.dp), content = content)
}

@Composable
private fun SettingRow(title: String, text: String, first: Boolean, last: Boolean, trailing: @Composable () -> Unit) {
    Row(
        Modifier.fillMaxWidth().background(tone.surfaceLow).padding(start = 20.dp, end = 16.dp, top = if (first) 20.dp else 12.dp, bottom = if (last) 20.dp else 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = type(15f, 600), color = tone.onSurface)
            Text(text, style = type(13f, lineHeight = 1.4f), color = tone.onSurfaceVariant, modifier = Modifier.padding(top = 2.dp))
        }
        trailing()
    }
}

@Composable
fun BackgroundRow() {
    val context = androidx.compose.ui.platform.LocalContext.current
    val power = remember { context.getSystemService(android.os.PowerManager::class.java) }
    var allowed by remember { mutableStateOf(power.isIgnoringBatteryOptimizations(context.packageName)) }
    androidx.lifecycle.compose.LifecycleEventEffect(androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
        allowed = power.isIgnoringBatteryOptimizations(context.packageName)
    }
    if (allowed) return
    Box(Modifier.padding(top = 12.dp)) {
        SettingGroup {
            SettingRow(
                tr("Робота у фоні"),
                tr("Телефон може зупиняти Nota з вимкненим екраном. Дозволь не обмежувати її – музика й керування ПК не обриватимуться."),
                first = true, last = true,
            ) {
                PillButton(tr("Дозволити"), {
                    context.startActivity(
                        android.content.Intent(
                            android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            android.net.Uri.parse("package:${context.packageName}"),
                        ),
                    )
                }, height = 40.dp)
            }
        }
    }
}
