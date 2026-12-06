package com.nota.mobile

import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SeekTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun seekUsesDurationKnownAfterFirstFrame() {
        var durationMs by mutableLongStateOf(0L)
        var seekedMs = -1L
        rule.setContent {
            NotaTheme {
                val duration = durationMs
                WavyProgress(
                    ratio = { 0f }, playing = false,
                    onSeek = { if (duration > 0) seekedMs = (it * duration).toLong() },
                    modifier = Modifier.width(300.dp).testTag("progress"),
                )
            }
        }
        durationMs = 134_000
        rule.waitForIdle()
        rule.onNodeWithTag("progress").performTouchInput { click(center) }
        rule.waitForIdle()
        assertEquals(67_000.0, seekedMs.toDouble(), 1_000.0)
    }
}
