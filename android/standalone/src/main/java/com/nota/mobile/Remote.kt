package com.nota.mobile

import android.util.Log
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.Executors

/** The PC answered 401: the key of this phone was revoked on the PC. */
class Unpaired : IOException(tr("ПК відключив цей телефон – підключись знову в «Де грати»"))

class Remote(
    private val pc: Transfer.Pc,
    private val onEvent: (String, String) -> Unit,
    private val onUnpaired: () -> Unit,
    private val onUnreachable: () -> Unit,
) {
    private val io = Executors.newSingleThreadExecutor()
    private val sse = Executors.newSingleThreadExecutor()
    @Volatile private var running = true
    @Volatile private var stream: HttpURLConnection? = null
    @Volatile private var quick = false

    fun reconnect() {
        quick = true
        stream?.disconnect()
    }

    fun start() {
        sse.execute { listen() }
    }

    fun stop() {
        running = false
        stream?.disconnect()
        io.shutdownNow()
        sse.shutdownNow()
    }

    private fun unpaired() {
        if (!running) return
        stop()
        onUnpaired()
    }

    /** The PC is unreachable (not 401): a temporary loss of connection, the pairing is NOT broken. */
    private fun unreachable() {
        if (!running) return
        stop()
        onUnreachable()
    }

    fun invoke(command: String, args: JSONObject, done: (Boolean, Any?) -> Unit, post: (Runnable) -> Unit) {
        io.execute {
            val result = runCatching { request(command, args) }
            if (result.exceptionOrNull() is Unpaired) unpaired()
            post(Runnable {
                result.fold(
                    onSuccess = { done(true, it) },
                    onFailure = { done(false, it.message ?: tr("немає зв'язку з ПК")) },
                )
            })
        }
    }

    private fun request(command: String, args: JSONObject): Any? {
        val connection = Transfer.open("${pc.base}/api/$command")
        return try {
            connection.requestMethod = "POST"
            connection.connectTimeout = 3000
            connection.readTimeout = 8000
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/json")
            connection.setRequestProperty("Cookie", "${Transfer.COOKIE}=${pc.token}")
            connection.outputStream.use { it.write(args.toString().toByteArray()) }
            val code = connection.responseCode
            if (code == 401) throw Unpaired()
            val body = (if (code == 200) connection.inputStream else connection.errorStream)
                ?.bufferedReader()?.use { it.readText() } ?: ""
            val json = if (body.isEmpty()) JSONObject() else JSONObject(body)
            if (code != 200) throw IOException(json.optString("error", tr("ПК відповів {code}", "code" to code)))
            if (json.isNull("data")) null else json.opt("data")
        } finally {
            connection.disconnect()
        }
    }

    /** Reconnecting with a short pause. On 401 the pairing is broken (`onUnpaired`). On lasting
     * unreachability (not 401) – the PC did not answer before the deadline on start, or several
     * attempts in a row failed after a break – a soft fallback to local mode (`onUnreachable`),
     * the pairing is kept. */
    private fun listen() {
        var everConnected = false
        var pause = 500L
        var failures = 0
        val startedAt = System.currentTimeMillis()
        while (running) {
            var opened = false
            try {
                if (everConnected) snapshot()
                read { opened = true; everConnected = true; pause = 500L; failures = 0 }
            } catch (_: Unpaired) {
                unpaired()
                return
            } catch (e: Exception) {
                if (running) Log.w("Nota", "пульт: зв'язок з ПК перервався", e)
            }
            if (!running) return
            if (!opened) failures++
            val startupDead = !everConnected && System.currentTimeMillis() - startedAt > 4_000
            if (startupDead || (everConnected && failures >= 2)) {
                unreachable()
                return
            }
            if (quick) {
                quick = false
                pause = 500L
            } else {
                try { Thread.sleep(pause) } catch (_: InterruptedException) { return }
                pause = (pause * 2).coerceAtMost(5_000L)
            }
        }
    }

    /** Nota 0.5.7 and older send the heartbeat every 15 s, not every 3 s. */
    private var patience = 6_000

    private fun read(onOpen: () -> Unit) {
        var pulsed = false
        val connection = Transfer.open("${pc.base}/api/events")
        stream = connection
        try {
            connection.connectTimeout = 2500
            // A short readTimeout + the server heartbeat (keep-alive ~3 s) → a "dead" PC is
            // caught within seconds.
            connection.readTimeout = patience
            connection.setRequestProperty("Cookie", "${Transfer.COOKIE}=${pc.token}")
            connection.setRequestProperty("Accept", "text/event-stream")
            when (val code = connection.responseCode) {
                200 -> onOpen()
                401 -> throw Unpaired()
                else -> throw IOException(tr("ПК відповів {code}", "code" to code))
            }
            connection.inputStream.bufferedReader().use { reader ->
                while (running) {
                    val line = reader.readLine() ?: return
                    if (line.startsWith(":")) pulsed = true
                    if (!line.startsWith("data:")) continue
                    emitEnvelope(line.removePrefix("data:").trim())
                }
            }
        } catch (e: java.net.SocketTimeoutException) {
            if (!pulsed) patience = 20_000
            throw e
        } finally {
            stream = null
            connection.disconnect()
        }
    }

    private fun snapshot() {
        val data = request("get_snapshot", JSONObject()) as? JSONObject ?: return
        data.optJSONObject("queue")?.let { onEvent("queue", it.toString()) }
        data.optJSONObject("player")?.let { onEvent("player-state", it.toString()) }
        data.optJSONObject("lyrics")?.let { onEvent("lyrics", it.toString()) }
    }

    private fun emitEnvelope(json: String) {
        val envelope = runCatching { JSONObject(json) }.getOrNull() ?: return
        val event = envelope.optString("event")
        val payload = envelope.opt("payload") ?: return
        if (event.isNotEmpty()) onEvent(event, payload.toString())
    }
}
