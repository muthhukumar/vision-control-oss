package dev.mudra.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Matrix
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CaptureRequest
import android.os.SystemClock
import android.util.Range
import android.util.Size
import androidx.annotation.OptIn
import androidx.camera.camera2.interop.Camera2CameraInfo
import androidx.camera.camera2.interop.Camera2Interop
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors

/**
 * Captures with CameraX, turns each frame upright, scales it to the size the desktop asked for,
 * JPEG-encodes it and hands it to the [Link]. Frames are dropped, never queued, when the encoder or
 * the network falls behind.
 */
class CameraStreamer(
    private val ctx: Context,
    private val owner: LifecycleOwner,
    private val app: MudraApp,
) {
    private val executor = Executors.newSingleThreadExecutor()
    private var provider: ProcessCameraProvider? = null
    private var analysis: ImageAnalysis? = null
    private var running: Pair<StreamRequest, Boolean>? = null
    private var rotation: Int = android.view.Surface.ROTATION_0

    @Volatile private var request: StreamRequest? = null
    @Volatile private var front = true
    private var lastSentAt = 0L
    private var lastPreviewAt = 0L
    private var windowStart = 0L
    private var windowFrames = 0
    private val jpeg = ByteArrayOutputStream(96 * 1024)

    /** Must be called on the main thread. */
    @OptIn(ExperimentalCamera2Interop::class)
    fun start(req: StreamRequest, useFront: Boolean) {
        if (running == req to useFront) return
        running = req to useFront
        request = req
        front = useFront
        val future = ProcessCameraProvider.getInstance(ctx)
        future.addListener({
            val p = future.get()
            provider = p
            if (running == null) return@addListener
            val selector = when {
                useFront && p.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) -> CameraSelector.DEFAULT_FRONT_CAMERA
                p.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) -> CameraSelector.DEFAULT_BACK_CAMERA
                else -> CameraSelector.DEFAULT_FRONT_CAMERA
            }
            front = selector == CameraSelector.DEFAULT_FRONT_CAMERA
            val builder = ImageAnalysis.Builder()
                .setResolutionSelector(
                    ResolutionSelector.Builder()
                        .setResolutionStrategy(
                            ResolutionStrategy(
                                Size(req.width, req.height),
                                ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER,
                            ),
                        )
                        .build(),
                )
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_RGBA_8888)
                .setTargetRotation(rotation)
            // Auto-exposure lowers the frame rate in dim rooms; a steady rate matters more for
            // tracking than a brighter picture, so pin it when the camera supports that.
            selector.filter(p.availableCameraInfos).firstOrNull()
                ?.let { Camera2CameraInfo.from(it).getCameraCharacteristic(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES) }
                ?.let { fpsRange(it, req.fps) }
                ?.let { Camera2Interop.Extender(builder).setCaptureRequestOption(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
            val a = builder.build()
            a.setAnalyzer(executor, ::analyze)
            p.unbindAll()
            runCatching { p.bindToLifecycle(owner, selector, a) }
            analysis = a
        }, ContextCompat.getMainExecutor(ctx))
    }

    fun stop() {
        running = null
        request = null
        analysis?.clearAnalyzer()
        analysis = null
        provider?.unbindAll()
        app.sentFps.value = 0
        app.preview.value = null
    }

    fun setRotation(r: Int) {
        rotation = r
        analysis?.targetRotation = r
    }

    fun shutdown() {
        stop()
        executor.shutdown()
    }

    private fun analyze(image: ImageProxy) {
        image.use { img ->
            val req = request ?: return
            val now = SystemClock.elapsedRealtime()
            // Only thin out cameras that run faster than asked (e.g. 60 fps for a 30 fps request).
            // A tight threshold here dropped normal 30 fps frames that arrived a few ms early.
            if (now - lastSentAt < 600L / req.fps) return
            val captured = System.currentTimeMillis()

            val frame = upright(img.toBitmap(), img.imageInfo.rotationDegrees, maxOf(req.width, req.height))
            jpeg.reset()
            frame.compress(Bitmap.CompressFormat.JPEG, req.quality, jpeg)
            val sent = app.link.sendFrame(Protocol.frame(jpeg.toByteArray(), jpeg.size(), front, captured))
            if (sent) lastSentAt = now

            if (now - lastPreviewAt > 200) {
                lastPreviewAt = now
                app.preview.value = frame
            }
            if (now - windowStart >= 1000) {
                app.sentFps.value = windowFrames
                windowFrames = 0
                windowStart = now
            }
            if (sent) windowFrames++
        }
    }

    /** A fixed `[fps, fps]` range if offered, else the supported range with the highest floor that reaches [fps]. */
    private fun fpsRange(ranges: Array<Range<Int>>, fps: Int): Range<Int>? =
        ranges.firstOrNull { it.lower == fps && it.upper == fps }
            ?: ranges.filter { it.upper >= fps }.maxByOrNull { it.lower }

    /** Rotates to upright and scales so the long side is at most [maxSide]. */
    private fun upright(src: Bitmap, degrees: Int, maxSide: Int): Bitmap {
        val scale = minOf(1f, maxSide.toFloat() / maxOf(src.width, src.height))
        if (degrees == 0 && scale == 1f) return src
        val m = Matrix().apply {
            postRotate(degrees.toFloat())
            postScale(scale, scale)
        }
        return Bitmap.createBitmap(src, 0, 0, src.width, src.height, m, true)
    }
}
