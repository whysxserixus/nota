package com.nota.mobile

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.zip.CRC32

object AppUpdate {
    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    private fun pc(): Pair<String, String>? {
        val base = prefs.getString("pc_base", "").orEmpty()
        val token = prefs.getString("pc_token", "").orEmpty()
        return if (base.isEmpty() || token.isEmpty()) null else base to token
    }

    private fun open(path: String, token: String, base: String, timeout: Int) =
        (URL(base + path).openConnection() as HttpURLConnection).apply {
            connectTimeout = 4000
            readTimeout = timeout
            setRequestProperty("Cookie", "nota_remote=$token")
        }

    private fun selfCrc(context: Context): Long {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        if (prefs.getLong("selfCrcAt", 0) == info.lastUpdateTime) return prefs.getLong("selfCrc", -1)
        val crc = CRC32()
        File(context.applicationInfo.sourceDir).inputStream().buffered(1 shl 20).use { input ->
            val buffer = ByteArray(1 shl 20)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                crc.update(buffer, 0, n)
            }
        }
        prefs.edit().putLong("selfCrcAt", info.lastUpdateTime).putLong("selfCrc", crc.value).apply()
        return crc.value
    }

    suspend fun check(context: Context): Long? = withContext(Dispatchers.IO) {
        val (base, token) = pc() ?: return@withContext -1L
        runCatching {
            val info = open("/app/info", token, base, 15_000).inputStream.bufferedReader().use { JSONObject(it.readText()) }
            if (!info.optBoolean("available")) return@runCatching -1L
            if (info.optLong("crc") == selfCrc(context)) null else info.optLong("size")
        }.getOrDefault(-1L)
    }

    suspend fun install(context: Context, progress: (Int) -> Unit): Boolean {
        if (!context.packageManager.canRequestPackageInstalls()) {
            context.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            return false
        }
        val file = withContext(Dispatchers.IO) {
            val (base, token) = pc() ?: error(tr("Телефон не спарений з ПК"))
            val connection = open("/app/nota-mobile.apk", token, base, 60_000)
            val total = connection.contentLengthLong.coerceAtLeast(1)
            val dir = File(context.cacheDir, "update").apply { mkdirs() }
            File(dir, "nota-mobile.apk").also { out ->
                connection.inputStream.use { input ->
                    out.outputStream().use { output ->
                        val buffer = ByteArray(1 shl 16)
                        var done = 0L
                        var shown = -1
                        while (true) {
                            val n = input.read(buffer)
                            if (n < 0) break
                            output.write(buffer, 0, n)
                            done += n
                            val percent = (done * 100 / total).toInt()
                            if (percent != shown) {
                                shown = percent
                                withContext(Dispatchers.Main) { progress(percent) }
                            }
                        }
                    }
                }
            }
        }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
        context.startActivity(
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        return true
    }
}
