package com.nota.mobile

import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class OfflineTest {
    private fun track(id: String) = JSONObject().put("type", "track").put("videoId", id).put("title", id).put("duration", 200)
    private fun copy(id: String, state: String = "complete") =
        JSONObject().put("id", id).put("title", id).put("state", state).put("bytes", 10).put("expires", System.currentTimeMillis() / 1000 + 86_400)
    private fun page(all: Boolean, changed: List<JSONObject>, gone: List<String> = emptyList()) =
        Downloads.onPage(JSONObject().put("all", all).put("changed", JSONArray(changed)).put("gone", JSONArray(gone)))
    private val now get() = Player.current?.let(Player::id)

    @Before fun offline() {
        Net.online = false
        page(true, listOf(copy("b"), copy("d"), copy("x")))
    }

    @After fun online() { Net.online = true }

    @Test
    fun queueWalksOnlyDownloadedSongs() {
        Player.play(listOf("a", "b", "c", "d", "e").map(::track), 0)
        assertEquals("b", now)
        Player.next()
        assertEquals("d", now)
        Player.previous()
        assertEquals("b", now)
        Player.jump(2)
        assertEquals("b", now)
    }

    @Test
    fun queueWithoutDownloadsLeavesPlaybackAlone() {
        Player.play(listOf(track("b")), 0)
        Player.pause()
        Player.play(listOf(track("a"), track("c")), 1, 40.0)
        assertEquals("b", now)
        assertFalse(Player.wanted)
        Net.online = true
        Player.online()
        assertEquals("c", now)
        assertEquals(40.0, Player.playerState().optDouble("position"), 0.0)
    }

    @Test
    fun returningNetworkLeavesPlayingSongAlone() {
        Player.play(listOf(track("a"), track("c")), 0)
        Player.play(listOf(track("b")), 0, 107.0)
        Net.online = true
        Player.online()
        assertEquals("b", now)
        assertEquals(107.0, Player.playerState().optDouble("position"), 0.0)
    }

    @Test
    fun endOfQueueContinuesWithOtherDownloadsThenStops() {
        Player.play(listOf(track("b"), track("c")), 0)
        Player.next()
        assertTrue(now in setOf("d", "x"))
        Player.next()
        assertEquals(setOf("b", "c", "d", "x"), Player.queue.map(Player::id).toSet())
        Player.next()
        assertFalse(Player.wanted)
        assertEquals("paused", Player.playerState().optString("status"))
    }

    @Test
    fun pageReportsKeepOwnListInStep() {
        page(false, listOf(copy("y", "transferring"), copy("b", "failed")), listOf("d"))
        assertFalse(Downloads.has("y"))
        assertFalse(Downloads.has("b"))
        assertFalse(Downloads.has("d"))
        assertTrue(Downloads.has("x"))
        page(false, listOf(copy("y").put("expires", 1000)))
        assertFalse("прострочена копія не грає", Downloads.has("y"))
    }
}
