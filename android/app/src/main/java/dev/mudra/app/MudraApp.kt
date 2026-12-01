package dev.mudra.app

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.graphics.Bitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow

class MudraApp : Application() {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    lateinit var prefs: Prefs
    lateinit var discovery: Discovery
    lateinit var link: Link

    /** Latest sent frame, a few times a second, so the phone screen can show what it sends. */
    val preview = MutableStateFlow<Bitmap?>(null)
    val sentFps = MutableStateFlow(0)

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this, scope)
        discovery = Discovery(this)
        link = Link(prefs, discovery, scope)
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Camera streaming", NotificationManager.IMPORTANCE_LOW),
        )
    }

    companion object {
        const val CHANNEL = "stream"
    }
}
