package com.nota.mobile

object Transfer {
    const val COOKIE = "nota_remote"

    data class Pc(val base: String, val token: String)
}
