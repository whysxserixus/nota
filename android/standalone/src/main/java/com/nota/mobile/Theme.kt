package com.nota.mobile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.drawable.BitmapDrawable
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.sp
import coil.imageLoader
import coil.request.ImageRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.sin

@Immutable
data class NotaColors(
    val primary: Color,
    val onPrimary: Color,
    val primaryContainer: Color,
    val onPrimaryContainer: Color,
    val secondary: Color,
    val secondaryContainer: Color,
    val onSecondaryContainer: Color,
    val tertiaryContainer: Color,
    val onTertiaryContainer: Color,
    val surface: Color,
    val surfaceLowest: Color,
    val surfaceLow: Color,
    val surfaceContainer: Color,
    val surfaceHigh: Color,
    val surfaceHighest: Color,
    val surfaceBright: Color,
    val onSurface: Color,
    val onSurfaceVariant: Color,
    val outline: Color,
)

data class Seed(val h: Double, val c: Double) {
    companion object {
        val DEFAULT = Seed(300.0, 1.0)
    }
}

fun notaColors(seed: Seed): NotaColors {
    val h = seed.h
    val h3 = seed.h + 60
    val k = seed.c
    return NotaColors(
        primary = oklch(0.84, 0.13 * k, h),
        onPrimary = oklch(0.26, 0.09 * k, h),
        primaryContainer = oklch(0.38, 0.12 * k, h),
        onPrimaryContainer = oklch(0.94, 0.05 * k, h),
        secondary = oklch(0.83, 0.05 * k, h),
        secondaryContainer = oklch(0.34, 0.05 * k, h),
        onSecondaryContainer = oklch(0.93, 0.03 * k, h),
        tertiaryContainer = oklch(0.38, 0.09 * k, h3),
        onTertiaryContainer = oklch(0.94, 0.04 * k, h3),
        surface = oklch(0.155, 0.014 * k, h),
        surfaceLowest = oklch(0.125, 0.01 * k, h),
        surfaceLow = oklch(0.19, 0.016 * k, h),
        surfaceContainer = oklch(0.215, 0.018 * k, h),
        surfaceHigh = oklch(0.25, 0.02 * k, h),
        surfaceHighest = oklch(0.285, 0.022 * k, h),
        surfaceBright = oklch(0.32, 0.022 * k, h),
        onSurface = oklch(0.93, 0.012 * k, h),
        onSurfaceVariant = oklch(0.8, 0.022 * k, h),
        outline = oklch(0.62, 0.022 * k, h),
    )
}

@Composable
fun animatedColors(target: NotaColors): NotaColors {
    @Composable
    fun a(c: Color): Color = animateColorAsState(c, tween(1200), label = "tone").value
    return NotaColors(
        a(target.primary), a(target.onPrimary), a(target.primaryContainer), a(target.onPrimaryContainer),
        a(target.secondary), a(target.secondaryContainer), a(target.onSecondaryContainer),
        a(target.tertiaryContainer), a(target.onTertiaryContainer),
        a(target.surface), a(target.surfaceLowest), a(target.surfaceLow), a(target.surfaceContainer),
        a(target.surfaceHigh), a(target.surfaceHighest), a(target.surfaceBright),
        a(target.onSurface), a(target.onSurfaceVariant), a(target.outline),
    )
}

val LocalNota = staticCompositionLocalOf { notaColors(Seed.DEFAULT) }

val tone: NotaColors
    @Composable @ReadOnlyComposable get() = LocalNota.current

fun oklch(l: Double, c: Double, hDeg: Double): Color {
    val hr = Math.toRadians(hDeg)
    val a = c * cos(hr)
    val b = c * sin(hr)
    val l1 = (l + 0.3963377774 * a + 0.2158037573 * b).pow(3)
    val m1 = (l - 0.1055613458 * a - 0.0638541728 * b).pow(3)
    val s1 = (l - 0.0894841775 * a - 1.2914855480 * b).pow(3)
    val r = 4.0767416621 * l1 - 3.3077115913 * m1 + 0.2309699292 * s1
    val g = -1.2684380046 * l1 + 2.6097574011 * m1 - 0.3413193965 * s1
    val bl = -0.0041960863 * l1 - 0.7034186147 * m1 + 1.7076147010 * s1
    fun gamma(v: Double): Float {
        val x = v.coerceIn(0.0, 1.0)
        return (if (x <= 0.0031308) 12.92 * x else 1.055 * x.pow(1 / 2.4) - 0.055).toFloat().coerceIn(0f, 1f)
    }
    return Color(gamma(r), gamma(g), gamma(bl))
}

private fun linear(v: Int): Double {
    val x = v / 255.0
    return if (x <= 0.04045) x / 12.92 else ((x + 0.055) / 1.055).pow(2.4)
}

fun seedOf(bitmap: Bitmap): Seed {
    val bins = DoubleArray(36)
    val chroma = DoubleArray(36)
    val pixels = IntArray(bitmap.width * bitmap.height)
    bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
    for (p in pixels) {
        if ((p ushr 24) < 128) continue
        val lr = linear((p shr 16) and 0xFF)
        val lg = linear((p shr 8) and 0xFF)
        val lb = linear(p and 0xFF)
        val l = cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
        val m = cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
        val s = cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
        val bigL = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s
        val bigA = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s
        val bigB = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
        val c = hypot(bigA, bigB)
        var h = Math.toDegrees(atan2(bigB, bigA))
        if (h < 0) h += 360
        if (c < 0.03 || bigL < 0.15 || bigL > 0.95) continue
        val bin = floor(h / 10).toInt() % 36
        val weight = c * c
        bins[bin] += weight
        chroma[bin] += c * weight
    }
    var best = -1
    var score = 0.0
    for (i in 0 until 36) {
        val s = bins[i] * 2 + bins[(i + 35) % 36] + bins[(i + 1) % 36]
        if (s > score) { score = s; best = i }
    }
    if (best < 0 || bins[best] == 0.0) return Seed(Seed.DEFAULT.h, 0.25)
    val lo = (best + 35) % 36
    val hi = (best + 1) % 36
    val total = bins[lo] + bins[best] + bins[hi]
    var x = 0.0
    var y = 0.0
    for (i in intArrayOf(lo, best, hi)) {
        val angle = Math.toRadians(i * 10.0 + 5)
        x += cos(angle) * bins[i]
        y += sin(angle) * bins[i]
    }
    var h = Math.toDegrees(atan2(y, x))
    if (h < 0) h += 360
    val avg = (chroma[lo] + chroma[best] + chroma[hi]) / total
    return Seed(h, (avg / 0.16).coerceIn(0.25, 1.0))
}

suspend fun seedFromCover(context: Context, url: String): Seed = withContext(Dispatchers.IO) {
    runCatching {
        val request = ImageRequest.Builder(context).data(sized(url, 60)).size(40).allowHardware(false).build()
        val bitmap = (context.imageLoader.execute(request).drawable as? BitmapDrawable)?.bitmap ?: return@runCatching Seed.DEFAULT
        seedOf(bitmap)
    }.getOrDefault(Seed.DEFAULT)
}

fun sized(url: String, px: Int): String =
    if (url.contains("googleusercontent.com/")) url.replace(Regex("=w\\d+-h\\d+[^/]*$"), "=w$px-h$px-l90-rj") else url

private val families = HashMap<Long, FontFamily>()

@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
fun flex(weight: Int, width: Float = 100f, opsz: Float = 14f): FontFamily {
    val key = (weight.toLong() shl 32) or (width.toInt().toLong() shl 16) or opsz.toInt().toLong()
    return families.getOrPut(key) {
        FontFamily(
            Font(
                R.font.roboto_flex,
                weight = FontWeight(weight),
                variationSettings = FontVariation.Settings(
                    FontVariation.weight(weight),
                    FontVariation.width(width),
                    FontVariation.Setting("opsz", opsz.coerceIn(8f, 144f)),
                ),
            ),
        )
    }
}

fun type(
    size: Float,
    weight: Int = 400,
    width: Float = 100f,
    spacing: Float = 0.1f,
    lineHeight: Float = 1.43f,
): TextStyle = TextStyle(
    fontFamily = flex(weight, width, size),
    fontWeight = FontWeight(weight),
    fontSize = size.sp,
    letterSpacing = spacing.sp,
    lineHeight = (size * lineHeight).sp,
    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
)

