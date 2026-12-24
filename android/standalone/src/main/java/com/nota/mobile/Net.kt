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
        internal set

    /** Мобільний інтернет чи роздача: завантажувати музику за замовчуванням не варто. */
    var metered by mutableStateOf(false)
        private set
    /** Мережа є, але інтернету за нею Android не бачить: чужий Wi-Fi зі входом, роумінг без пакета. */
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
