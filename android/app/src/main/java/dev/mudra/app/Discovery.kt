package dev.mudra.app

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.util.ArrayDeque

/** A desktop running Mudra, found over mDNS or typed in by hand. `id` is null until it tells us. */
data class Desktop(val id: String?, val name: String, val host: String, val port: Int)

/**
 * Finds desktops advertising `_mudra._tcp` on the local network. Several parts of the app can
 * need discovery at once (the picker screen, a reconnecting link), so it is reference counted.
 */
class Discovery(ctx: Context) {
    private val nsd = ctx.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val wifi = ctx.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    private val lock = wifi.createMulticastLock("mudra-discovery").apply { setReferenceCounted(false) }

    private val _found = MutableStateFlow<List<Desktop>>(emptyList())
    val found: StateFlow<List<Desktop>> = _found

    private val users = mutableSetOf<String>()
    private var listener: NsdManager.DiscoveryListener? = null
    // The classic resolve API handles one request at a time.
    private val queue = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private val byService = mutableMapOf<String, Desktop>()

    @Synchronized
    fun acquire(user: String) {
        users += user
        if (listener == null) start()
    }

    @Synchronized
    fun release(user: String) {
        users -= user
        if (users.isEmpty()) stop()
    }

    private fun start() {
        lock.acquire()
        val l = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onServiceFound(info: NsdServiceInfo) = enqueue(info)
            override fun onServiceLost(info: NsdServiceInfo) = synchronized(this@Discovery) {
                byService.remove(info.serviceName)
                publish()
            }
        }
        listener = l
        runCatching { nsd.discoverServices(Protocol.SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, l) }
    }

    private fun stop() {
        listener?.let { runCatching { nsd.stopServiceDiscovery(it) } }
        listener = null
        if (lock.isHeld) lock.release()
        queue.clear()
        byService.clear()
        publish()
    }

    @Synchronized
    private fun enqueue(info: NsdServiceInfo) {
        queue.add(info)
        next()
    }

    @Synchronized
    @Suppress("DEPRECATION")
    private fun next() {
        if (resolving) return
        val info = queue.poll() ?: return
        resolving = true
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) = done()
            override fun onServiceResolved(info: NsdServiceInfo) {
                val host = info.host?.hostAddress
                if (host != null) synchronized(this@Discovery) {
                    val attr = info.attributes
                    val id = attr["id"]?.decodeToString()
                    val name = attr["name"]?.decodeToString() ?: info.serviceName
                    byService[info.serviceName] = Desktop(id, name, host, info.port)
                    publish()
                }
                done()
            }
        })
    }

    private fun done() {
        synchronized(this) { resolving = false }
        next()
    }

    private fun publish() {
        _found.value = byService.values.sortedBy { it.name.lowercase() }
    }

    fun lookup(id: String?): Desktop? = id?.let { i -> _found.value.firstOrNull { it.id == i } }
}
