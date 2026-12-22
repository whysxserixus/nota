package com.nota.mobile

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Чи є в телефона мережа взагалі. Чи відповідає сам YouTube Music, знає лише двигун. */
object Net {
    var online by mutableStateOf(true)
        private set

    private var watching = false

    fun watch() {
        if (watching) return
        watching = true
        val manager = App.context.getSystemService(ConnectivityManager::class.java) ?: return
        online = manager.getNetworkCapabilities(manager.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
        manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) { online = true }
            override fun onLost(network: Network) { online = false }
        }, Handler(Looper.getMainLooper()))
    }
}
