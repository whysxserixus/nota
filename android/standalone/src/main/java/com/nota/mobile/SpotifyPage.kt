package com.nota.mobile

import android.os.Handler
import android.os.Looper
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSessionSettings
import java.io.DataInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.SecureRandom
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Page for `player.js`: Widevine works only on a secure address, and 127.0.0.1 counts as one. The address is
 * different and random every time, so other apps on the phone can neither take the token nor give commands.
 */
internal class SpotifySite(private val script: ByteArray, private val token: suspend (rejected: Boolean) -> String, private val event: (String, Any?) -> Unit) {
    private val server = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
    private val home = "/" + ByteArray(24).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) } + "/"
    private val commands = LinkedBlockingQueue<JSONArray>()
    val url = "http://127.0.0.1:${server.localPort}$home"

    init {
        thread(isDaemon = true, name = "spotify-site") { runCatching { while (true) server.accept().let { socket -> thread(isDaemon = true) { runCatching { serve(socket) } } } } }
    }

    fun cmd(action: String, value: Any?) { commands.put(JSONArray().put(action).put(value ?: JSONObject.NULL)) }

    fun close() = server.close()

    private fun serve(open: Socket) = open.use { socket ->
        socket.soTimeout = 10_000
        val input = DataInputStream(socket.getInputStream().buffered())
        val head = StringBuilder()
        while (!head.endsWith("\r\n\r\n") && head.length < 16_384) head.append(input.read().also { if (it < 0) return@use }.toChar())
        val (method, target) = head.lineSequence().first().split(' ')
        val length = Regex("(?i)\\r\\ncontent-length: *(\\d+)").find(head)?.groupValues?.get(1)?.toInt() ?: 0
        if (length > 1_000_000) return@use
        val body = ByteArray(length).also(input::readFully)
        val path = target.takeIf { it.startsWith(home) }?.removePrefix(home)
        val reply: Pair<String, ByteArray>? = when {
            path == null -> null
            method == "POST" && path == "event" -> {
                JSONArray(body.toString(Charsets.UTF_8)).let { event(it.getString(0), it.opt(1).takeIf { data -> data != JSONObject.NULL }) }
                "text/plain" to ByteArray(0)
            }
            path == "" -> "text/html" to "<!doctype html><meta charset=utf-8><title>Nota</title><body><script src=player.js></script>".toByteArray()
            path == "player.js" -> "text/javascript" to script
            path == "next" -> "application/json" to next().toString().toByteArray()
            path.startsWith("token") -> runCatching { runBlocking { token(path.endsWith("?rejected")) } }.getOrNull()?.let { "text/plain" to it.toByteArray() }
            else -> null
        }
        val (type, data) = reply ?: ("text/plain" to ByteArray(0))
        val out = socket.getOutputStream()
        out.write("HTTP/1.1 ${if (reply == null) "404 Not Found" else "200 OK"}\r\nContent-Type: $type; charset=utf-8\r\nContent-Length: ${data.size}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n".toByteArray() + data)
        out.flush()
    }

    /** Waits up to 20 s for a command, so that the page does not ask every second. */
    private fun next(): JSONArray {
        val list = JSONArray()
        commands.poll(20, TimeUnit.SECONDS)?.let(list::put)
        while (true) list.put(commands.poll() ?: return list)
    }
}

/** The Spotify player in its own hidden GeckoView page. Everything here runs on the main thread. */
object SpotifyPage {
    private const val READY_MS = 30_000L
    private val main = Handler(Looper.getMainLooper())

    // The strong reference is required: without it the garbage collector closes the session
    // within half a minute.
    private var session: GeckoSession? = null
    private var site: SpotifySite? = null
    private var device: String? = null
    private var opening: CompletableDeferred<String>? = null
    private var given = ""
    /** The token the player rejected: the next page must get a new one. */
    private var refused: String? = null
    private val turn = Mutex()

    var onState: ((JSONObject?) -> Unit)? = null
    /** The player is gone: the page was killed or Spotify lost the device. */
    var onGone: (() -> Unit)? = null

    val ready get() = device != null

    /** Device id for the Web API; opens the page and waits for the SDK if needed. */
    suspend fun connect(): String = turn.withLock {
        device?.let { return it }
        var fault = SpotifyFault(Trouble.Player)
        for (attempt in 0..2) {
            val wait = opening?.takeIf { attempt == 0 && session != null && !it.isCompleted } ?: open(desktop = attempt == 1)
            try {
                return withTimeout(READY_MS) { wait.await() }
            } catch (_: TimeoutCancellationException) {
                SpotifyLog.add("плеєр не озвався за ${READY_MS / 1000} с")
            } catch (e: SpotifyFault) {
                fault = e
                if (e.trouble in setOf(Trouble.Premium, Trouble.SignedOut)) { close(); throw e }
            }
            close()
            delay(1_000L * (attempt + 1))
        }
        throw fault
    }

    private fun open(desktop: Boolean): CompletableDeferred<String> {
        close()
        SpotifyLog.add("відкриваю плеєр (${if (desktop) "настільна" else "мобільна"} сторінка)")
        val wait = CompletableDeferred<String>()
        opening = wait
        val script = App.context.assets.open("nota-spotify/player.js").use { it.readBytes() }
        lateinit var made: SpotifySite
        made = SpotifySite(script, { rejected -> SpotifyAuth.token(if (rejected) given else refused).also { given = it } }) { kind, data ->
            main.post { if (site === made) heard(kind, data) }
        }
        site = made
        val web = GeckoSession(
            GeckoSessionSettings.Builder()
                .contextId("spotify")
                .userAgentMode(if (desktop) GeckoSessionSettings.USER_AGENT_MODE_DESKTOP else GeckoSessionSettings.USER_AGENT_MODE_MOBILE)
                .suspendMediaWhenInactive(false)
                .build(),
        )
        web.permissionDelegate = object : GeckoSession.PermissionDelegate {
            override fun onContentPermissionRequest(session: GeckoSession, perm: GeckoSession.PermissionDelegate.ContentPermission): GeckoResult<Int> {
                val sound = perm.permission in setOf(
                    GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_AUDIBLE, GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE,
                    GeckoSession.PermissionDelegate.PERMISSION_MEDIA_KEY_SYSTEM_ACCESS,
                )
                return GeckoResult.fromValue(if (sound) GeckoSession.PermissionDelegate.ContentPermission.VALUE_ALLOW else GeckoSession.PermissionDelegate.ContentPermission.VALUE_DENY)
            }
        }
        web.contentDelegate = object : GeckoSession.ContentDelegate {
            override fun onKill(session: GeckoSession) = died(session, "Android закрив сторінку плеєра")
            override fun onCrash(session: GeckoSession) = died(session, "сторінка плеєра впала")
        }
        session = web
        web.open(Gecko.runtime(App.context))
        web.setActive(true)
        web.setPriorityHint(GeckoSession.PRIORITY_HIGH)
        web.loadUri(made.url)
        return wait
    }

    private fun died(web: GeckoSession, why: String) {
        if (web !== session) return
        SpotifyLog.add(why)
        val waiting = opening
        close()
        waiting?.completeExceptionally(SpotifyFault(Trouble.Player))
        onGone?.invoke()
    }

    fun close() {
        device = null
        opening = null
        site?.close()
        site = null
        session?.close()
        session = null
    }

    fun cmd(action: String, value: Any? = null) { site?.cmd(action, value) }

    /** The app is in the background or the screen went off: the engine must not fall asleep with it. */
    fun keepAwake() {
        for (wait in longArrayOf(0, 300, 1_500, 4_000)) main.postDelayed({
            session?.let { org.mozilla.gecko.GeckoThread.onResume(); it.setActive(true) }
        }, wait)
    }

    private fun heard(kind: String, data: Any?) {
        when (kind) {
            "ready" -> {
                SpotifyLog.add("плеєр під'єднано")
                device = data as? String ?: return
                opening?.complete(data)
            }
            "not_ready" -> {
                SpotifyLog.add("Spotify втратив плеєр")
                device = null
                // The SDK usually comes back by itself; if not, connect again.
                val web = session
                main.postDelayed({ if (web != null && web === session && device == null) { close(); onGone?.invoke() } }, 10_000)
            }
            "drm" -> SpotifyLog.add("Widevine: $data")
            "state" -> onState?.invoke(data as? JSONObject)
            "error" -> {
                val code = (data as? JSONObject)?.optString("code").orEmpty()
                SpotifyLog.add("плеєр, $code: ${(data as? JSONObject)?.optString("message").orEmpty()}")
                if (code == "authentication") refused = given
                val trouble = when (code) {
                    "account" -> Trouble.Premium
                    "initialization" -> Trouble.Drm
                    "script" -> Trouble.Offline
                    // The track did not start: if there is still no sound, the queue will
                    // notice.
                    "playback", "autoplay", "command" -> return
                    else -> if (SpotifyAuth.name == null) Trouble.SignedOut else Trouble.Player
                }
                opening?.completeExceptionally(SpotifyFault(trouble))
            }
        }
    }
}
