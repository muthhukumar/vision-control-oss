package dev.mudra.app

import android.app.Notification
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.view.OrientationEventListener
import android.view.Surface
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Keeps the link and the camera alive while the phone sits on its stand, including with the screen
 * dimmed or off. It runs while a desktop is connected and stops itself when the link goes idle.
 */
class StreamService : LifecycleService() {
    private val app get() = application as MudraApp
    private lateinit var streamer: CameraStreamer
    private lateinit var orientation: OrientationEventListener
    private var wifiLock: WifiManager.WifiLock? = null
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onCreate() {
        super.onCreate()
        startInForeground(getString(R.string.app_name), "Connecting…")
        streamer = CameraStreamer(this, this, app)

        lifecycleScope.launch {
            val front = app.prefs.data.map { it.frontCamera }.distinctUntilChanged()
            app.link.stream.combine(front) { req, f -> req to f }.collect { (req, f) ->
                if (req != null) streamer.start(req, f) else streamer.stop()
            }
        }
        lifecycleScope.launch {
            app.link.state.collect { s ->
                when (s) {
                    LinkState.Idle -> stopSelf()
                    is LinkState.Connecting -> notify("Connecting to ${s.desktop.name}…")
                    is LinkState.NeedPair -> notify("Pairing with ${s.desktop.name}")
                    is LinkState.Connected -> notify(if (s.streaming) "Streaming to ${s.desktop.name}" else "Standby · ${s.desktop.name}")
                    is LinkState.Failed -> notify(s.message)
                }
            }
        }

        orientation = object : OrientationEventListener(this) {
            override fun onOrientationChanged(deg: Int) {
                if (deg == ORIENTATION_UNKNOWN) return
                streamer.setRotation(
                    when ((deg + 45) / 90 % 4) {
                        1 -> Surface.ROTATION_270
                        2 -> Surface.ROTATION_180
                        3 -> Surface.ROTATION_90
                        else -> Surface.ROTATION_0
                    },
                )
            }
        }
        if (orientation.canDetectOrientation()) orientation.enable()

        // Keep Wi-Fi in its low-latency mode and the CPU awake while the screen is off.
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        @Suppress("DEPRECATION")
        val mode = if (Build.VERSION.SDK_INT >= 29) WifiManager.WIFI_MODE_FULL_LOW_LATENCY else WifiManager.WIFI_MODE_FULL_HIGH_PERF
        wifiLock = wifi.createWifiLock(mode, "mudra:stream").apply { acquire() }
        wakeLock = (getSystemService(Context.POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "mudra:stream").apply { acquire() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        if (intent?.action == ACTION_STOP) {
            app.link.disconnect()
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent): IBinder? = super.onBind(intent)

    override fun onDestroy() {
        orientation.disable()
        streamer.shutdown()
        wifiLock?.takeIf { it.isHeld }?.release()
        wakeLock?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    private fun build(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, StreamService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, MudraApp.CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_mudra)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setContentIntent(open)
            .addAction(0, "Disconnect", stop)
            .build()
    }

    private fun startInForeground(title: String, text: String) {
        val n = build(text)
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA)
        } else {
            startForeground(NOTIFICATION_ID, n)
        }
    }

    private fun notify(text: String) {
        getSystemService(android.app.NotificationManager::class.java).notify(NOTIFICATION_ID, build(text))
    }

    companion object {
        private const val NOTIFICATION_ID = 1
        private const val ACTION_STOP = "dev.mudra.app.STOP"

        fun start(ctx: Context) {
            ContextCompat.startForegroundService(ctx, Intent(ctx, StreamService::class.java))
        }
    }
}
