package com.nota.mobile

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.BitmapDrawable
import androidx.compose.ui.graphics.toArgb
import androidx.core.content.FileProvider
import androidx.core.content.res.ResourcesCompat
import coil.imageLoader
import coil.request.ImageRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

object WrappedShare {
    private const val W = 1080
    private const val H = 1920

    suspend fun share(context: Context, tone: NotaColors, label: String, period: String, d: JSONObject, persona: String) {
        val artist = objects(d.optJSONArray("topArtists")).firstOrNull()
        val top = objects(d.optJSONArray("topTracks")).take(5)
        val (artistImg, covers) = coroutineScope {
            val a = async { artist?.let { load(context, it.optString("cover"), 480) } }
            val c = top.map { t -> async { load(context, t.optJSONObject("track")?.optString("cover").orEmpty(), 160) } }
            a.await() to c.awaitAll()
        }
        val file = withContext(Dispatchers.Default) {
            val bitmap = draw(context, tone, label, period, d, artist, top, artistImg, covers, persona)
            val dir = File(context.cacheDir, "share").apply { mkdirs() }
            File(dir, "nota-wrapped.png").also { f -> f.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) } }
        }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
        val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri("", uri)
        context.startActivity(Intent.createChooser(send, tr("Поділитися підсумком")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private suspend fun load(context: Context, url: String, px: Int): Bitmap? {
        if (url.isEmpty()) return null
        val request = ImageRequest.Builder(context).data(sized(url, px)).allowHardware(false).build()
        return (context.imageLoader.execute(request).drawable as? BitmapDrawable)?.bitmap
    }

    private fun draw(
        context: Context, tone: NotaColors, label: String, period: String, d: JSONObject, artist: JSONObject?,
        top: List<JSONObject>, artistImg: Bitmap?, covers: List<Bitmap?>, persona: String,
    ): Bitmap {
        val out = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val bg = Paint().apply {
            shader = LinearGradient(0f, 0f, W * 0.4f, H.toFloat(), intArrayOf(tone.primaryContainer.toArgb(), tone.surfaceContainer.toArgb(), tone.surfaceLowest.toArgb()), floatArrayOf(0f, 0.55f, 1f), Shader.TileMode.CLAMP)
        }
        canvas.drawRect(0f, 0f, W.toFloat(), H.toFloat(), bg)
        val face: Typeface = ResourcesCompat.getFont(context, R.font.roboto_flex) ?: Typeface.DEFAULT
        val primary = tone.primary.toArgb()
        val on = tone.onSurface.toArgb()
        val muted = tone.onSurfaceVariant.toArgb()
        fun text(value: String, x: Float, y: Float, weight: Int, size: Float, color: Int, maxWidth: Float = W - 168f, right: Boolean = false) {
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                typeface = face
                textSize = size
                this.color = color
                fontVariationSettings = "'wght' $weight"
                if (right) textAlign = Paint.Align.RIGHT
            }
            var shown = value
            while (shown.length > 1 && paint.measureText(shown) > maxWidth) shown = shown.dropLast(2) + "…"
            canvas.drawText(shown, x, y, paint)
        }
        fun rounded(img: Bitmap?, x: Float, y: Float, size: Float, radius: Float) {
            canvas.save()
            canvas.clipPath(Path().apply { addRoundRect(RectF(x, y, x + size, y + size), radius, radius, Path.Direction.CW) })
            if (img != null) {
                val side = minOf(img.width, img.height)
                val src = android.graphics.Rect((img.width - side) / 2, (img.height - side) / 2, (img.width + side) / 2, (img.height + side) / 2)
                canvas.drawBitmap(img, src, RectF(x, y, x + size, y + size), Paint(Paint.FILTER_BITMAP_FLAG))
            } else {
                canvas.drawColor(tone.surfaceHighest.toArgb())
            }
            canvas.restore()
        }
        val pad = 84f
        val minutes = d.optInt("minutes")
        val plays = d.optInt("plays")
        text(tr("МІЙ ПІДСУМОК У NOTA"), pad, 170f, 700, 38f, primary)
        text(label, pad, 260f, 850, 76f, on)
        text(exact(minutes), pad, 500f, 900, 230f, on)
        text("${plural(minutes, "хвилина музики", "хвилини музики", "хвилин музики")} · ${exact(plays)} ${plural(plays, "прослуховування", "прослуховування", "прослуховувань")}", pad, 572f, 600, 40f, muted)
        val previous = d.optInt("previousMinutes")
        if (previous > 0) {
            val change = Math.round((minutes - previous) * 100.0 / previous).toInt()
            text(comparison(change, period), pad, 632f, 700, 38f, primary)
        }
        var y = 730f
        if (artist != null) {
            rounded(artistImg, pad, y, 230f, 115f)
            val artistPlays = artist.optInt("plays")
            text(tr("ГОЛОВНИЙ ВИКОНАВЕЦЬ"), pad + 270f, y + 70f, 700, 32f, primary)
            text(artist.optString("name"), pad + 270f, y + 140f, 850, 64f, on, W - pad * 2 - 270f)
            text("${tr("{n} хв", "n" to exact(artist.optInt("minutes")))} · $artistPlays ${plural(artistPlays, "раз", "рази", "разів")}", pad + 270f, y + 196f, 600, 36f, muted)
            y += 320f
        }
        if (top.isNotEmpty()) {
            text(tr("ТОП-5 ТРЕКІВ"), pad, y, 700, 32f, primary)
            y += 36f
            top.forEachIndexed { i, t ->
                val track = t.optJSONObject("track") ?: JSONObject()
                val rowY = y + i * 132f
                val n = t.optInt("plays")
                text("${i + 1}", pad, rowY + 78f, 900, 52f, primary)
                rounded(covers.getOrNull(i), pad + 70f, rowY + 12f, 104f, 24f)
                text(track.optString("title"), pad + 200f, rowY + 58f, 750, 42f, on, W - pad * 2 - 200f)
                text("${track.optString("artist")} · $n ${plural(n, "раз", "рази", "разів")}", pad + 200f, rowY + 106f, 500, 32f, muted, W - pad * 2 - 200f)
            }
            y += top.size * 132f + 50f
        }
        if (y < H - 230f) {
            text(tr("ХТО Я ЯК СЛУХАЧ"), pad, y + 20f, 700, 32f, primary)
            text(persona, pad, y + 90f, 850, 56f, on)
        }
        text("Nota", W - pad, H - 90f, 900, 52f, primary, right = true)
        return out
    }
}
