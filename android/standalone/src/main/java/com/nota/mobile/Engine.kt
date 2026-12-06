package com.nota.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.WebExtension

@SuppressLint("StaticFieldLeak")
object Engine {
    const val HOME = "https://music.youtube.com/"
    const val LOGIN = "https://accounts.google.com/ServiceLogin?service=youtube&ltmpl=music&continue=https%3A%2F%2Fmusic.youtube.com%2F"
    const val userAgent = "Mozilla/5.0 (X11; Linux x86_64; rv:161.0) Gecko/20100101 Firefox/161.0"

    private const val TAG = "NotaEngine"
    private val main = Handler(Looper.getMainLooper())

    private var runtime: GeckoRuntime? = null
    var session: GeckoSession? = null
        private set
    private var port: WebExtension.Port? = null
    private val queued = ArrayList<JSONObject>()

    private var nextId = 1L
    private val pending = HashMap<Long, (Boolean, Any?) -> Unit>()

    var state = JSONObject()
        private set

    var onState: ((JSONObject) -> Unit)? = null
    var onMedia: ((String) -> Unit)? = null

    fun start(context: Context) {
        if (session != null) return
        val app = context.applicationContext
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
        keepAwakeInBackground()
        val settings = GeckoSessionSettings.Builder()
            .userAgentMode(GeckoSessionSettings.USER_AGENT_MODE_DESKTOP)
            .viewportMode(GeckoSessionSettings.VIEWPORT_MODE_DESKTOP)
            .suspendMediaWhenInactive(false)
            .build()
        val web = GeckoSession(settings)
        web.permissionDelegate = object : GeckoSession.PermissionDelegate {
            override fun onContentPermissionRequest(session: GeckoSession, perm: GeckoSession.PermissionDelegate.ContentPermission): GeckoResult<Int> {
                val autoplay = perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_AUDIBLE ||
                    perm.permission == GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE
                return GeckoResult.fromValue(
                    if (autoplay) GeckoSession.PermissionDelegate.ContentPermission.VALUE_ALLOW else GeckoSession.PermissionDelegate.ContentPermission.VALUE_PROMPT,
                )
            }
        }
        web.open(gecko)
        web.setActive(true)
        web.setPriorityHint(GeckoSession.PRIORITY_HIGH)
        session = web
        gecko.webExtensionController.ensureBuiltIn("resource://android/assets/nota-ext/", "nota@nota.mobile").accept(
            { extension ->
                if (extension == null) return@accept
                web.webExtensionController.setMessageDelegate(extension, messages, "nota")
                web.loadUri(HOME)
            },
            { error -> Log.e(TAG, "Nota extension failed to connect", error) },
        )
    }

    private fun keepAwakeInBackground() {
        val restore = Runnable {
            org.mozilla.gecko.GeckoThread.onResume()
            session?.setActive(true)
        }
        fun schedule() {
            for (delay in longArrayOf(0, 300, 1500, 4000)) main.postDelayed(restore, delay)
            val wasPlaying = Player.playing
            for (delay in longArrayOf(1600, 4100)) main.postDelayed({ if (wasPlaying && !Player.playing && Player.current != null) cmd("play") }, delay)
        }
        androidx.lifecycle.ProcessLifecycleOwner.get().lifecycle.addObserver(
            androidx.lifecycle.LifecycleEventObserver { _, event ->
                if (event == androidx.lifecycle.Lifecycle.Event.ON_PAUSE || event == androidx.lifecycle.Lifecycle.Event.ON_STOP) schedule()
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
            port = connected
            connected.setDelegate(object : WebExtension.PortDelegate {
                override fun onPortMessage(message: Any, from: WebExtension.Port) {
                    (message as? JSONObject)?.let { main.post { receive(it) } }
                }

                override fun onDisconnect(from: WebExtension.Port) {
                    if (port === from) port = null
                }
            })
            val waiting = queued.toList()
            queued.clear()
            waiting.forEach { connected.postMessage(it) }
            language(I18n.lang)
        }
    }

    fun load(url: String) {
        session?.loadUri(url)
    }

    fun cmd(action: String, value: Any? = null) {
        send(JSONObject().put("type", "cmd").put("action", action).put("value", value ?: JSONObject.NULL))
    }

    fun language(code: String) = cmd("lang", code)

    fun rpc(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) {
        val id = nextId++
        pending[id] = done
        send(JSONObject().put("type", "rpc").put("id", id).put("method", method).put("args", args.toString()))
        main.postDelayed({ pending.remove(id)?.invoke(false, tr("YouTube Music не відповідає")) }, 30_000)
    }

    private fun send(message: JSONObject) = main.post {
        val target = port
        if (target != null) target.postMessage(message) else queued.add(message)
    }

    private fun receive(message: JSONObject) {
        val data = message.optJSONObject("payload") ?: JSONObject()
        when (message.optString("command")) {
            "engine_state" -> data.optJSONObject("state")?.let {
                state = it
                onState?.invoke(it)
            }
            "engine_media" -> onMedia?.invoke(data.optString("action"))
            "engine_reply" -> {
                val result = data.opt("data")
                pending.remove(data.optLong("id"))?.invoke(data.optBoolean("ok"), if (result == JSONObject.NULL) null else result)
            }
        }
    }
}
