package com.nota.mobile

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import com.github.takahirom.roborazzi.captureRoboImage
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** Spotify on the phone itself: sign-in, talking to the player page, end of track, screen. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "uk-w411dp-h891dp-xxhdpi")
class PhoneSpotifyTest {
    @get:Rule val rule = createComposeRule()

    private val id = "4iV5W9uYEdYUVa79Axb7Rh"

    private fun raw(id: String, name: String) = JSONObject(
        """{"id":"$id","type":"track","name":"$name","duration_ms":215500,"artists":[{"name":"Перший","id":"x"},{"name":"Другий","id":"y"}],
        "album":{"id":"a","name":"Альбом","images":[{"url":"https://i/640","width":640},{"url":"https://i/64","width":64}]}}""",
    )

    @Test fun hiddenUntilAskedFor() {
        assertFalse(Experiments.on)
        repeat(6) { Experiments.tap() }
        assertFalse(Experiments.on)
        Experiments.tap()
        assertTrue(Experiments.on)
        repeat(7) { Experiments.tap() }
        assertFalse(Experiments.on)
        // The nota-spotify://open link opens nothing without permission.
        val activity = org.robolectric.Robolectric.buildActivity(SpotifyActivity::class.java).create().get()
        assertTrue(activity.isFinishing)
    }

    @Test fun pkceMatchesRfc7636() =
        assertEquals("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", SpotifyAuth.challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"))

    @Test fun callbackNeedsOurState() {
        assertEquals(SpotifyAuth.Answer.Code("a/b"), SpotifyAuth.answer("/callback?code=a%2Fb&state=xyz", "xyz"))
        assertEquals(SpotifyAuth.Answer.Denied, SpotifyAuth.answer("/callback?error=access_denied&state=xyz", "xyz"))
        for (alien in listOf("/callback?code=a&state=evil", "/callback?code=a", "/favicon.ico", "http://evil/callback?code=a&state=xyz", ""))
            assertEquals(alien, SpotifyAuth.Answer.Foreign, SpotifyAuth.answer(alien, "xyz"))
    }

    @Test fun onlyRevokedRefreshTokenEndsTheSession() {
        assertEquals(Trouble.SignedOut, SpotifyAuth.refusal(400, "invalid_grant", true))
        assertEquals(Trouble.Refused, SpotifyAuth.refusal(400, "invalid_grant", false))
        assertEquals(Trouble.Server, SpotifyAuth.refusal(503, "", true))
        assertEquals(Trouble.Premium, SpotifyApi.trouble(403, "PREMIUM_REQUIRED Player command failed: Premium required"))
        assertEquals(Trouble.Blocked, SpotifyApi.trouble(403, "User not registered in the Developer Dashboard"))
        assertEquals(Trouble.Restricted, SpotifyApi.trouble(403, "Player command failed: Restriction violated"))
    }

    @Test fun logHidesSecrets() {
        val token = "BQD" + "x9_-".repeat(30)
        assertEquals("код … для … скінчився", SpotifyLog.redact("код $token для vlad@example.com скінчився"))
        assertEquals("клієнт …", SpotifyLog.redact("клієнт 0123456789abcdef0123456789abcdef"))
        assertEquals("Boy With Luv (feat. Halsey)", SpotifyLog.redact("Boy With Luv (feat. Halsey)"))
    }

    @Test fun trackLooksLikeAnyOtherInNota() {
        val track = SpotifyApi.track(raw(id, "Пісня"))!!
        assertEquals(listOf("spotify", id, "Перший, Другий", "https://i/640"), listOf("source", "videoId", "artist", "cover").map(track::getString))
        assertEquals(215.5, track.getDouble("duration"), 0.0)
        assertNull(SpotifyApi.track(raw(id, "Подкаст").put("type", "episode")))
        assertNull(SpotifyApi.track(raw(id, "Свій файл").put("is_local", true)))
    }

    private fun state(id: String, position: Int, paused: Boolean = false, previous: List<String> = emptyList()) =
        JSONObject().put("id", id).put("position", position).put("duration", 200_000).put("paused", paused).put("previous", JSONArray(previous))

    @Test fun endOfTrackIsToldFromPauseAndLoading() {
        val want = SpotifyWant("a", "Пісня", 200.0, 0.0)
        val said = { state: JSONObject? -> want.read(state).said }
        assertEquals("ще вантажиться", SpotifyWant.Said.Idle, said(state("a", 0, paused = true)))
        assertEquals(SpotifyWant.Said.Playing, said(state("a", 1_000)))
        assertEquals(SpotifyWant.Said.Paused, said(state("a", 90_000, paused = true)))
        assertEquals(SpotifyWant.Said.Playing, said(state("a", 199_000)))
        assertEquals(SpotifyWant.Said.Ended, said(state("a", 0, paused = true, previous = listOf("a"))))
        // Spotify moved on by itself: silence it.
        assertTrue(want.read(state("b", 500)).stray)
    }

    @Test fun anotherDeviceTakingOverIsNotAnEnd() {
        val want = SpotifyWant("a", "Пісня", 200.0, 0.0)
        want.read(state("a", 60_000))
        assertEquals(SpotifyWant.Said.Paused, want.read(null).said)
        assertTrue(want.lost)
    }

    private fun ask(url: String, body: String? = null): Pair<Int, String> {
        val link = URL(url).openConnection() as HttpURLConnection
        if (body != null) { link.doOutput = true; link.outputStream.use { it.write(body.toByteArray()) } }
        val code = link.responseCode
        return code to (if (code < 400) link.inputStream.use { it.readBytes().toString(Charsets.UTF_8) } else "")
    }

    @Test fun pageGetsTokenAndCommandsOnlyAtItsSecretAddress() {
        val events = LinkedBlockingQueue<Pair<String, Any?>>()
        val site = SpotifySite("// script".toByteArray(), { rejected -> if (rejected) "новий" else "токен" }) { kind, data -> events.put(kind to data) }
        try {
            assertEquals(200 to "// script", ask(site.url + "player.js"))
            assertEquals("токен", ask(site.url + "token").second)
            assertEquals("новий", ask(site.url + "token?rejected").second)
            site.cmd("seek", 5_000L)
            site.cmd("pause", null)
            assertEquals("""[["seek",5000],["pause",null]]""", ask(site.url + "next").second)
            ask(site.url + "event", """["ready","пристрій"]""")
            assertEquals("ready" to "пристрій", events.poll(5, TimeUnit.SECONDS))
            val root = site.url.substringBefore("/", "").ifEmpty { site.url }.let { site.url.removeSuffix("/").substringBeforeLast("/") }
            for (alien in listOf("$root/token", "$root/", "$root/wrong/next")) assertEquals(alien, 404, ask(alien).first)
        } finally {
            site.close()
        }
        assertFalse(runCatching { ask(site.url) }.isSuccess)
    }

    @Test fun signInScreen() {
        rule.setContent { NotaTheme { SpotifyScreen(null) } }
        rule.onNode(hasSetTextAction()).performTextInput("коротко")
        rule.onNodeWithText("Client ID – це 32 символи: цифри й літери a–f.").assertIsDisplayed()
        rule.onRoot().captureRoboImage("build/shots/p1-signin.png")
    }

    @Test fun likedAndSearch() {
        val page = { name: String -> SpotifyApi.Page(List(12) { SpotifyApi.track(raw(id.dropLast(2) + "%02d".format(it), "$name $it"))!! }, 12) }
        val asked = mutableListOf<String>()
        rule.setContent { NotaTheme { SpotifyScreen("Влад", { page("Улюблена") }, { query, from -> asked += "$query $from"; page("Знайдена") }) } }
        rule.onNodeWithText("Улюблена 0").assertIsDisplayed()
        rule.onRoot().captureRoboImage("build/shots/p2-liked.png")
        rule.onNode(hasSetTextAction()).performTextInput("пісня")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.onNodeWithText("Знайдена 0").assertIsDisplayed()
        assertEquals(listOf("пісня 0"), asked)
    }
}
