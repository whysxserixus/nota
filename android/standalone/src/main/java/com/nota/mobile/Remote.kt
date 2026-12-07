package com.nota.mobile

import android.util.Log
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.Executors

/** ПК відповів 401: ключ цього телефона відкликали на ПК. */
class Unpaired : IOException(tr("ПК відключив цей телефон – підключись знову в «Де грати»"))

class Remote(
    private val pc: Transfer.Pc,
    private val onEvent: (String, String) -> Unit,
    private val onUnpaired: () -> Unit,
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

    /** Перепідключення з паузою 2 → 30 с; на 401 – зупинка й `onUnpaired`. */
    private fun listen() {
        var connectedOnce = false
        var pause = 2000L
        while (running) {
            try {
                if (connectedOnce) snapshot()
                read { pause = 2000L }
            } catch (_: Unpaired) {
                unpaired()
                return
            } catch (e: Exception) {
                if (running) Log.w("Nota", "пульт: зв'язок з ПК перервався", e)
            }
            if (!running) return
            connectedOnce = true
            if (quick) {
                quick = false
                pause = 2000L
            } else {
                try { Thread.sleep(pause) } catch (_: InterruptedException) { return }
                pause = (pause * 2).coerceAtMost(30_000L)
            }
        }
    }

    private fun read(onOpen: () -> Unit) {
        val connection = Transfer.open("${pc.base}/api/events")
        stream = connection
        try {
            connection.connectTimeout = 3000
            connection.readTimeout = 60_000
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
                    if (!line.startsWith("data:")) continue
                    emitEnvelope(line.removePrefix("data:").trim())
                }
            }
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
