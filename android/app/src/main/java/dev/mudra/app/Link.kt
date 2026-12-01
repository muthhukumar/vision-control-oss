package dev.mudra.app

import android.os.Build
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.util.concurrent.TimeUnit

sealed interface LinkState {
    data object Idle : LinkState
    data class Connecting(val desktop: Desktop, val attempt: Int, val error: String?) : LinkState
    /** `attemptsLeft` is null before the first try. */
    data class NeedPair(val desktop: Desktop, val attemptsLeft: Int?) : LinkState
    data class Connected(val desktop: Desktop, val streaming: Boolean) : LinkState
    data class Failed(val desktop: Desktop, val message: String) : LinkState
}

/**
 * The WebSocket connection to one desktop. It reconnects by itself until [disconnect] is called,
 * re-resolving the desktop's address through [Discovery] in case its IP changed.
 */
class Link(private val prefs: Prefs, private val discovery: Discovery, private val scope: CoroutineScope) {
    private val client = OkHttpClient.Builder()
        .connectTimeout(4, TimeUnit.SECONDS)
        .pingInterval(5, TimeUnit.SECONDS)
        .build()

    private val _state = MutableStateFlow<LinkState>(LinkState.Idle)
    val state: StateFlow<LinkState> = _state

    /** Non-null while the desktop wants frames from this phone. */
    private val _stream = MutableStateFlow<StreamRequest?>(null)
    val stream: StateFlow<StreamRequest?> = _stream

    private var target: Desktop? = null
    private var socket: WebSocket? = null
    private var retry: Job? = null
    private var attempt = 0

    @Synchronized
    fun connect(d: Desktop) {
        retry?.cancel()
        socket?.cancel()
        target = d
        attempt = 0
        discovery.acquire(TAG)
        open(null)
    }

    @Synchronized
    fun disconnect() {
        retry?.cancel()
        target = null
        socket?.close(1000, null)
        socket = null
        _stream.value = null
        _state.value = LinkState.Idle
        discovery.release(TAG)
    }

    /** Stops and forgets this desktop, so the app won't auto-connect to it again. */
    fun forget() {
        target?.let { prefs.forget(it) }
        disconnect()
    }

    fun pair(code: String) {
        socket?.send(Protocol.pair(code))
    }

    /** Drops the frame instead of queueing when Wi-Fi can't keep up, so latency stays low. */
    fun sendFrame(bytes: ByteArray): Boolean {
        val s = socket ?: return false
        if (s.queueSize() > MAX_QUEUE_BYTES) return false
        return s.send(bytes.toByteString())
    }

    private fun open(error: String?) {
        val t = target ?: return
        // A known desktop may have moved to a new IP; prefer what discovery sees right now.
        val d = discovery.lookup(t.id)?.let { t.copy(host = it.host, port = it.port, name = it.name) } ?: t
        target = d
        _state.value = LinkState.Connecting(d, attempt, error)
        val req = Request.Builder().url("ws://${hostForUrl(d.host)}:${d.port}/").build()
        socket = client.newWebSocket(req, Listener())
    }

    private fun scheduleRetry(error: String?) {
        if (target == null) return
        attempt++
        val wait = (attempt * 1000L).coerceAtMost(5000L)
        retry?.cancel()
        retry = scope.launch {
            delay(wait)
            synchronized(this@Link) { open(error) }
        }
    }

    private inner class Listener : WebSocketListener() {
        private fun current(ws: WebSocket) = ws === socket

        override fun onOpen(ws: WebSocket, response: Response) {
            val d = target ?: return
            ws.send(Protocol.hello(prefs.data.value.deviceId, Build.MODEL ?: "Android phone", prefs.tokenFor(d)))
        }

        override fun onMessage(ws: WebSocket, text: String) {
            if (!current(ws)) return
            val m = runCatching { JSONObject(text) }.getOrNull() ?: return
            val d = target ?: return
            when (m.optString("type")) {
                "welcome" -> {
                    val known = d.copy(id = m.getString("desktop_id"), name = m.getString("desktop_name"))
                    synchronized(this@Link) { target = known; attempt = 0 }
                    prefs.touch(known.id!!, known.name, known.host, known.port)
                    _state.value = LinkState.Connected(known, streaming = _stream.value != null)
                }
                "need_pair" -> {
                    // Any token we had was rejected (the desktop forgot this phone), so drop it.
                    if (prefs.find(d) != null) prefs.forget(d)
                    _state.value = LinkState.NeedPair(d.copy(name = m.optString("desktop_name", d.name)), null)
                }
                "pair_failed" -> _state.value = LinkState.NeedPair(d, m.getInt("attempts_left"))
                "paired" -> {
                    val known = d.copy(id = m.getString("desktop_id"), name = m.getString("desktop_name"))
                    synchronized(this@Link) { target = known; attempt = 0 }
                    prefs.savePaired(PairedDesktop(known.id!!, known.name, known.host, known.port, m.getString("token")))
                    _state.value = LinkState.Connected(known, streaming = false)
                }
                "stream" -> {
                    _stream.value = StreamRequest(m.getInt("width"), m.getInt("height"), m.getInt("fps"), m.getInt("quality"))
                    _state.value = LinkState.Connected(d, streaming = true)
                }
                "pause" -> {
                    _stream.value = null
                    _state.value = LinkState.Connected(d, streaming = false)
                }
                "ping" -> ws.send(Protocol.pong(m.getLong("t"), System.currentTimeMillis()))
                "error" -> synchronized(this@Link) {
                    _state.value = LinkState.Failed(d, m.optString("message", "The desktop refused the connection."))
                    target = null
                    _stream.value = null
                    ws.close(1000, null)
                }
            }
        }

        override fun onMessage(ws: WebSocket, bytes: ByteString) {}

        override fun onClosing(ws: WebSocket, code: Int, reason: String) {
            ws.close(1000, null)
        }

        override fun onClosed(ws: WebSocket, code: Int, reason: String) = lost(ws, null)

        override fun onFailure(ws: WebSocket, t: Throwable, response: Response?) =
            lost(ws, t.message ?: t.javaClass.simpleName)

        private fun lost(ws: WebSocket, error: String?) {
            synchronized(this@Link) {
                if (!current(ws)) return
                socket = null
                _stream.value = null
                scheduleRetry(error)
            }
        }
    }

    private fun hostForUrl(host: String) = if (host.contains(':')) "[$host]" else host

    private companion object {
        const val TAG = "link"
        const val MAX_QUEUE_BYTES = 256 * 1024L
    }
}
