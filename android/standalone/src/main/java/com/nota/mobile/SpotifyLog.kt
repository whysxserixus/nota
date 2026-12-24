package com.nota.mobile

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.content.FileProvider
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Spotify trial log that a friend sends with one tap. It contains no tokens, no Client ID and no email. */
object SpotifyLog {
    private const val LIMIT = 1500
    private val lines = ArrayDeque<String>()
    private val file get() = File(App.context.noBackupFilesDir, "spotify-log.txt")
    private val clock = SimpleDateFormat("dd.MM HH:mm:ss", Locale.ROOT)

    // Long strings without spaces are tokens, sign-in codes and identifiers; an email address may
    // appear in error texts.
    private val secret = Regex("[A-Za-z0-9_\\-.~+/=]{28,}")
    private val mail = Regex("[^\\s@]+@[^\\s@]+")

    fun redact(text: String) = text.replace(mail, "…").replace(secret, "…").replace('\n', ' ').take(400)

    @Synchronized
    fun add(text: String) {
        if (lines.isEmpty()) runCatching { file.takeIf { it.exists() }?.readLines()?.takeLast(LIMIT / 2)?.let(lines::addAll) }
        val line = "${clock.format(Date())}  ${redact(text)}"
        android.util.Log.i("NotaSpotify", line)
        lines += line
        if (lines.size > LIMIT) {
            while (lines.size > LIMIT / 2) lines.removeFirst()
            runCatching { file.writeText(lines.joinToString("\n", postfix = "\n")) }
        } else runCatching { file.appendText(line + "\n") }
    }

    fun device() = "Nota ${BuildConfig.VERSION_NAME} ${BuildConfig.COMMIT}, ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (${Build.VERSION.SDK_INT})"

    @Synchronized
    private fun text(): String {
        if (lines.isEmpty()) add("журнал порожній")
        return device() + "\n" + lines.joinToString("\n")
    }

    fun share(context: Context) {
        val out = File(File(context.cacheDir, "share").apply { mkdirs() }, "nota-spotify-log.txt").apply { writeText(text()) }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", out)
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri("", uri)
        context.startActivity(Intent.createChooser(send, tr("Надіслати журнал")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}
