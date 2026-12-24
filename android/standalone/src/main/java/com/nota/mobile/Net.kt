package com.nota.mobile

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Whether the phone has a network at all. Only the engine knows whether YouTube Music itself answers. */
object Net {
    var online by mutableStateOf(true)
        internal set

    /** Mobile data or a hotspot: by default music should not be downloaded over it. */
    var metered by mutableStateOf(false)
        private set
    /** There is a network, but Android sees no internet behind it: someone's Wi-Fi with a login
        page, roaming without a data plan. */
    var dead = false
        private set

    private var watching = false

    private fun read(caps: NetworkCapabilities?) {
        metered = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == false
        dead = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == false
    }

    fun watch() {
        if (watching) return
        watching = true
        val manager = App.context.getSystemService(ConnectivityManager::class.java) ?: return
        val caps = manager.getNetworkCapabilities(manager.activeNetwork)
        online = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
        read(caps)
        manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) { online = true }
            override fun onLost(network: Network) { online = false }
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = read(caps)
        }, Handler(Looper.getMainLooper()))
    }
}
