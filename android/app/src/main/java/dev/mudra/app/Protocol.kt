package dev.mudra.app

import org.json.JSONObject
import java.nio.ByteBuffer

/** Wire protocol shared with the desktop. See docs/protocol.md. */
object Protocol {
    const val VERSION = 1
    const val SERVICE_TYPE = "_mudra._tcp"
    const val DEFAULT_PORT = 47821
    private const val HEADER_LEN = 12
    private const val FLAG_MIRRORED = 1

    fun hello(deviceId: String, name: String, token: String?) = JSONObject()
        .put("type", "hello").put("v", VERSION).put("device_id", deviceId).put("name", name)
        .put("token", token ?: JSONObject.NULL).toString()

    fun pair(code: String) = JSONObject().put("type", "pair").put("code", code).toString()

    fun pong(t: Long, tp: Long) = JSONObject().put("type", "pong").put("t", t).put("tp", tp).toString()

    /** `"MU"`, version, flags, capture time (ms, big-endian), then the JPEG bytes. */
    fun frame(jpeg: ByteArray, len: Int, mirrored: Boolean, capturedMs: Long): ByteArray =
        ByteBuffer.allocate(HEADER_LEN + len)
            .put('M'.code.toByte()).put('U'.code.toByte())
            .put(VERSION.toByte())
            .put(if (mirrored) FLAG_MIRRORED.toByte() else 0)
            .putLong(capturedMs)
            .put(jpeg, 0, len)
            .array()
}

/** What the desktop asks the phone to stream. */
data class StreamRequest(val width: Int, val height: Int, val fps: Int, val quality: Int)
