package com.nota.mobile

import org.json.JSONArray

object Data {
    fun rpc(method: String, args: JSONArray, done: (Boolean, Any?) -> Unit) = Engine.rpc(method, args, done)
}
