package com.nota.mobile

import android.app.Application
import android.content.Context

class App : Application() {
    companion object {
        lateinit var context: Context
            private set
    }

    override fun onCreate() {
        super.onCreate()
        context = this
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            runCatching {
                getSharedPreferences("nota", Context.MODE_PRIVATE).edit()
                    .putString("lastCrash", error.stackTraceToString())
                    .commit()
            }
            previous?.uncaughtException(thread, error)
        }
    }
}
