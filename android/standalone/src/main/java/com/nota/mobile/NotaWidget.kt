package com.nota.mobile

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.view.View
import android.widget.RemoteViews
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.scale

class NotaWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        shown = ""
        render(context)
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: android.os.Bundle) {
        shown = ""
        render(context)
    }

    companion object {
        private var title = ""
        private var artist = ""
        private var line = ""
        private var playing = false
        private var actions: Triple<PendingIntent, PendingIntent, PendingIntent>? = null
        private var shown = ""
        private var shownLine = ""
        private var font: android.graphics.Typeface? = null

        private var source: Bitmap? = null
        private var cover: Bitmap? = null
        private var backdrop: Bitmap? = null
        private var accent = 0

        fun show(
            context: Context, title: String, artist: String, line: String?, playing: Boolean, cover: Bitmap?,
            previous: PendingIntent, toggle: PendingIntent, next: PendingIntent,
        ) {
            this.title = title
            this.artist = artist
            this.line = line.orEmpty()
            this.playing = playing
            actions = Triple(previous, toggle, next)
            if (cover !== source) prepare(cover)
            render(context)
        }

        fun idle(context: Context) {
            title = ""
            artist = ""
            line = ""
            playing = false
            actions = null
            prepare(null)
            render(context)
        }

        private fun prepare(bitmap: Bitmap?) {
            source = bitmap
            if (bitmap == null) {
                cover = null
                backdrop = null
                accent = 0
                return
            }
            cover = rounded(bitmap.scale(216, 216), 54f)
            backdrop = bitmap.scale(10, 6).scale(400, 220).copy(Bitmap.Config.ARGB_8888, true).also {
                Canvas(it).drawColor(Color.argb(150, 0, 0, 0))
            }
            val avg = bitmap.scale(1, 1).getPixel(0, 0)
            val hsl = FloatArray(3)
            ColorUtils.colorToHSL(avg, hsl)
            hsl[1] = maxOf(hsl[1], 0.45f)
            hsl[2] = 0.78f
            accent = ColorUtils.HSLToColor(hsl)
        }

        private fun rounded(bitmap: Bitmap, radius: Float): Bitmap {
            val out = Bitmap.createBitmap(bitmap.width, bitmap.height, Bitmap.Config.ARGB_8888)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { shader = BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }
            Canvas(out).drawRoundRect(RectF(0f, 0f, bitmap.width.toFloat(), bitmap.height.toFloat()), radius, radius, paint)
            return out
        }

        private fun textBitmap(context: Context, text: String, sizeSp: Float, variation: String, color: Int, widthPx: Int, maxLines: Int): Bitmap? {
            if (text.isEmpty() || widthPx <= 0) return null
            val metrics = context.resources.displayMetrics
            val typeface = font ?: androidx.core.content.res.ResourcesCompat.getFont(context, R.font.roboto_flex).also { font = it }
            val paint = android.text.TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                this.typeface = typeface
                textSize = android.util.TypedValue.applyDimension(android.util.TypedValue.COMPLEX_UNIT_SP, sizeSp, metrics)
                this.color = color
                fontVariationSettings = variation
            }
            val layout = android.text.StaticLayout.Builder.obtain(text, 0, text.length, paint, widthPx)
                .setMaxLines(maxLines).setEllipsize(android.text.TextUtils.TruncateAt.END).setIncludePad(false).build()
            val width = (0 until layout.lineCount).maxOf { kotlin.math.ceil(layout.getLineWidth(it)).toInt() }.coerceIn(1, widthPx)
            val out = Bitmap.createBitmap(width, layout.height.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
            layout.draw(Canvas(out))
            return out
        }

        private fun widgetWidth(context: Context, manager: AppWidgetManager, id: Int): Int {
            val dp = manager.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH).takeIf { it > 0 } ?: 320
            return (dp * context.resources.displayMetrics.density).toInt()
        }

        private fun lineViews(context: Context, width: Int, density: Float): RemoteViews =
            RemoteViews(context.packageName, R.layout.widget_player).apply {
                val bitmap = textBitmap(context, line, 15f, "'wght' 700, 'wdth' 105", Color.WHITE, width - (28 * density).toInt(), 2)
                if (bitmap != null) setImageViewBitmap(R.id.widget_line, bitmap)
                setContentDescription(R.id.widget_line, line)
                setViewVisibility(R.id.widget_line, if (bitmap == null) View.INVISIBLE else View.VISIBLE)
            }

        private fun render(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, NotaWidget::class.java))
            if (ids.isEmpty()) return
            val width = widgetWidth(context, manager, ids[0])
            val density = context.resources.displayMetrics.density
            val signature = "$title|$artist|$playing|${source?.generationId}|${actions != null}|$width"
            if (signature == shown) {
                if (line != shownLine) {
                    shownLine = line
                    manager.partiallyUpdateAppWidget(ids, lineViews(context, width, density))
                }
                return
            }
            shown = signature
            shownLine = line
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            val textWidth = width - ((28 + 68 + 14) * density).toInt()
            val titleText = title.ifEmpty { "Nota" }
            val artistText = if (title.isEmpty()) tr("Нічого не грає") else artist
            val views = lineViews(context, width, density).apply {
                textBitmap(context, titleText, 19f, "'wght' 850, 'wdth' 118", Color.WHITE, textWidth, 2)?.let { setImageViewBitmap(R.id.widget_title, it) }
                setContentDescription(R.id.widget_title, titleText)
                textBitmap(context, artistText, 14f, "'wght' 550", Color.argb(217, 255, 255, 255), textWidth, 1)?.let { setImageViewBitmap(R.id.widget_artist, it) }
                setContentDescription(R.id.widget_artist, artistText)
                cover?.let { setImageViewBitmap(R.id.widget_cover, it) } ?: setImageViewResource(R.id.widget_cover, R.drawable.ic_launcher)
                backdrop?.let { setImageViewBitmap(R.id.widget_backdrop, it) } ?: setImageViewResource(R.id.widget_backdrop, android.R.color.transparent)
                setViewVisibility(R.id.widget_eq, if (playing) View.VISIBLE else View.GONE)
                setImageViewResource(R.id.widget_toggle, if (playing) R.drawable.widget_pause else R.drawable.widget_play)
                setImageViewResource(R.id.widget_toggle_bg, if (playing) R.drawable.widget_play_bg_playing else R.drawable.widget_play_bg)
                setInt(R.id.widget_toggle_bg, "setColorFilter", if (accent != 0) accent else Color.rgb(0xD0, 0xBC, 0xFF))
                setOnClickPendingIntent(R.id.widget_root, open)
                val (previous, toggle, next) = actions ?: Triple(open, open, open)
                setOnClickPendingIntent(R.id.widget_previous, previous)
                setOnClickPendingIntent(R.id.widget_toggle, toggle)
                setOnClickPendingIntent(R.id.widget_next, next)
            }
            manager.updateAppWidget(ids, views)
        }
    }
}
