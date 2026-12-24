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
import org.mozilla.geckoview.GeckoRuntimeSettings
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.WebExtension
import org.mozilla.geckoview.WebRequestError

sealed interface EngineStatus {
    data object Starting : EngineStatus
    /** API сторінки відповідає; плеєр на ній з'являється трохи згодом (`Engine.playerReady`). */
    data object Ready : EngineStatus
    data class Failed(val reason: String) : EngineStatus
}

/**
 * music.youtube.com у схованому GeckoView. Сторінка може не завантажитись (телефон без мережі), Android може вбити її
 * процес, вона може зависнути. Тут це помічають за лічені секунди: сторінку відкриваємо знову, а запити, які чекали,
 * надсилаємо ще раз. Повтори після `Failed` веде `LocalBackend.recover`.
 */
@SuppressLint("StaticFieldLeak")
object Engine {
    const val HOME = "https://music.youtube.com/"
    const val LOGIN = "https://accounts.google.com/ServiceLogin?service=youtube&ltmpl=music&continue=https%3A%2F%2Fmusic.youtube.com%2F"
    const val userAgent = "Mozilla/5.0 (X11; Linux x86_64; rv:161.0) Gecko/20100101 Firefox/161.0"

    private const val TAG = "NotaEngine"
    private const val EXTENSION = "nota@nota.mobile"
    /** Секунд без жодної ознаки життя: поки сторінка вантажиться; до перевірки; до висновку, що вона зависла. */
    private const val STUCK = 15
    private const val QUIET = 6
    private const val DEAD = 12
    /** Секунд, за які після відповіді API має з'явитися плеєр. */
    private const val NO_PLAYER = 25
    private const val CALL_MS = 30_000L
    /** Після обриву ці запити не повторюємо: вони міняють акаунт і могли вже виконатись. */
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
    /** Гучність, звук тощо: нова сторінка отримує їх знову. */
    private val settings = LinkedHashMap<String, Any?>()

    var status by mutableStateOf<EngineStatus>(EngineStatus.Starting)
        private set
    /** Плеєр уже є: до цього команди відтворення на сторінці нікому виконати, вони просто губляться. */
    var playerReady = false
        private set

    private var here = ""
    /** Відкрито вхід в акаунт: сторінка не наша, і так має бути. */
    private var visiting = false
    /** Процес сторінки вбито, поки застосунок у фоні й нічого не грає: відкриємо, коли знадобиться. */
    private var asleep = false
    private var silence = 0
    private var withoutPlayer = 0
    private var revivedAt = 0L

    var state = JSONObject()
        private set

    var onState: ((JSONObject) -> Unit)? = null
    var onMedia: ((String) -> Unit)? = null
    /** Плеєр з'явився (true) або зник разом зі сторінкою (false). */
    var onPlayer: ((Boolean) -> Unit)? = null

    fun start(context: Context) {
        if (session != null) return
        app = context.applicationContext
        val config = java.io.File(app.filesDir, "gecko-config.yaml").apply {
            writeText(
                """
                prefs:
                  media.autoplay.default: 0
                  media.autoplay.blocking_policy: 0
                  media.autoplay.block-webaudio: false
                """.trimIndent() + "\n",
            )
        }
        val gecko = GeckoRuntime.create(
            app,
            GeckoRuntimeSettings.Builder()
                .configFilePath(config.absolutePath)
                .consoleOutput(BuildConfig.DEBUG)
                .remoteDebuggingEnabled(BuildConfig.DEBUG)
                .build(),
        )
        runtime = gecko
        // Звук з еквалайзером чи рівною гучністю рушій віддає з запасом лише 6 мс, і зайнятий телефон рве його
        // (bugzilla 2087144). Запит понад 4000 кадрів вмикає звичайний великий буфер, як у музики без обробки.
        // Рушій зважає лише на значення користувача, тож через `gecko-config.yaml` це не діє.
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
                // Постійне сховище: без нього рушій може викинути завантажені пісні, коли бракує місця.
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

    /** Відкриває сторінку: вперше, після збою чи після того, як Android закрив її процес. */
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

    /** Знадобилась музика чи дані, а сторінку закрито, поки нею не користувались. */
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

    /** Сторінки більше нема: запити, на які вона не відповіла, підуть у наступну. */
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
            // Удруге поспіль: не крутимо по колу, повтори з паузами веде `LocalBackend.recover`.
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

    // Рахуємо секунди, які застосунок справді працював: приспаний Android процес тиші не накопичує.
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
            // Рушій на паузі глухне до мережі: сторінка у фоні не знала б, що інтернет зник чи повернувся.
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
                // Повернулись: чи жива сторінка, дізнаємось одразу, а не з першого запиту без відповіді.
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

    /** Сторінка входу або, з `HOME`, повернення до двигуна. */
    fun load(url: String) {
        visiting = url != HOME
        lost()
        if (visiting) session?.let { if (!it.isOpen) it.open(runtime ?: return); it.loadUri(url) } else open()
    }

    /** Налаштування пам'ятаємо для наступної сторінки; решта має сенс, лише коли плеєр уже є. */
    fun cmd(action: String, value: Any? = null) {
        if (action in setOf("volume", "compressor", "eq", "crossfade")) settings[action] = value
        if (playerReady) port?.postMessage(command(action, value))
    }

    /** Дії із завантаженими копіями (`src/engine_offline.js`). */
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
        // Час іде від надсилання: очікування сторінки обмежує `STUCK`.
        main.postDelayed({ if (port === target && pending[id] === call) pending.remove(id)?.done?.invoke(false, tr("YouTube Music не відповідає")) }, CALL_MS)
    }

    private fun receive(message: JSONObject) {
        val data = message.optJSONObject("payload") ?: JSONObject()
        silence = 0
        when (message.optString("command")) {
            // API відповідає ще до того, як сторінка намалюється: запити шлемо одразу.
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
