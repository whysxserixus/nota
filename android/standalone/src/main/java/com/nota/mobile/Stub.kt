package com.nota.mobile
import org.json.JSONObject
sealed interface EngineStatus { data object Starting : EngineStatus; data object Ready : EngineStatus; data class Failed(val reason: String) : EngineStatus }
val Engine.status: EngineStatus get() = if (UiState.ready) EngineStatus.Ready else EngineStatus.Starting
fun Engine.retry() {}
val Player.started: Boolean get() = current != null
fun Player.restore(tracks: List<JSONObject>, index: Int, at: Double) {}
