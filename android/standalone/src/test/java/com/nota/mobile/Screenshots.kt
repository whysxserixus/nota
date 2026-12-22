package com.nota.mobile

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import android.graphics.BitmapFactory
import android.graphics.drawable.BitmapDrawable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import coil.Coil
import coil.ImageLoader
import coil.decode.DataSource
import coil.intercept.Interceptor
import coil.request.ErrorResult
import coil.request.ImageResult
import coil.request.SuccessResult
import com.github.takahirom.roborazzi.captureRoboImage
import kotlinx.coroutines.Dispatchers
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "uk-w411dp-h891dp-xxhdpi")
class Screenshots {
    @get:Rule val rule = createComposeRule()

    private fun fixture(name: String): Any? {
        val text = javaClass.getResourceAsStream("/fixtures/$name.json")!!.bufferedReader().readText()
        return JSONObject(text).opt("data")
    }

    private inner class FakeBackend : Backend {
        override fun start() {}
        override fun stop() {}
        override fun control(action: String, value: Double?) {}
        override fun play(tracks: List<JSONObject>, start: Int) {}
        override fun queueAdd(tracks: List<JSONObject>, next: Boolean) {}
        override fun queuePlay(index: Int) {}
        override fun queueRemove(index: Int) {}
        override fun queueClear() {}
        override fun queueMove(from: Int, to: Int) {}
        override fun setCrossfade(seconds: Int) {}
        override fun rate(videoId: String, status: String) {}
        override fun sound(done: (JSONObject) -> Unit) = done(JSONObject().put("compressor", false).put("eq", "off"))
        override fun setCompressor(on: Boolean) {}
        override fun setEq(preset: String) {}
        override fun ytRaw(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) = done(
            true,
            when (method) {
                "home", "search", "library", "page" -> fixture(method)
                "radio" -> JSONObject().put("tracks", fixture("recent"))
                "rating" -> JSONObject().put("status", "LIKE")
                "suggestions" -> JSONObject().put("queries", JSONArray().put("the weeknd").put("the weeknd blinding lights").put("the weeknd starboy"))
                else -> null
            },
        )
        override fun recent(limit: Int, done: (JSONArray) -> Unit) = done(fixture("recent") as JSONArray)
        override fun stats(days: Int, offsetMinutes: Int, done: (JSONObject) -> Unit) = done(fixture("stats") as JSONObject)
        override fun wrapped(from: Long, to: Long, offsetMinutes: Int, done: (JSONObject) -> Unit) = done(fixture("stats") as JSONObject)
    }

    private object Covers {
        private val cache = HashMap<String, Bitmap?>()
        private val dir = File("build/shots-cache").apply { mkdirs() }

        fun get(url: String): Bitmap? = cache.getOrPut(url) {
            val file = File(dir, Integer.toHexString(url.hashCode()))
            if (!file.exists()) runCatching {
                val connection = URL(url).openConnection() as HttpURLConnection
                connection.connectTimeout = 10_000
                connection.readTimeout = 10_000
                connection.inputStream.use { input -> file.outputStream().use { input.copyTo(it) } }
            }
            if (file.exists()) BitmapFactory.decodeFile(file.path) else null
        }
    }

    @Before
    fun setUp() {
        val context = ApplicationProvider.getApplicationContext<android.content.Context>()
        val loader = ImageLoader.Builder(context)
            .dispatcher(Dispatchers.Main.immediate)
            .components {
                add(object : Interceptor {
                    override suspend fun intercept(chain: Interceptor.Chain): ImageResult {
                        val bitmap = Covers.get(chain.request.data.toString())
                            ?: return ErrorResult(null, chain.request, IllegalStateException("немає обкладинки"))
                        return SuccessResult(BitmapDrawable(context.resources, bitmap), chain.request, DataSource.MEMORY)
                    }
                })
            }
            .build()
        Coil.setImageLoader(loader)

        val recent = fixture("recent") as JSONArray
        val track = (0 until recent.length()).map { recent.getJSONObject(it) }.firstOrNull { it.optString("title") == "Million" }
            ?: recent.getJSONObject(0)
        UiState.applyPlayerState(
            JSONObject().put("track", track).put("status", "playing").put("loggedIn", true).put("ready", true)
                .put("volume", 70).put("repeat", "off").put("duration", 134.0).put("position", 6.0).put("index", 0),
        )
        UiState.applyQueue(JSONObject().put("tracks", recent).put("index", 0))
        val lrc = JSONObject(javaClass.getResourceAsStream("/fixtures/lrclib.json")!!.bufferedReader().readText()).optString("syncedLyrics")
        val lines = JSONArray()
        Regex("""\[(\d+):(\d+\.\d+)]\s?(.*)""").findAll(lrc).forEach { m ->
            lines.put(JSONObject().put("t", m.groupValues[1].toInt() * 60 + m.groupValues[2].toDouble()).put("text", m.groupValues[3]))
        }
        UiState.applyLyrics(JSONObject().put("status", "synced").put("lines", lines).put("source", "LRCLIB"))
        UiState.seed = Covers.get(sized(UiState.track!!.cover, 60))?.let(::seedOf) ?: Seed.DEFAULT
    }

    private fun app() {
        rule.mainClock.autoAdvance = false
        rule.setContent {
            NotaTheme {
                NotaApp(FakeBackend(), remoteMode = false, hasEngine = false, onSwitched = {})
            }
        }
        settle()
    }

    private fun settle() {
        repeat(12) { rule.mainClock.advanceTimeBy(250) }
    }

    private fun shot(name: String) = rule.onRoot().captureRoboImage("build/shots/$name.png")

    @Test
    fun home() {
        app()
        shot("1-home")
    }

    @Test
    fun now() {
        app()
        rule.onAllNodesWithText("Million").onLast().performClick()
        settle()
        @OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
        com.github.takahirom.roborazzi.captureScreenRoboImage("build/shots/2-now.png")
    }

    @Test
    fun stats() {
        app()
        rule.onNodeWithText("Статистика").performClick()
        settle()
        shot("3-stats")
    }

    @Test
    fun suggestions() {
        app()
        rule.onNode(hasSetTextAction()).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("the w")
        settle()
        rule.onNodeWithText("the weeknd blinding lights").assertExists()
        shot("7-suggestions")
    }

    @Test
    fun devices() {
        app()
        rule.onNodeWithContentDescription("Де грати").performClick()
        settle()
        rule.onNodeWithText("Цей телефон").assertExists()
        @OptIn(com.github.takahirom.roborazzi.ExperimentalRoborazziApi::class)
        com.github.takahirom.roborazzi.captureScreenRoboImage("build/shots/8-devices.png")
    }

    @Test
    fun library() {
        app()
        rule.onNodeWithText("Бібліотека").performClick()
        settle()
        shot("4-library")
    }

    private fun view(route: Route) {
        rule.mainClock.autoAdvance = false
        rule.setContent {
            NotaTheme {
                Box(Modifier.fillMaxSize().background(tone.surfaceContainer)) {
                    val ctx = Ctx(FakeBackend(), Nav(route), remoteMode = false, openDevices = {}) {}
                    when (route) {
                        is Route.Page -> PageView(ctx, route)
                        is Route.Search -> SearchView(ctx, route)
                        is Route.Wrapped -> WrappedView(ctx, route)
                        else -> Unit
                    }
                }
            }
        }
        settle()
    }

    @Test
    fun album() {
        view(Route.Page("MPREb_P5WAeibYKkJ", "album"))
        shot("5-album")
    }

    @Test
    fun wrapped() {
        view(Route.Wrapped("month"))
        shot("9-wrapped")
    }

    @Test
    fun search() {
        view(Route.Search("The Weeknd"))
        shot("6-search")
    }
}
