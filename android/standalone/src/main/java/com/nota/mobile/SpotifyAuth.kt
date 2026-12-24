package com.nota.mobile

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URL
import java.net.URLEncoder
import java.security.KeyStore
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.concurrent.thread

enum class Trouble { Offline, SignedOut, Cancelled, Port, ClientId, Refused, Premium, Blocked, Limited, NotFound, Restricted, Server, Drm, Player, Silent }

class SpotifyFault(val trouble: Trouble, val wait: Long = 0) : Exception(
    when (trouble) {
        Trouble.Offline -> tr("Немає зв'язку зі Spotify")
        Trouble.SignedOut -> tr("Вхід у Spotify більше не діє – увійди ще раз")
        Trouble.Cancelled -> tr("Вхід не завершено")
        Trouble.Port -> tr("Телефон не дав прийняти відповідь Spotify – спробуй ще раз")
        Trouble.ClientId -> tr("Spotify не знає такого Client ID – перевір його в Dashboard")
        Trouble.Refused -> tr("Spotify відмовив. Перевір Client ID і Redirect URI в Dashboard")
        Trouble.Premium -> tr("Spotify дає звук іншим програмам лише з Premium")
        Trouble.Blocked -> tr("Spotify не пускає цей акаунт: додай його пошту в Dashboard → User Management")
        Trouble.Limited -> tr("Ліміт запитів Spotify вичерпано – спробуй через {n} с", "n" to wait)
        Trouble.NotFound -> tr("Spotify такого не знайшов")
        Trouble.Restricted -> tr("Spotify не дає грати цей трек")
        Trouble.Server -> tr("Spotify тимчасово не відповідає")
        Trouble.Drm -> tr("Цей телефон не ввімкнув захищений звук Spotify")
        Trouble.Player -> tr("Плеєр Spotify не під'єднався")
        Trouble.Silent -> tr("Spotify прийняв команду, але звуку нема")
    },
)

internal class Reply(val code: Int, val body: String, val wait: Long)

/** Blocks the thread: call only from `Dispatchers.IO`. */
internal fun http(method: String, url: String, headers: Map<String, String>, body: ByteArray?): Reply = try {
    val link = URL(url).openConnection() as HttpURLConnection
    try {
        link.requestMethod = method
        link.connectTimeout = 15_000
        link.readTimeout = 20_000
        headers.forEach(link::setRequestProperty)
        if (body != null) {
            link.doOutput = true
            link.setFixedLengthStreamingMode(body.size)
            link.outputStream.use { it.write(body) }
        }
        val code = link.responseCode
        val text = (if (code >= 400) link.errorStream else link.inputStream)?.use { it.readBytes().toString(Charsets.UTF_8) }.orEmpty()
        Reply(code, text, link.getHeaderField("Retry-After")?.toLongOrNull() ?: 5)
    } finally {
        link.disconnect()
    }
} catch (e: IOException) {
    SpotifyLog.add("мережа: ${e.javaClass.simpleName}")
    throw SpotifyFault(Trouble.Offline)
}

/**
 * Spotify sign-in: Authorization Code + PKCE with the user's own Client ID, without a client secret, in the
 * phone's browser. The answer is caught by 127.0.0.1. The refresh token is encrypted with a key from Android
 * Keystore and stored where backups do not reach.
 */
object SpotifyAuth {
    const val REDIRECT = "http://127.0.0.1:8898/callback"
    private const val AUTHORIZE = "https://accounts.spotify.com/authorize"
    private const val TOKEN = "https://accounts.spotify.com/api/token"
    private const val SCOPES = "streaming user-read-email user-read-private user-modify-playback-state user-library-read"
    private const val KEY = "nota-spotify"
    private const val WAIT = 300_000L

    private class Session(val client: String, var refresh: String, var access: String = "", var until: Long = 0)

    private var session: Session? = null
    private val lock = Mutex()
    private var restored = false

    /** Name in Spotify; `null` – not signed in. */
    var name by mutableStateOf<String?>(null)
        private set

    private val file get() = File(App.context.noBackupFilesDir, "spotify.bin")

    fun restore() {
        if (restored) return
        restored = true
        if (!file.exists()) return
        runCatching { JSONObject(open(file.readBytes())) }
            .onSuccess {
                session = Session(it.getString("client"), it.getString("refresh"))
                name = it.optString("name")
            }
            .onFailure {
                SpotifyLog.add("збережений вхід не читається: ${it.javaClass.simpleName}")
                file.delete()
            }
    }

    private fun save(session: Session, name: String) {
        val data = JSONObject().put("client", session.client).put("refresh", session.refresh).put("name", name)
        file.writeBytes(seal(data.toString()))
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    private fun seal(text: String): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        return byteArrayOf(cipher.iv.size.toByte()) + cipher.iv + cipher.doFinal(text.toByteArray())
    }

    private fun open(data: ByteArray): String {
        val size = data[0].toInt()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 1, size)) }
        return cipher.doFinal(data, 1 + size, data.size - 1 - size).toString(Charsets.UTF_8)
    }

    private fun random(bytes: Int) = encode(ByteArray(bytes).also(SecureRandom()::nextBytes))
    private fun encode(bytes: ByteArray) = Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    internal fun challenge(verifier: String) = encode(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))

    private fun form(vararg pairs: Pair<String, String>) = pairs.joinToString("&") { (key, value) -> "$key=${URLEncoder.encode(value, "UTF-8")}" }

    internal fun page(client: String, redirect: String, state: String, challenge: String) = "$AUTHORIZE?" + form(
        "client_id" to client, "response_type" to "code", "redirect_uri" to redirect, "scope" to SCOPES,
        "state" to state, "code_challenge_method" to "S256", "code_challenge" to challenge,
    )

    internal sealed interface Answer {
        data class Code(val code: String) : Answer
        /** Refused: the sign-in is over. */
        data object Denied : Answer
        /** Not an answer to our request: keep waiting. */
        data object Foreign : Answer
    }

    /** `target` – the path from the browser request. */
    internal fun answer(target: String, state: String): Answer {
        if (!target.startsWith("/callback?")) return Answer.Foreign
        val uri = Uri.parse("http://127.0.0.1$target")
        if (uri.getQueryParameter("state") != state) return Answer.Foreign
        val code = uri.getQueryParameter("code").orEmpty()
        return if (code.isEmpty() || uri.getQueryParameter("error") != null) Answer.Denied else Answer.Code(code)
    }

    private fun serve(socket: Socket, state: String, done: CompletableDeferred<String>) = socket.use {
        it.soTimeout = 5_000
        val line = it.getInputStream().bufferedReader(Charsets.ISO_8859_1).readLine().orEmpty()
        val answer = answer(line.removePrefix("GET ").substringBefore(' '), state)
        val (status, text) = when (answer) {
            is Answer.Code -> "200 OK" to tr("Готово. Повертайся в Nota.")
            Answer.Denied -> "200 OK" to tr("Spotify не завершив вхід. Повернись у Nota й спробуй ще раз.")
            Answer.Foreign -> "404 Not Found" to ""
        }
        val back = if (answer == Answer.Foreign) "" else "<p><a style=\"color:#d0bcff\" href=\"nota-spotify://open\">${tr("Відкрити Nota")}</a>"
        val body = "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Nota</title><body style=\"font:20px system-ui;background:#141218;color:#e6e0e9;text-align:center;padding:30vh 24px\"><p>$text$back".toByteArray()
        it.getOutputStream().write("HTTP/1.1 $status\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: ${body.size}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\r\n".toByteArray() + body)
        it.getOutputStream().flush()
        when (answer) {
            is Answer.Code -> done.complete(answer.code)
            Answer.Denied -> done.completeExceptionally(SpotifyFault(Trouble.Cancelled))
            Answer.Foreign -> false
        }
    }

    private fun listen(): ServerSocket {
        val home = InetAddress.getByName("127.0.0.1")
        // For PKCE Spotify accepts any port on 127.0.0.1 with the same path.
        return try { ServerSocket(8898, 8, home) } catch (_: IOException) {
            try { ServerSocket(0, 8, home) } catch (_: IOException) { throw SpotifyFault(Trouble.Port) }
        }
    }

    private suspend fun signIn(context: Context, client: String) {
        val verifier = random(48)
        val state = random(24)
        val server = withContext(Dispatchers.IO) { listen() }
        val redirect = "http://127.0.0.1:${server.localPort}/callback"
        SpotifyLog.add("вхід: чекаю на 127.0.0.1:${server.localPort}")
        val code = try {
            val done = CompletableDeferred<String>()
            // The browser also opens spare connections: each gets its own thread.
            thread(isDaemon = true) { runCatching { while (true) server.accept().let { socket -> thread(isDaemon = true) { runCatching { serve(socket, state, done) } } } } }
            try {
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(page(client, redirect, state, challenge(verifier)))).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            } catch (_: ActivityNotFoundException) {
                SpotifyLog.add("вхід: нема браузера")
                throw SpotifyFault(Trouble.Cancelled)
            }
            withTimeout(WAIT) { done.await() }
        } catch (_: TimeoutCancellationException) {
            throw SpotifyFault(Trouble.Cancelled)
        } finally {
            withContext(kotlinx.coroutines.NonCancellable + Dispatchers.IO) { server.close() }
        }
        SpotifyLog.add("вхід: браузер повернувся з дозволом")
        val tokens = tokens(false, "grant_type" to "authorization_code", "code" to code, "redirect_uri" to redirect, "client_id" to client, "code_verifier" to verifier)
        val fresh = Session(client, tokens.optString("refresh_token").ifEmpty { throw SpotifyFault(Trouble.Refused) }, tokens.getString("access_token"), expiry(tokens))
        lock.withLock { session = fresh }
        val known = try { SpotifyApi.profile() } catch (e: SpotifyFault) { lock.withLock { session = null }; throw e }
        withContext(Dispatchers.IO) { save(fresh, known) }
        name = known
        SpotifyLog.add("вхід: готово")
    }

    private fun expiry(tokens: JSONObject) = System.currentTimeMillis() + (tokens.optLong("expires_in", 3600) - 60) * 1000

    private suspend fun tokens(refreshing: Boolean, vararg fields: Pair<String, String>): JSONObject {
        val reply = withContext(Dispatchers.IO) {
            http("POST", TOKEN, mapOf("Content-Type" to "application/x-www-form-urlencoded"), form(*fields).toByteArray())
        }
        if (reply.code == 200) return JSONObject(reply.body)
        val error = runCatching { JSONObject(reply.body).optString("error") }.getOrDefault("")
        SpotifyLog.add("токен не видано: HTTP ${reply.code} $error")
        throw SpotifyFault(refusal(reply.code, error, refreshing), reply.wait)
    }

    /** Only `invalid_grant` on refresh ends the session: a network or server failure leaves the saved
        sign-in alone. */
    internal fun refusal(code: Int, error: String, refreshing: Boolean) = when {
        error == "invalid_grant" && refreshing -> Trouble.SignedOut
        error == "invalid_client" -> Trouble.ClientId
        code == 429 -> Trouble.Limited
        code >= 500 -> Trouble.Server
        else -> Trouble.Refused
    }

    /** A valid token. `rejected` – the one Spotify has just refused. */
    suspend fun token(rejected: String? = null): String = lock.withLock {
        val now = session ?: throw SpotifyFault(Trouble.SignedOut)
        if (now.access.isNotEmpty() && now.access != rejected && now.until > System.currentTimeMillis()) return now.access
        val tokens = try {
            tokens(true, "grant_type" to "refresh_token", "refresh_token" to now.refresh, "client_id" to now.client)
        } catch (e: SpotifyFault) {
            if (e.trouble == Trouble.SignedOut) withContext(Dispatchers.Main) { forget() }
            throw e
        }
        now.access = tokens.getString("access_token")
        now.until = expiry(tokens)
        val refresh = tokens.optString("refresh_token")
        if (refresh.isNotEmpty() && refresh != now.refresh) {
            now.refresh = refresh
            withContext(Dispatchers.IO) { save(now, name.orEmpty()) }
        }
        now.access
    }

    /** Sign-in is in progress; a refusal stays here until the next attempt. */
    var signing by mutableStateOf<Job?>(null)
        private set
    var refusal by mutableStateOf<String?>(null)
        private set

    fun begin(context: Context, client: String) {
        if (signing != null) return
        refusal = null
        // While the browser is open Android could put the app to sleep, and nobody would receive
        // Spotify's answer.
        SpotifyService.start(context)
        signing = uiScope.launch {
            try {
                signIn(context, client)
            } catch (e: SpotifyFault) {
                SpotifyLog.add("вхід не вдався: ${e.message}")
                refusal = e.message
            } finally {
                signing = null
                if (SpotifyPlayer.current == null) SpotifyService.stop(context)
            }
        }
    }

    private fun forget() {
        session = null
        name = null
        file.delete()
    }

    fun signOut() {
        forget()
        SpotifyLog.add("вихід")
    }
}
