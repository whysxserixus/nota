package com.nota.mobile

import android.content.Context
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesSheet(ctx: Ctx, onDismiss: () -> Unit, onSwitched: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var found by remember { mutableStateOf<List<Discovery.Found>?>(null) }
    var scan by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var code by remember { mutableStateOf<String?>(null) }
    val prefs = remember { context.getSharedPreferences("nota", Context.MODE_PRIVATE) }
    val currentPc = if (ctx.remoteMode) prefs.getString("pc_name", null) else null
    val paired = remember(busy) { Discovery.paired(context) }

    LaunchedEffect(scan) {
        found = null
        found = withContext(Dispatchers.IO) { Discovery.discover(context) }
    }

    fun switchToPhone() {
        if (!ctx.remoteMode) return onDismiss()
        if (UiState.playing) Handoff.pending = Handoff.current()
        if (UiState.spotify) Toast.makeText(context, tr("Черга Spotify лишилась на ПК – на телефоні грає лише YouTube Music"), Toast.LENGTH_LONG).show()
        // Pausing the PC is fire-and-forget: we do not wait for the answer (the PC may be gone), so
        // there is no double wait.
        savedPc(prefs)?.let { pc ->
            Thread { runCatching { Discovery.post(pc, "control", JSONObject().put("action", "pause")) } }.start()
        }
        prefs.edit().putString("mode", "local").apply()
        onSwitched()
    }

    fun switchToPc(pc: Discovery.Found) {
        if (pc.name == currentPc) return onDismiss()
        busy = pc.name
        error = null
        code = null
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val known = paired[pc.name]?.let { Discovery.find(context, Transfer.Pc(pc.base, it)) }
                    val ready = known ?: Discovery.pair(pc, Discovery.phoneName(context)) { code = it }.also { Discovery.remember(context, pc.name, it.token) }
                    if (!ctx.remoteMode && UiState.playing) Handoff.current()?.let {
                        // A PC in Spotify mode will not take a YouTube Music queue, but it can be
                        // controlled. Older Nota versions do not know the command.
                        val service = runCatching { Discovery.post(ready, "service_get", JSONObject()) }.getOrNull()
                        if (service != "spotify") Handoff.toPc(ready, it)
                    }
                    ready
                }
            }
            result.fold(
                onSuccess = { ready ->
                    prefs.edit().putString("pc_base", ready.base).putString("pc_token", ready.token)
                        .putString("pc_name", pc.name).putString("mode", "remote").apply()
                    onSwitched()
                },
                onFailure = {
                    busy = null
                    code = null
                    error = it.message ?: tr("Не вдалося підключитись")
                },
            )
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(), containerColor = tone.surfaceContainer) {
        Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
            Text(tr("Де грати"), style = type(24f, 750, 110f), color = tone.onSurface, modifier = Modifier.padding(start = 8.dp, bottom = 16.dp))
            val pcs = found.orEmpty().let { list ->
                if (currentPc != null && list.none { it.name == currentPc }) listOf(Discovery.Found(currentPc, prefs.getString("pc_base", "").orEmpty())) + list else list
            }
            val rows = listOf<Pair<String?, Discovery.Found?>>(null to null) + pcs.map { it.name to it }
            rows.forEachIndexed { i, (_, pc) ->
                val first = i == 0
                val last = i == rows.lastIndex && found != null && found!!.isNotEmpty()
                if (pc == null) {
                    DeviceRow(
                        Icons.Rounded.PhoneAndroid, tr("Цей телефон"), if (ctx.remoteMode) Discovery.phoneName(context) else tr("Грає тут"),
                        current = !ctx.remoteMode, busy = busy == "phone", first = first, last = rows.size == 1 && found != null,
                    ) { switchToPhone() }
                } else {
                    val subtitle = when {
                        pc.name == currentPc -> tr("Грає тут")
                        busy == pc.name && code != null -> tr("Код {code} – якщо на ПК такий самий, натисни там «Дозволити»", "code" to code)
                        busy == pc.name -> tr("Підключаюсь…")
                        paired[pc.name] != null -> tr("Nota на ПК")
                        else -> tr("Перше підключення – ПК спитає дозвіл")
                    }
                    DeviceRow(Icons.Rounded.Computer, pc.name, subtitle, current = pc.name == currentPc, busy = busy == pc.name, first = false, last = last) {
                        if (busy == null) switchToPc(pc)
                    }
                }
                Spacer(Modifier.height(2.dp))
            }
            when {
                found == null -> Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(4.dp, 4.dp, 28.dp, 28.dp)).background(tone.surfaceLow).padding(20.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Spinner(Modifier.size(24.dp))
                    Text(tr("Шукаю ПК з Nota в мережі…"), style = type(14f), color = tone.onSurfaceVariant)
                }
                found!!.isEmpty() -> Column(Modifier.padding(start = 8.dp, top = 12.dp)) {
                    Text(
                        tr("ПК з Nota не знайдено. Nota на ПК має бути запущена, а телефон – у тій самій Wi-Fi."),
                        style = type(14f, lineHeight = 1.5f), color = tone.onSurfaceVariant,
                    )
                    TextBtn(tr("Шукати ще раз"), { scan++ }, Modifier.padding(top = 4.dp))
                }
            }
            error?.let { Text(it, style = type(14f, 600), color = tone.primary, modifier = Modifier.padding(start = 8.dp, top = 12.dp)) }
        }
    }
}

private fun savedPc(prefs: android.content.SharedPreferences): Transfer.Pc? {
    val base = prefs.getString("pc_base", null) ?: return null
    val token = prefs.getString("pc_token", null) ?: return null
    return Transfer.Pc(base, token)
}

@Composable
private fun DeviceRow(icon: ImageVector, title: String, subtitle: String, current: Boolean, busy: Boolean, first: Boolean, last: Boolean, onClick: () -> Unit) {
    val top = if (current) 28.dp else if (first) 28.dp else 4.dp
    val bottom = if (current) 28.dp else if (last) 28.dp else 4.dp
    Row(
        Modifier.fillMaxWidth().heightIn(min = 72.dp)
            .clip(RoundedCornerShape(top, top, bottom, bottom))
            .background(if (current) tone.secondaryContainer else tone.surfaceLow)
            .clickable(onClick = onClick).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(Modifier.size(44.dp).clip(CircleShape).background(if (current) tone.primary else tone.surfaceHighest), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = if (current) tone.onPrimary else tone.onSurface, modifier = Modifier.size(24.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = type(16f, 650), color = if (current) tone.onSecondaryContainer else tone.onSurface, maxLines = 1)
            Text(subtitle, style = type(13f), color = if (current) tone.primary else tone.onSurfaceVariant, maxLines = 2)
        }
        if (busy) Spinner(Modifier.size(24.dp))
    }
}
