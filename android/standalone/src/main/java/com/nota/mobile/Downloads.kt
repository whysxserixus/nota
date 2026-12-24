package com.nota.mobile

import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.drawable.BitmapDrawable
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.os.SystemClock
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import coil.executeBlocking
import coil.imageLoader
import coil.request.ImageRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * Songs that YouTube Music itself downloaded into its page (needs a subscription). The copies, their
 * protection and expiry are the site's business (`src/engine_offline.js`); here are the download queue, the
 * list for the screen and the answer to what will play offline.
 */
object Downloads {
    class Copy(val track: JSONObject, val state: String, val bytes: Long, val total: Long, val expires: Long) {
        val id get() = Player.id(track)
        val ready get() = state == "complete" && (expires == 0L || expires * 1000 > System.currentTimeMillis())
    }

    /** An album or playlist downloaded as a whole. */
    class Group(val id: String, val type: String, val title: String, val cover: String, val ids: List<String>)

    /** How many songs the site downloads at once and how many attempts each one gets. */
    private const val PARALLEL = 3
    private const val TRIES = 3
    private const val STALLED_MS = 60_000L
    /** The site did not even start: it does not provide this song. */
    private const val REFUSED_MS = 20_000L
    private const val STEP_MS = 1_500L
    const val RESERVE = 1_000_000_000L
    /** Opus 256 kbps is what YouTube Music serves. Long recordings are almost always videos, and the site
        stores those with the picture. */
    private const val SONG_BYTES = 34_000L
    private const val VIDEO_BYTES = 120_000L
    /** Recordings over 20 min are not downloaded with a playlist: a single ten-hour "loop" takes 4 GB. */
    private const val LONG_SECONDS = 20 * 60
    private const val WARN_DAYS = 7

    private val main = Handler(Looper.getMainLooper())
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    var copies by mutableStateOf<Map<String, Copy>>(emptyMap())
        private set
    var waiting by mutableStateOf<List<JSONObject>>(emptyList())
        private set
    var failed by mutableStateOf<List<JSONObject>>(emptyList())
        private set
    var groups by mutableStateOf<List<Group>>(emptyList())
        private set
    /** How many songs the current job had – for "12 of 62". */
    var batch by mutableStateOf(0)
        private set
    /** Why the download is stalled; null – it is not. */
    var problem by mutableStateOf<String?>(null)
        private set
    var paused by mutableStateOf(false)
        private set
    var wifiOnly by mutableStateOf(true)
        private set
    /** The engine promises not to evict the copies when the phone runs out of space. */
    var persisted by mutableStateOf<Boolean?>(null)
        private set

    private class Attempt(var tries: Int, var at: Long, var bytes: Long)

    private var loaded = false
    private val active = HashMap<String, Attempt>()
    private val tries = HashMap<String, Int>()
    private val asked = HashMap<String, JSONObject>()

    val running get() = waiting.isNotEmpty() && problem == null
    val any get() = copies.values.any { it.ready }

    fun has(id: String) = copies[id]?.ready == true
    /** Offline, only downloaded songs play. */
    fun playable(id: String) = Net.online || has(id)
    /** How many times the user listened to each song: favourites on top, newer first on a tie. */
    var plays by mutableStateOf<Map<String, Int>>(emptyMap())
        private set
    val tracks: List<TrackUi> get() = copies.values.filter { it.ready }.map { TrackUi.from(it.track) }.asReversed()
        .sortedByDescending { played(it.raw) }
    private fun played(track: JSONObject) = maxOf(plays[Player.id(track)] ?: 0, plays[Stats.songKey(track)] ?: 0)

    suspend fun countPlays() {
        plays = withContext(Dispatchers.IO) { Stats.counts() }
        save()
    }
    val bytes get() = copies.values.sumOf { it.bytes }
    val expires: Long? get() = copies.values.filter { it.ready && it.expires > 0 }.minOfOrNull { it.expires }
    val daysLeft: Int? get() = expires?.let { ((it * 1000 - System.currentTimeMillis()) / 86_400_000L).toInt() }
    val expiring get() = (daysLeft ?: Int.MAX_VALUE) < WARN_DAYS
    fun free() = StatFs(App.context.filesDir.path).availableBytes
    fun estimate(tracks: List<JSONObject>) = tracks.sumOf { (Player.duration(it).takeIf { d -> d > 0 } ?: 220.0).toLong() * if (long(it)) VIDEO_BYTES else SONG_BYTES }
    fun long(track: JSONObject) = Player.duration(track) > LONG_SECONDS
    fun missing(tracks: List<JSONObject>) = tracks.distinctBy { Player.id(it) }.filter { !has(Player.id(it)) && it.optString("source") != "local" }

    fun init() {
        if (loaded) return
        loaded = true
        wifiOnly = prefs.getBoolean("copiesWifi", true)
        val saved = Store.read("downloads") ?: return
        copies = objects(saved.optJSONArray("copies")).associate { item ->
            val copy = Copy(item.optJSONObject("track") ?: JSONObject(), item.optString("state"), item.optLong("bytes"), item.optLong("total"), item.optLong("expires"))
            copy.id to copy
        }
        // Until the statistics are read, the order is the same as last time.
        plays = objects(saved.optJSONArray("copies")).associate { Player.id(it.optJSONObject("track") ?: JSONObject()) to it.optInt("plays") }
        waiting = objects(saved.optJSONArray("waiting"))
        failed = objects(saved.optJSONArray("failed"))
        batch = maxOf(saved.optInt("batch"), waiting.size)
        paused = saved.optBoolean("paused")
        groups = objects(saved.optJSONArray("groups")).map {
            Group(it.optString("id"), it.optString("type"), it.optString("title"), it.optString("cover"), strings(it.optJSONArray("ids")))
        }
        waiting.forEach { asked[Player.id(it)] = it }
        if (waiting.isNotEmpty()) begin()
    }

    private val saver = Runnable {
        val list = copies.values.map {
            JSONObject().put("plays", played(it.track)).put("track", it.track).put("state", it.state).put("bytes", it.bytes).put("total", it.total).put("expires", it.expires)
        }
        val sets = groups.map { JSONObject().put("id", it.id).put("type", it.type).put("title", it.title).put("cover", it.cover).put("ids", JSONArray(it.ids)) }
        Store.write(
            "downloads",
            JSONObject().put("copies", JSONArray(list)).put("waiting", JSONArray(waiting)).put("failed", JSONArray(failed))
                .put("groups", JSONArray(sets)).put("batch", batch).put("paused", paused),
        )
    }

    private fun save() {
        main.removeCallbacks(saver)
        main.postDelayed(saver, 1_500)
    }

    fun add(tracks: List<JSONObject>, group: Group? = null) {
        val known = waiting.mapTo(HashSet()) { Player.id(it) }
        val fresh = missing(tracks).filter { Player.id(it) !in known && (group == null || !long(it)) }
        if (group != null) groups = listOf(group) + groups.filter { it.id != group.id }
        save()
        if (fresh.isEmpty()) return
        val need = estimate(fresh) + estimate(waiting)
        if (free() - need < RESERVE) {
            toast(tr("Мало місця: треба близько {need}, а вільно {free}", "need" to size(need + RESERVE), "free" to size(free())))
            return
        }
        fresh.forEach { asked[Player.id(it)] = it; tries.remove(Player.id(it)) }
        val ids = fresh.mapTo(HashSet()) { Player.id(it) }
        failed = failed.filter { Player.id(it) !in ids }
        if (waiting.isEmpty()) batch = 0
        batch += fresh.size
        waiting = waiting + fresh
        paused = false
        Engine.copies("persist")
        begin()
    }

    private fun begin() {
        DownloadService.start(App.context)
        main.removeCallbacks(pump)
        main.post(pump)
    }

    fun pause(on: Boolean) {
        paused = on
        save()
        begin()
    }

    fun retry() {
        val again = failed
        failed = emptyList()
        add(again)
    }

    fun cancel() {
        halt()
        waiting = emptyList()
        failed = emptyList()
        save()
        begin()
    }

    fun onlyWifi(on: Boolean) {
        wifiOnly = on
        prefs.edit().putBoolean("copiesWifi", on).apply()
        begin()
    }

    fun remove(ids: Collection<String>) {
        ids.forEach { Engine.copies("remove", it) }
        val gone = ids.toSet()
        copies = copies - gone
        waiting = waiting.filter { Player.id(it) !in gone }
        groups = groups.filter { set -> set.ids.any { it in copies || waiting.any { t -> Player.id(t) == it } } }
        save()
    }

    fun clear() {
        cancel()
        Engine.copies("clear")
        copies = emptyMap()
        groups = emptyList()
        save()
    }

    /** Everything the site was doing stops halfway and later continues from the same place. */
    private fun halt() {
        active.keys.forEach { Engine.copies("pause", it) }
        active.clear()
    }

    private fun obstacle(): String? = when {
        paused -> tr("На паузі")
        !Net.online -> tr("Чекаю на інтернет")
        wifiOnly && Net.metered -> tr("Чекаю на Wi-Fi")
        free() - estimate(waiting.take(1)) < RESERVE -> tr("Мало місця на телефоні: вільно {free}", "free" to size(free()))
        Backends.active !is LocalBackend -> tr("Зараз Nota керує ПК")
        !Engine.playerReady -> tr("Відкриваю YouTube Music…")
        else -> null
    }

    private val pump = object : Runnable {
        override fun run() {
            main.removeCallbacks(this)
            if (waiting.isEmpty()) {
                problem = null
                active.clear()
                return
            }
            problem = obstacle()
            if (problem != null) halt() else feed()
            main.postDelayed(this, STEP_MS)
        }
    }

    private fun feed() {
        val now = SystemClock.elapsedRealtime()
        // The site downloads one at a time: while a long mix is in progress, the rest is
        // waiting for it, not stuck.
        val moving = active.any { (id, attempt) -> copies[id]?.let { it.bytes != attempt.bytes } == true }
        for ((id, attempt) in active.toList()) {
            val copy = copies[id]
            if (moving) { attempt.bytes = copy?.bytes ?: 0; attempt.at = now }
            if (copy?.state == "failed" && now - attempt.at > 3_000 || now - attempt.at > (if (copy == null) REFUSED_MS else STALLED_MS)) {
                active.remove(id)
                val count = (tries[id] ?: 0) + 1
                tries[id] = count
                val track = waiting.firstOrNull { Player.id(it) == id } ?: continue
                // A failed one goes to the end: while others download, the cause may pass.
                waiting = waiting.filter { it !== track } + if (count < TRIES) listOf(track) else emptyList()
                if (count >= TRIES) failed = failed + track
                save()
            }
        }
        for (track in waiting) {
            if (active.size >= PARALLEL) break
            val id = Player.id(track)
            if (id in active) continue
            active[id] = Attempt(0, now, copies[id]?.bytes ?: 0)
            Engine.copies("add", id)
        }
    }

    /** Report from the page: `all` – the whole list, otherwise only the changes. */
    fun onPage(data: JSONObject) {
        val next = LinkedHashMap(if (data.optBoolean("all")) emptyMap() else copies)
        val changed = objects(data.optJSONArray("changed"))
        val old = copies
        val done = ArrayList<JSONObject>()
        for (item in changed) {
            val id = item.optString("id")
            val before = old[id]
            val copy = Copy(before?.track ?: asked[id] ?: trackOf(item), if (item.optBoolean("denied")) "denied" else item.optString("state"), item.optLong("bytes"), item.optLong("total"), item.optLong("expires"))
            next[id] = copy
            if (copy.ready && before?.ready != true) done += copy.track
        }
        strings(data.optJSONArray("gone")).forEach { next.remove(it) }
        copies = next
        if (done.isNotEmpty()) {
            val ids = done.mapTo(HashSet()) { Player.id(it) }
            active.keys.removeAll(ids)
            waiting = waiting.filter { Player.id(it) !in ids }
            failed = failed.filter { Player.id(it) !in ids }
            done.forEach(::keepCover)
            Engine.copies("storage")
            if (waiting.isNotEmpty()) main.post(pump)
        }
        save()
    }

    fun onStorage(data: JSONObject) { persisted = data.optBoolean("persisted") }

    private fun trackOf(item: JSONObject) = JSONObject()
        .put("type", "track").put("videoId", item.optString("id")).put("title", item.optString("title")).put("artist", item.optString("artist"))
        .put("album", JSONObject().put("name", item.optString("album")).put("id", "")).put("duration", item.optInt("duration")).put("cover", item.optString("cover"))

    /** Covers in the sizes drawn by the list, the player and the notification. */
    private fun keepCover(track: JSONObject) {
        val cover = track.optString("cover")
        if (cover.isEmpty()) return
        val context = App.context
        for (px in listOf(60, 96, 112, 240, 720)) context.imageLoader.enqueue(ImageRequest.Builder(context).data(sized(cover, px)).size(px).build())
    }

    fun savedCover(url: String): Bitmap? = runCatching {
        val request = ImageRequest.Builder(App.context).data(sized(url, 240)).allowHardware(false).build()
        (App.context.imageLoader.executeBlocking(request).drawable as? BitmapDrawable)?.bitmap
    }.getOrNull()

    fun size(bytes: Long): String =
        if (bytes >= 1_000_000_000) "%.1f %s".format(I18n.locale, bytes / 1e9, tr("ГБ")) else "${bytes / 1_000_000} ${tr("МБ")}"

    /** The screen should show the downloads: the requested song cannot be played offline. */
    var offered by mutableStateOf(0)
        private set
    fun offer() {
        offered++
        toast(tr("Цю пісню не завантажено – ввімкну, щойно з'явиться інтернет. Завантажені можна слухати вже."))
    }

    fun toast(text: String) = Toast.makeText(App.context, text, Toast.LENGTH_LONG).show()

    private fun strings(array: JSONArray?) = (0 until (array?.length() ?: 0)).map { array!!.optString(it) }
}

/** Keeps the process and Wi-Fi alive while the site downloads songs with the screen off. */
class DownloadService : Service() {
    companion object {
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 3

        fun start(context: Context) {
            // Android may refuse in the background: then the download continues as soon as
            // Nota is opened.
            runCatching { ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java)) }
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null
    private var shown = ""

    private val tick = object : Runnable {
        override fun run() {
            if (Downloads.waiting.isEmpty()) {
                ServiceCompat.stopForeground(this@DownloadService, ServiceCompat.STOP_FOREGROUND_REMOVE)
                return stopSelf()
            }
            hold(Downloads.running)
            if (text() != shown) getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
            main.postDelayed(this, 1_000)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, tr("Завантаження"), NotificationManager.IMPORTANCE_LOW),
        )
        wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nota:downloads")
        @Suppress("DEPRECATION")
        wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "nota:downloads")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ServiceCompat.startForeground(this, NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        main.removeCallbacks(tick)
        main.post(tick)
        return START_NOT_STICKY
    }

    @SuppressLint("WakelockTimeout")
    private fun hold(on: Boolean) {
        wake?.let { if (on && !it.isHeld) it.acquire() else if (!on && it.isHeld) it.release() }
        wifi?.let { if (on && !it.isHeld) it.acquire() else if (!on && it.isHeld) it.release() }
    }

    override fun onDestroy() {
        main.removeCallbacks(tick)
        hold(false)
        super.onDestroy()
    }

    private fun text(): String {
        val done = Downloads.batch - Downloads.waiting.size
        return listOfNotNull(tr("{done} з {all}", "done" to done, "all" to Downloads.batch), Downloads.problem).joinToString(" · ")
    }

    private fun notification() = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_nota)
        .setContentTitle(tr("Завантажую музику"))
        .setContentText(text().also { shown = it })
        .setProgress(Downloads.batch, Downloads.batch - Downloads.waiting.size, false)
        .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
        .setOngoing(true)
        .setSilent(true)
        .build()
}
