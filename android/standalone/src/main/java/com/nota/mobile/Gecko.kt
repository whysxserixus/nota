package com.nota.mobile

import android.content.Context
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings
import java.io.File

/** Рушій один на процес: ним користуються і YouTube Music, і Spotify – кожен зі своєю сторінкою. */
object Gecko {
    private var made: GeckoRuntime? = null

    fun runtime(context: Context): GeckoRuntime = made ?: run {
        val app = context.applicationContext
        val config = File(app.filesDir, "gecko-config.yaml").apply {
            writeText(
                """
                prefs:
                  media.autoplay.default: 0
                  media.autoplay.blocking_policy: 0
                  media.autoplay.block-webaudio: false
                """.trimIndent() + "\n",
            )
        }
        GeckoRuntime.create(
            app,
            GeckoRuntimeSettings.Builder()
                .configFilePath(config.absolutePath)
                .consoleOutput(BuildConfig.DEBUG)
                .remoteDebuggingEnabled(BuildConfig.DEBUG)
                .build(),
        ).also { made = it }
    }
}
