package com.nota.mobile

import android.content.Context
import android.net.ConnectivityManager
import android.os.Build
import android.provider.Settings
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.SocketTimeoutException
import java.util.concurrent.ExecutorCompletionService
import java.util.concurrent.Executors

object Discovery {
    const val PORT = 7710

    data class Found(val name: String, val base: String)

    fun phoneName(context: Context): String =
        Settings.Global.getString(context.contentResolver, "device_name")?.takeIf { it.isNotBlank() } ?: Build.MODEL

    fun discover(context: Context): List<Found> {
        val found = udp(context)
        return found.ifEmpty { scan(context) }
    }

    fun find(context: Context, pc: Transfer.Pc): Transfer.Pc? {
        if (probe(pc.base, pc.token)) return pc
        return discover(context).map { pc.copy(base = it.base) }.firstOrNull { probe(it.base, it.token) }
    }

    /** Quick check whether the saved PC is alive at the known address – without scanning the network. */
    fun reachable(pc: Transfer.Pc): Boolean = probe(pc.base, pc.token)

    /** Two-step pairing: the PC and the phone show the same code, then we wait for "Allow" on the PC. */
    fun pair(found: Found, phone: String, onCode: (String) -> Unit): Transfer.Pc {
        val start = call("${found.base}/api/pair", JSONObject().put("name", phone), 10_000)
        val ticket = start.optString("ticket")
        if (ticket.isEmpty()) throw IOException(tr("ПК не дав ключ"))
        onCode(start.optString("code"))
        val token = call("${found.base}/api/pair/wait", JSONObject().put("ticket", ticket), 75_000).optString("token")
        if (token.length < 16) throw IOException(tr("ПК не дав ключ"))
        return Transfer.Pc(found.base, token)
    }

    private fun call(url: String, body: JSONObject, readTimeout: Int): JSONObject {
        val connection = Transfer.open(url)
        try {
            connection.requestMethod = "POST"
            connection.connectTimeout = 3000
            connection.readTimeout = readTimeout
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/json")
            connection.outputStream.use { it.write(body.toString().toByteArray()) }
            val code = connection.responseCode
            val text = (if (code == 200) connection.inputStream else connection.errorStream)?.bufferedReader()?.use { it.readText() }.orEmpty()
            val json = runCatching { JSONObject(text) }.getOrDefault(JSONObject())
            if (code != 200) throw IOException(json.optString("error").ifEmpty { tr("ПК відповів {code}", "code" to code) })
            return json.optJSONObject("data") ?: JSONObject()
        } finally {
            connection.disconnect()
        }
    }

    fun post(pc: Transfer.Pc, command: String, args: JSONObject): Any? {
        val connection = Transfer.open("${pc.base}/api/$command")
        try {
            connection.requestMethod = "POST"
            connection.connectTimeout = 3000
            connection.readTimeout = 15_000
            connection.doOutput = true
            connection.setRequestProperty("Content-Type", "application/json")
            connection.setRequestProperty("Cookie", "${Transfer.COOKIE}=${pc.token}")
            connection.outputStream.use { it.write(args.toString().toByteArray()) }
            if (connection.responseCode != 200) throw IOException(tr("ПК відповів {code}", "code" to connection.responseCode))
            val body = connection.inputStream.bufferedReader().use { it.readText() }
            return JSONObject(body).opt("data")
        } finally {
            connection.disconnect()
        }
    }

    private fun prefs(context: Context) = context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    fun paired(context: Context): Map<String, String> {
        val json = runCatching { JSONObject(prefs(context).getString("paired", "{}")!!) }.getOrDefault(JSONObject())
        return json.keys().asSequence().associateWith { json.optString(it) }
    }

    fun remember(context: Context, name: String, token: String) {
        val json = JSONObject(paired(context)).put(name, token)
        prefs(context).edit().putString("paired", json.toString()).apply()
    }

    fun forget(context: Context, name: String) {
        val json = JSONObject(paired(context)).apply { remove(name) }
        prefs(context).edit().putString("paired", json.toString()).apply()
    }

    private fun udp(context: Context): List<Found> {
        val out = LinkedHashMap<String, Found>()
        runCatching {
            DatagramSocket().use { socket ->
                socket.broadcast = true
                socket.soTimeout = 400
                val message = "NOTA?".toByteArray()
                val targets = listOfNotNull(InetAddress.getByName("255.255.255.255"), subnetBroadcast(context))
                val deadline = System.currentTimeMillis() + 1800
                var nextSend = 0L
                val buf = ByteArray(512)
                while (System.currentTimeMillis() < deadline) {
                    if (System.currentTimeMillis() >= nextSend) {
                        targets.forEach { runCatching { socket.send(DatagramPacket(message, message.size, it, PORT + 1)) } }
                        nextSend = System.currentTimeMillis() + 600
                    }
                    val packet = DatagramPacket(buf, buf.size)
                    try {
                        socket.receive(packet)
                    } catch (_: SocketTimeoutException) {
                        continue
                    }
                    val json = runCatching { JSONObject(String(packet.data, 0, packet.length)) }.getOrNull() ?: continue
                    if (json.optString("app") != "nota") continue
                    val host = packet.address.hostAddress?.takeIf { Transfer.isLan(it) } ?: continue
                    val base = "http://$host:${json.optInt("port", PORT)}"
                    out[base] = Found(json.optString("name", host), base)
                }
            }
        }
        return out.values.toList()
    }

    private fun scan(context: Context): List<Found> {
        val prefix = localAddress(context)?.hostAddress?.substringBeforeLast('.') ?: return emptyList()
        val pool = Executors.newFixedThreadPool(32)
        try {
            val results = ExecutorCompletionService<Found?>(pool)
            (1..254).forEach { i -> results.submit { hello("http://$prefix.$i:$PORT") } }
            return (1..254).mapNotNull { results.take().get() }
        } finally {
            pool.shutdownNow()
        }
    }

    private fun hello(base: String): Found? {
        val connection = runCatching { Transfer.open("$base/api/hello") }.getOrNull() ?: return null
        return try {
            connection.connectTimeout = 700
            connection.readTimeout = 1000
            if (connection.responseCode != 200) return null
            val json = JSONObject(connection.inputStream.bufferedReader().use { it.readText() })
            if (json.optString("app") == "nota") Found(json.optString("name", base), base) else null
        } catch (_: Exception) {
            null
        } finally {
            connection.disconnect()
        }
    }

    private fun probe(base: String, token: String): Boolean {
        val connection = runCatching { Transfer.open("$base/?t=$token") }.getOrNull() ?: return false
        return try {
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 1500
            connection.readTimeout = 1500
            connection.responseCode == 303 && connection.getHeaderField("Set-Cookie")?.startsWith("${Transfer.COOKIE}=") == true
        } catch (_: Exception) {
            false
        } finally {
            connection.disconnect()
        }
    }

    private fun localAddress(context: Context): Inet4Address? {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return null
        val props = manager.getLinkProperties(manager.activeNetwork) ?: return null
        return props.linkAddresses.map { it.address }.filterIsInstance<Inet4Address>().firstOrNull { !it.isLoopbackAddress }
    }

    private fun subnetBroadcast(context: Context): InetAddress? {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return null
        val link = manager.getLinkProperties(manager.activeNetwork)?.linkAddresses
            ?.firstOrNull { it.address is Inet4Address && !it.address.isLoopbackAddress } ?: return null
        val ip = link.address.address.fold(0) { acc, b -> (acc shl 8) or (b.toInt() and 0xFF) }
        val mask = if (link.prefixLength == 0) 0 else -1 shl (32 - link.prefixLength)
        val bcast = ip or mask.inv()
        return InetAddress.getByAddress(byteArrayOf((bcast ushr 24).toByte(), (bcast ushr 16).toByte(), (bcast ushr 8).toByte(), bcast.toByte()))
    }
}

object Handoff {
    data class Queue(val tracks: List<JSONObject>, val index: Int, val position: Double, val paused: Boolean = false)

    @Volatile var pending: Queue? = null

    /** The phone does not have the PC's local files: they are left out of the queue, and if the current track
        is one, the next track takes its place. */
    fun current(): Queue? {
        // The Spotify queue stays on the PC too: on the phone Nota plays only YouTube
        // Music.
        if (UiState.spotify) return null
        val all = UiState.queue
        val now = all.getOrNull(UiState.queueIndex) ?: return null
        val tracks = all.filterNot { it.local }.map { it.raw }
        val index = all.take(UiState.queueIndex).count { !it.local }
        if (index !in tracks.indices) return null
        return Queue(tracks, index, if (now.local) 0.0 else UiState.displayedPositionMs() / 1000.0)
    }

    fun toPc(pc: Transfer.Pc, queue: Queue) = Discovery.post(
        pc, "play_from",
        JSONObject().put("tracks", JSONArray(queue.tracks)).put("start", queue.index).put("position", queue.position),
    )
}

/** Statistics exchange with cursors: the phone sends only what is new since last time, the PC answers only
    with its own new entries. */
object StatsSync {
    /** Overlap for a track that started before the previous sync but was recorded after it. */
    private const val OVERLAP = 86_400L

    fun with(context: Context, pc: Transfer.Pc) {
        Stats.init(context)
        val prefs = context.getSharedPreferences("nota", Context.MODE_PRIVATE)
        val key = "sync:${pc.token.hashCode()}"
        runCatching {
            val sent = prefs.getLong("$key:sent", 0)
            val received = prefs.getLong("$key:received", 0)
            val latest = Stats.latest()
            val args = JSONObject().put("plays", Stats.since(sent - OVERLAP)).put("since", maxOf(0L, received - OVERLAP))
            val reply = Discovery.post(pc, "sync_plays", args) as? JSONObject ?: return@runCatching
            reply.optJSONArray("plays")?.let { Stats.merge(it) }
            prefs.edit().putLong("$key:sent", latest).putLong("$key:received", reply.optLong("cursor", received)).apply()
        }
    }

    fun withPairedPc(context: Context) {
        val paired = Discovery.paired(context)
        if (paired.isEmpty()) return
        Thread {
            Discovery.discover(context)
                .firstNotNullOfOrNull { found -> paired[found.name]?.let { Discovery.find(context, Transfer.Pc(found.base, it)) } }
                ?.let { with(context, it) }
        }.start()
    }
}
