package com.nota.mobile

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

object Transfer {
    const val COOKIE = "nota_remote"

    data class Pc(val base: String, val token: String)

    /** Private IPv4 in the LAN: 10/8, 172.16/12, 192.168/16. */
    fun isLan(host: String): Boolean {
        val parts = host.split('.').map { it.toIntOrNull() ?: return false }
        if (parts.size != 4 || parts.any { it !in 0..255 }) return false
        return parts[0] == 10 || (parts[0] == 172 && parts[1] in 16..31) || (parts[0] == 192 && parts[1] == 168)
    }

    /** HTTP without TLS – only to Nota on a PC in the LAN (see res/xml/network_security_config.xml). */
    fun open(url: String): HttpURLConnection {
        val parsed = URL(url)
        if (parsed.protocol != "http" || !isLan(parsed.host)) throw IOException(tr("ПК має бути в локальній мережі"))
        return parsed.openConnection() as HttpURLConnection
    }
}
