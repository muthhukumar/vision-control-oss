package dev.mudra.app

import android.content.Context
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

private val Context.store by preferencesDataStore("mudra")

data class PairedDesktop(val id: String, val name: String, val host: String, val port: Int, val token: String)

data class PrefsData(
    val deviceId: String,
    val paired: List<PairedDesktop>,
    val lastDesktopId: String?,
    val frontCamera: Boolean,
)

/**
 * Settings and pairing tokens. Reads come from an in-memory copy (the hello message needs the
 * token synchronously); writes go to DataStore in the background.
 */
class Prefs(private val ctx: Context, private val scope: CoroutineScope) {
    private val kDevice = stringPreferencesKey("device_id")
    private val kPaired = stringPreferencesKey("paired")
    private val kLast = stringPreferencesKey("last_desktop")
    private val kFront = booleanPreferencesKey("front_camera")

    private val _data: MutableStateFlow<PrefsData> = MutableStateFlow(runBlocking { load() })
    val data: StateFlow<PrefsData> = _data

    private suspend fun load(): PrefsData {
        val p = ctx.store.data.first()
        val deviceId = p[kDevice] ?: UUID.randomUUID().toString().also { id -> ctx.store.edit { it[kDevice] = id } }
        return PrefsData(deviceId, decode(p[kPaired]), p[kLast], p[kFront] ?: true)
    }

    fun tokenFor(d: Desktop): String? = find(d)?.token

    fun find(d: Desktop): PairedDesktop? = _data.value.paired.let { list ->
        list.firstOrNull { d.id != null && it.id == d.id } ?: list.firstOrNull { it.host == d.host && it.port == d.port }
    }

    fun lastDesktop(): PairedDesktop? = _data.value.let { s -> s.paired.firstOrNull { it.id == s.lastDesktopId } }

    fun savePaired(p: PairedDesktop) = update { s ->
        s.copy(paired = s.paired.filterNot { it.id == p.id } + p, lastDesktopId = p.id)
    }

    /** Remembers where a known desktop lives now (its IP can change) and makes it the default. */
    fun touch(id: String, name: String, host: String, port: Int) = update { s ->
        s.copy(
            paired = s.paired.map { if (it.id == id) it.copy(name = name, host = host, port = port) else it },
            lastDesktopId = id,
        )
    }

    fun forget(d: Desktop) = update { s ->
        val gone = find(d)
        s.copy(paired = s.paired.filterNot { it == gone }, lastDesktopId = s.lastDesktopId.takeIf { it != gone?.id })
    }

    fun clearLast() = update { it.copy(lastDesktopId = null) }

    fun setFrontCamera(front: Boolean) = update { it.copy(frontCamera = front) }

    private fun update(f: (PrefsData) -> PrefsData) {
        val next = f(_data.value)
        _data.value = next
        scope.launch {
            ctx.store.edit {
                it[kPaired] = encode(next.paired)
                it[kFront] = next.frontCamera
                if (next.lastDesktopId != null) it[kLast] = next.lastDesktopId else it.remove(kLast)
            }
        }
    }

    private fun encode(list: List<PairedDesktop>) = JSONArray(list.map {
        JSONObject().put("id", it.id).put("name", it.name).put("host", it.host).put("port", it.port).put("token", it.token)
    }).toString()

    private fun decode(json: String?): List<PairedDesktop> = runCatching {
        val a = JSONArray(json ?: "[]")
        (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            PairedDesktop(o.getString("id"), o.getString("name"), o.getString("host"), o.getInt("port"), o.getString("token"))
        }
    }.getOrDefault(emptyList())
}
