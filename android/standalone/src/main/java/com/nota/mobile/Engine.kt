package com.nota.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ProcessLifecycleOwner
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.GeckoPreferenceController
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.WebExtension
import org.mozilla.geckoview.WebRequestError

sealed interface EngineStatus {
    data object Starting : EngineStatus
    /** The page API answers; the player appears on the page a little later (`Engine.playerReady`). */
    data object Ready : EngineStatus
    data class Failed(val reason: String) : EngineStatus
}

/**
 * music.youtube.com in a hidden GeckoView. The page may fail to load (phone offline), Android may kill its
 * process, or it may hang. This is noticed here within seconds: the page is opened again and the waiting
 * requests are sent once more. Retries after `Failed` are handled by `LocalBackend.recover`.
 */
@SuppressLint("StaticFieldLeak")
object Engine {
    const val HOME = "https://music.youtube.com/"
    const val LOGIN = "https://accounts.google.com/ServiceLogin?service=youtube&ltmpl=music&continue=https%3A%2F%2Fmusic.youtube.com%2F"
    const val userAgent = "Mozilla/5.0 (X11; Linux x86_64; rv:161.0) Gecko/20100101 Firefox/161.0"

    private const val TAG = "NotaEngine"
    private const val EXTENSION = "nota@nota.mobile"
    /** Seconds without any sign of life: while the page loads; before a check; before concluding that it
        hung. */
    private const val STUCK = 15
    private const val QUIET = 6
    private const val DEAD = 12
    /** Seconds within which the player must appear after the API answers. */
    private const val NO_PLAYER = 25
    private const val CALL_MS = 30_000L
    /** These requests are not repeated after a break: they change the account and may
        already have been carried out. */
    private val WRITES = setOf("rate", "playlistAdd", "playlistCreate", "librarySave")
    private val main = Handler(Looper.getMainLooper())

    private var runtime: GeckoRuntime? = null
    var session: GeckoSession? = null
        private set
    private var port: WebExtension.Port? = null
    private var extension: WebExtension? = null
    private lateinit var app: Context

    private class Call(val message: JSONObject, val method: String, val done: (Boolean, Any?) -> Unit) { var sent = false }

    private var nextId = 1L
    private val pending = LinkedHashMap<Long, Call>()
    /** Volume, sound and so on: a new page receives them again. */
    private val settings = LinkedHashMap<String, Any?>()

    var status by mutableStateOf<EngineStatus>(EngineStatus.Starting)
        private set
    /** The player exists: before that nobody on the page can carry out playback commands, they are
        simply lost. */
    var playerReady = false
        private set

    private var here = ""
    /** Account sign-in is open: the page is not ours, and that is expected. */
    private var visiting = false
    /** The page process was killed while the app is in the background and nothing plays: open it
        when needed. */
    private var asleep = false
    private var silence = 0
    private var withoutPlayer = 0
    private var revivedAt = 0L

    var state = JSONObject()
        private set

    var onState: ((JSONObject) -> Unit)? = null
    var onMedia: ((String) -> Unit)? = null
    /** The player appeared (true) or vanished together with the page (false). */
    var onPlayer: ((Boolean) -> Unit)? = null

    fun start(context: Context) {
        if (session != null) return
        app = context.applicationContext
        val gecko = Gecko.runtime(app)
        runtime = gecko
        // With an equaliser or even volume the engine outputs sound with a reserve of only 6 ms, and a busy
        // phone breaks it up (bugzilla 2087144). A request above 4000 frames turns on the ordinary large
        // buffer, as for music without processing. The engine respects only a user value, so this has no
        // effect through `gecko-config.yaml`.
        GeckoPreferenceController.setGeckoPref("media.cubeb_latency_mtg_frames", 4800, GeckoPreferenceController.PREF_BRANCH_USER)
        keepAwakeInBackground()
        val settings = GeckoSessionSettings.Builder()
            .userAgentMode(GeckoSessionSettings.USER_AGENT_MODE_DESKTOP)
            .viewportMode(GeckoSessionSettings.VIEWPORT_MODE_DESKTOP)
            .suspendMediaWhenInactive(false)
            .build()
        val web = GeckoSession(settings)
        web.permissionDelegate = object : GeckoSession.PermissionDelegate {
            override fun onContentPermissionRequest(session: GeckoSession, perm: GeckoSession.PermissionDelegate.ContentPermission): GeckoResult<Int> {
                // Persistent storage: without it the engine may evict downloaded songs when
                // space runs low.
                val allowed = perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_AUDIBLE ||
                    perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE ||
                    perm.permission == GeckoSession.PermissionDelegate.PERMISSION_PERSISTENT_STORAGE
                return GeckoResult.fromValue(
                    if (allowed) GeckoSession.PermissionDelegate.ContentPermission.VALUE_ALLOW else GeckoSession.PermissionDelegate.ContentPermission.VALUE_PROMPT,
                )
            }
        }
        web.contentDelegate = object : GeckoSession.ContentDelegate {
            override fun onKill(session: GeckoSession) = gone("Android закрив сторінку")
            override fun onCrash(session: GeckoSession) = gone("сторінка впала")
        }
        web.navigationDelegate = object : GeckoSession.NavigationDelegate {
            override fun onLocationChange(session: GeckoSession, url: String?, perms: MutableList<GeckoSession.PermissionDelegate.ContentPermission>, hasUserGesture: Boolean) {
                here = url.orEmpty()
                silence = 0
            }

            override fun onLoadError(session: GeckoSession, uri: String?, error: WebRequestError): GeckoResult<String>? {
                fail(reasonOf(error), "${error.category}/${error.code} $uri")
                return null
            }
        }
        web.progressDelegate = object : GeckoSession.ProgressDelegate {
            override fun onPageStart(session: GeckoSession, url: String) { silence = 0 }
            override fun onProgressChange(session: GeckoSession, progress: Int) { silence = 0 }
        }
        session = web
        main.postDelayed(ticker, 1_000)
        open()
    }

    /** Opens the page: for the first time, after a failure or after Android closed its process. */
    private fun open() {
        val gecko = runtime ?: return
        val web = session ?: return
        asleep = false
        silence = 0
        withoutPlayer = 0
        status = EngineStatus.Starting
        if (!web.isOpen) web.open(gecko)
        web.setActive(true)
        web.setPriorityHint(GeckoSession.PRIORITY_HIGH)
        if (extension != null) return web.loadUri(HOME)
        gecko.webExtensionController.ensureBuiltIn("resource://android/assets/nota-ext/", EXTENSION).accept(
            { found ->
                if (found == null) return@accept fail(tr("Двигун Nota не ввімкнувся"), "ensureBuiltIn: null")
                extension = found
                web.webExtensionController.setMessageDelegate(found, messages, "nota")
                web.loadUri(HOME)
            },
            { error -> fail(tr("Двигун Nota не ввімкнувся"), "ensureBuiltIn: $error") },
        )
    }

    fun retry() {
        if (session == null || status == EngineStatus.Ready || visiting) return
        lost()
        open()
    }

    /** Music or data is needed, but the page was closed while nobody used it. */
    fun wake() {
        if (asleep) open()
    }

    private fun fail(reason: String, detail: String) {
        if (visiting) return
        Log.w(TAG, "$reason ($detail)")
        lost()
        status = EngineStatus.Failed(reason)
        val waiting = pending.values.toList()
        pending.clear()
        waiting.forEach { it.done(false, reason) }
    }

    /** The page is gone: the requests it did not answer will go to the next one. */
    private fun lost() {
        port = null
        state = JSONObject()
        if (!visiting) status = EngineStatus.Starting
        for ((id, call) in pending.toList()) {
            if (call.sent && call.method in WRITES) pending.remove(id)?.done?.invoke(false, tr("З'єднання обірвалося – перевір, чи дію виконано"))
            else call.sent = false
        }
        if (playerReady) {
            playerReady = false
            onPlayer?.invoke(false)
        }
    }

    private fun gone(detail: String) {
        Log.w(TAG, detail)
        val urgent = Player.wanted || Downloads.running || foreground()
        lost()
        val now = android.os.SystemClock.elapsedRealtime()
        when {
            !urgent -> asleep = true
            // Second time in a row: do not spin in circles, retries with pauses are handled
            // by `LocalBackend.recover`.
            now - revivedAt < 20_000 -> fail(tr("Android закриває YouTube Music – телефону бракує пам'яті"), detail)
            else -> { revivedAt = now; open() }
        }
    }

    private fun foreground() = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    private fun reasonOf(error: WebRequestError) = when {
        error.code == WebRequestError.ERROR_OFFLINE || !Net.online -> tr("Немає інтернету")
        error.category == WebRequestError.ERROR_CATEGORY_SECURITY -> tr("Захищене з'єднання не вдалося – перевір дату й час на телефоні")
        else -> tr("Телефон не може з'єднатися з YouTube Music")
    }

    private fun stuckReason() = when {
        !Net.online -> tr("Немає інтернету")
        here.startsWith("https://consent.") -> tr("Google просить погодитись з умовами – відкрий вхід у налаштуваннях")
        here.isNotEmpty() && here != "about:blank" && !here.startsWith(HOME) -> tr("YouTube Music просить увійти в акаунт")
        else -> tr("YouTube Music не відповідає")
    }

    // We count seconds during which the app really ran: a process put to sleep by Android does
    // not accumulate silence.
    private val ticker = object : Runnable {
        override fun run() {
            main.postDelayed(this, 1_000)
            if (visiting || asleep || status is EngineStatus.Failed) return
            silence += 1
            if (status == EngineStatus.Starting) {
                if (silence >= STUCK) fail(stuckReason(), "тиша $silence с, порт ${port != null}, $here")
                return
            }
            if (!foreground() && !Player.wanted && !Downloads.running) { silence = 0; return }
            withoutPlayer = if (playerReady) 0 else withoutPlayer + 1
            when {
                withoutPlayer >= NO_PLAYER -> fail(tr("Плеєр YouTube Music не завантажився"), here)
                silence == QUIET -> port?.postMessage(JSONObject().put("type", "ping"))
                silence >= DEAD -> gone("сторінка зависла")
            }
        }
    }

    private fun keepAwakeInBackground() {
        val restore = Runnable {
            org.mozilla.gecko.GeckoThread.onResume()
            // A paused engine goes deaf to the network: a page in the background would not
            // know that the internet went away or came back.
            org.mozilla.gecko.GeckoNetworkManager.getInstance().start(app)
            session?.setActive(true)
        }
        fun schedule() {
            for (delay in longArrayOf(0, 300, 1500, 4000)) main.postDelayed(restore, delay)
            val wasPlaying = Player.playing
            for (delay in longArrayOf(1600, 4100)) main.postDelayed({ if (wasPlaying && !Player.playing && playerReady) cmd("play") }, delay)
        }
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_PAUSE || event == Lifecycle.Event.ON_STOP) schedule()
                // We are back: find out at once whether the page is alive, not from the
                // first unanswered request.
                if (event == Lifecycle.Event.ON_START) { wake(); silence = QUIET - 1 }
            },
        )
        androidx.core.content.ContextCompat.registerReceiver(
            App.context,
            object : android.content.BroadcastReceiver() {
                override fun onReceive(context: Context, intent: android.content.Intent) = schedule()
            },
            android.content.IntentFilter(android.content.Intent.ACTION_SCREEN_OFF),
            androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED,
        )
    }

    fun detached() {
        session?.setActive(true)
    }

    private val messages = object : WebExtension.MessageDelegate {
        override fun onConnect(connected: WebExtension.Port) {
            lost()
            port = connected
            connected.setDelegate(object : WebExtension.PortDelegate {
                override fun onPortMessage(message: Any, from: WebExtension.Port) {
                    (message as? JSONObject)?.let { main.post { receive(it) } }
                }

                override fun onDisconnect(from: WebExtension.Port) {
                    if (port === from) lost()
                }
            })
            silence = 0
        }
    }

    /** The sign-in page or, with `HOME`, the return to the engine. */
    fun load(url: String) {
        visiting = url != HOME
        lost()
        if (visiting) session?.let { if (!it.isOpen) it.open(runtime ?: return); it.loadUri(url) } else open()
    }

    /** Settings are remembered for the next page; everything else makes sense only once the player exists. */
    fun cmd(action: String, value: Any? = null) {
        if (action in setOf("volume", "compressor", "eq", "crossfade")) settings[action] = value
        if (playerReady) port?.postMessage(command(action, value))
    }

    /** Actions on downloaded copies (`src/engine_offline.js`). */
    fun copies(action: String, value: Any? = null) {
        if (playerReady) port?.postMessage(command(action, value).put("type", "copies"))
    }

    private fun command(action: String, value: Any?) =
        JSONObject().put("type", "cmd").put("action", action).put("value", value ?: JSONObject.NULL)

    fun language(code: String) {
        port?.postMessage(command("lang", code))
    }

    fun rpc(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) {
        (status as? EngineStatus.Failed)?.let { return done(false, it.reason) }
        wake()
        val id = nextId++
        val call = Call(JSONObject().put("type", "rpc").put("id", id).put("method", method).put("args", args.toString()), method, done)
        pending[id] = call
        if (status == EngineStatus.Ready) send(id, call)
    }

    private fun send(id: Long, call: Call) {
        val target = port ?: return
        call.sent = true
        target.postMessage(call.message)
        // Time runs from the moment of sending: waiting for the page is limited by `STUCK`.
        main.postDelayed({ if (port === target && pending[id] === call) pending.remove(id)?.done?.invoke(false, tr("YouTube Music не відповідає")) }, CALL_MS)
    }

    private fun receive(message: JSONObject) {
        val data = message.optJSONObject("payload") ?: JSONObject()
        silence = 0
        when (message.optString("command")) {
            // The API answers before the page is even drawn: requests are sent at once.
            "engine_ready" -> if (port != null) {
                Log.i(TAG, "API готове")
                status = EngineStatus.Ready
                language(I18n.lang)
                pending.toList().forEach { (id, call) -> if (!call.sent) send(id, call) }
            }
            "engine_state" -> data.optJSONObject("state")?.let {
                state = it
                val ready = it.optBoolean("ready")
                if (ready != playerReady && port != null) {
                    playerReady = ready
                    if (ready) {
                        Log.i(TAG, "плеєр готовий")
                        settings.forEach { (action, value) -> cmd(action, value) }
                    }
                    onPlayer?.invoke(ready)
                }
                onState?.invoke(it)
            }
            "engine_media" -> onMedia?.invoke(data.optString("action"))
            "engine_downloads" -> Downloads.onPage(data)
            "engine_storage" -> Downloads.onStorage(data)
            "engine_reply" -> {
                val result = data.opt("data")
                pending.remove(data.optLong("id"))?.done?.invoke(data.optBoolean("ok"), if (result == JSONObject.NULL) null else result)
            }
        }
    }
}
