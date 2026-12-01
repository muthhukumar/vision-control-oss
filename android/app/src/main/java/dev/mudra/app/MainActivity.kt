package dev.mudra.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.mudra.app.ui.MudraRoot
import dev.mudra.app.ui.MudraTheme
import dev.mudra.app.ui.UiActions
import dev.mudra.app.ui.UiModel

class MainActivity : ComponentActivity() {
    private val app get() = application as MudraApp
    private val hasCamera = mutableStateOf(false)

    private val askPermissions = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        hasCamera.value = cameraGranted()
        if (hasCamera.value) autoConnect()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        hasCamera.value = cameraGranted()

        val actions = UiActions(
            grant = ::requestPermissions,
            connect = ::connect,
            pair = { app.link.pair(it) },
            cancel = {
                userStopped = true
                app.link.disconnect()
            },
            forget = {
                userStopped = true
                app.link.forget()
            },
            flipCamera = { app.prefs.setFrontCamera(!app.prefs.data.value.frontCamera) },
            dim = ::dim,
        )

        setContent {
            val link by app.link.state.collectAsStateWithLifecycle()
            val found by app.discovery.found.collectAsStateWithLifecycle()
            val prefs by app.prefs.data.collectAsStateWithLifecycle()
            val preview by app.preview.collectAsStateWithLifecycle()
            val fps by app.sentFps.collectAsStateWithLifecycle()

            // Stay awake on the stand while connected; the Dim button covers the screen instead.
            LaunchedEffect(link is LinkState.Connected) {
                if (link is LinkState.Connected) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }

            MudraTheme {
                MudraRoot(
                    UiModel(hasCamera.value, link, found, prefs.paired, preview, fps, prefs.frontCamera),
                    actions,
                )
            }
        }
        if (hasCamera.value) autoConnect()
    }

    override fun onStart() {
        super.onStart()
        app.discovery.acquire("ui")
    }

    override fun onStop() {
        app.discovery.release("ui")
        super.onStop()
    }

    private fun cameraGranted() =
        ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    private fun requestPermissions() {
        val wanted = buildList {
            add(Manifest.permission.CAMERA)
            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
        }
        askPermissions.launch(wanted.toTypedArray())
    }

    /** Opening the app reconnects to the last computer, unless the user disconnected this session. */
    private fun autoConnect() {
        if (userStopped || app.link.state.value != LinkState.Idle) return
        val last = app.prefs.lastDesktop() ?: return
        connect(Desktop(last.id, last.name, last.host, last.port))
    }

    private fun connect(d: Desktop) {
        userStopped = false
        app.link.connect(d)
        // The camera foreground service may only start while the app is visible, which it is here.
        StreamService.start(this)
    }

    private fun dim(on: Boolean) {
        window.attributes = window.attributes.apply {
            screenBrightness = if (on) 0.01f else WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
    }

    private companion object {
        /** Survives activity re-creation but not the process, so a fresh launch auto-connects again. */
        var userStopped = false
    }
}
