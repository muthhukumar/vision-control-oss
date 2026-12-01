package dev.mudra.app.ui

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Cameraswitch
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.Laptop
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.WifiFind
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.mudra.app.Desktop
import dev.mudra.app.LinkState
import dev.mudra.app.PairedDesktop
import dev.mudra.app.Protocol

/** Everything the screens need, gathered by MainActivity. */
data class UiModel(
    val hasCamera: Boolean,
    val link: LinkState,
    val found: List<Desktop>,
    val paired: List<PairedDesktop>,
    val preview: Bitmap?,
    val sentFps: Int,
    val frontCamera: Boolean,
)

class UiActions(
    val grant: () -> Unit,
    val connect: (Desktop) -> Unit,
    val pair: (String) -> Unit,
    val cancel: () -> Unit,
    val forget: () -> Unit,
    val flipCamera: () -> Unit,
    val dim: (Boolean) -> Unit,
)

private enum class Screen { Permission, Picker, Connecting, Pair, Live, Failed }

@Composable
fun MudraRoot(m: UiModel, a: UiActions) {
    val p = LocalPalette.current
    val screen = when {
        !m.hasCamera -> Screen.Permission
        else -> when (m.link) {
            LinkState.Idle -> Screen.Picker
            is LinkState.Connecting -> Screen.Connecting
            is LinkState.NeedPair -> Screen.Pair
            is LinkState.Connected -> Screen.Live
            is LinkState.Failed -> Screen.Failed
        }
    }
    var dimmed by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(screen) { if (screen != Screen.Live && dimmed) { dimmed = false; a.dim(false) } }

    Box(Modifier.fillMaxSize().background(p.bg)) {
        AnimatedContent(
            targetState = screen,
            transitionSpec = {
                (fadeIn(tween(220)) + slideInVertically(tween(260)) { it / 24 }) togetherWith fadeOut(tween(150))
            },
            label = "screen",
            modifier = Modifier.fillMaxSize().safeDrawingPadding(),
        ) { s ->
            Column(
                Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().weight(1f)) {
                    when (s) {
                        Screen.Permission -> PermissionScreen(a.grant)
                        Screen.Picker -> PickerScreen(m.found, m.paired, a.connect)
                        Screen.Connecting -> (m.link as? LinkState.Connecting)?.let { ConnectingScreen(it, a.cancel) }
                        Screen.Pair -> (m.link as? LinkState.NeedPair)?.let { PairScreen(it, a.pair, a.cancel) }
                        Screen.Live -> (m.link as? LinkState.Connected)?.let {
                            LiveScreen(it, m, a, onDim = { dimmed = true; a.dim(true) })
                        }
                        Screen.Failed -> (m.link as? LinkState.Failed)?.let { FailedScreen(it, a.connect, a.cancel) }
                    }
                }
            }
        }
        AnimatedVisibility(dimmed, enter = fadeIn(tween(300)), exit = fadeOut(tween(200))) {
            DimOverlay((m.link as? LinkState.Connected)?.streaming == true) { dimmed = false; a.dim(false) }
        }
    }
}

// ---------- screens ----------

@Composable
private fun Brand(subtitle: String) {
    val p = LocalPalette.current
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(20.dp).border(5.dp, p.accent, CircleShape))
        Spacer(Modifier.size(10.dp))
        Text("Mudra", color = p.fg1, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
    }
    Spacer(Modifier.height(6.dp))
    Text(subtitle, color = p.fg3, fontSize = 14.sp)
    Spacer(Modifier.height(24.dp))
}

@Composable
private fun ColumnScope.PermissionScreen(grant: () -> Unit) {
    val p = LocalPalette.current
    Brand("Use this phone as the camera for Mudra on your computer.")
    Spacer(Modifier.weight(1f))
    IconBadge(Icons.Outlined.PhotoCamera)
    Spacer(Modifier.height(16.dp))
    Text("Camera access", color = p.fg1, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(6.dp))
    Text(
        "Mudra streams the camera to your computer over your Wi-Fi only. Nothing is recorded or uploaded.",
        color = p.fg2, fontSize = 15.sp,
    )
    Spacer(Modifier.weight(1f))
    PrimaryButton("Allow camera", Modifier.fillMaxWidth(), onClick = grant)
}

@Composable
private fun ColumnScope.PickerScreen(found: List<Desktop>, paired: List<PairedDesktop>, connect: (Desktop) -> Unit) {
    val p = LocalPalette.current
    val pairedIds = paired.map { it.id }.toSet()
    val unseen = paired.filter { pd -> found.none { it.id == pd.id } }
    var manual by rememberSaveable { mutableStateOf(false) }
    var address by rememberSaveable { mutableStateOf("") }

    Brand("Pick the computer this phone should be the camera for.")
    LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item { Label("On this Wi-Fi") }
        if (found.isEmpty()) {
            item {
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).border(1.dp, p.line, RoundedCornerShape(14.dp)).padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(18.dp), color = p.accent, strokeWidth = 2.dp)
                    Spacer(Modifier.size(12.dp))
                    Text("Looking for computers running Mudra…", color = p.fg2, fontSize = 14.sp)
                }
            }
        }
        items(found, key = { "f:${it.host}:${it.port}:${it.id}" }) { d ->
            DesktopRow(d.name, "${d.host}:${d.port}", paired = d.id in pairedIds, Modifier.animateItem()) { connect(d) }
        }
        if (unseen.isNotEmpty()) {
            item { Spacer(Modifier.height(10.dp)); Label("Paired, not seen right now") }
            items(unseen, key = { "p:${it.id}" }) { pd ->
                DesktopRow(pd.name, "Last seen at ${pd.host}", paired = true, Modifier.animateItem()) {
                    connect(Desktop(pd.id, pd.name, pd.host, pd.port))
                }
            }
        }
        item {
            Spacer(Modifier.height(10.dp))
            Text(
                if (manual) "Hide manual address" else "Can't see it? Enter its address",
                color = p.accent, fontSize = 14.sp, fontWeight = FontWeight.Medium,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { manual = !manual }.padding(vertical = 8.dp, horizontal = 4.dp),
            )
            AnimatedVisibility(manual, enter = expandVertically(tween(220)) + fadeIn(), exit = shrinkVertically(tween(180)) + fadeOut()) {
                Column {
                    Spacer(Modifier.height(4.dp))
                    Text("Shown at the bottom left of Mudra on your computer.", color = p.fg3, fontSize = 13.sp)
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Field(address, { address = it.trim() }, "192.168.1.20:${Protocol.DEFAULT_PORT}", KeyboardType.Uri, Modifier.weight(1f))
                        Spacer(Modifier.size(8.dp))
                        PrimaryButton("Connect", enabled = address.isNotBlank()) {
                            val host = address.substringBeforeLast(':', address).ifBlank { address }
                            val port = address.substringAfterLast(':', "").toIntOrNull() ?: Protocol.DEFAULT_PORT
                            connect(Desktop(null, host, host, port))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.ConnectingScreen(s: LinkState.Connecting, cancel: () -> Unit) {
    val p = LocalPalette.current
    Brand("Phone camera for Mudra")
    Spacer(Modifier.weight(1f))
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        CircularProgressIndicator(Modifier.size(36.dp), color = p.accent, strokeWidth = 3.dp, strokeCap = StrokeCap.Round)
        Spacer(Modifier.height(20.dp))
        Text("Connecting to ${s.desktop.name}", color = p.fg1, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        Spacer(Modifier.height(6.dp))
        Text("${s.desktop.host}:${s.desktop.port}", color = p.fg3, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
        AnimatedVisibility(s.attempt > 0) {
            Text(
                "Not reachable yet (try ${s.attempt + 1}). Is Mudra open on the computer, and on the same Wi-Fi?",
                color = p.warn, fontSize = 14.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 18.dp),
            )
        }
    }
    Spacer(Modifier.weight(1f))
    SecondaryButton("Cancel", Icons.Outlined.Close, Modifier.fillMaxWidth(), cancel)
}

@Composable
private fun ColumnScope.PairScreen(s: LinkState.NeedPair, submit: (String) -> Unit, cancel: () -> Unit) {
    val p = LocalPalette.current
    var code by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(s.attemptsLeft) { if (s.attemptsLeft != null) code = "" }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }

    Brand("Pair once, then it connects by itself.")
    IconBadge(Icons.Outlined.Link)
    Spacer(Modifier.height(16.dp))
    Text("Enter the code shown on ${s.desktop.name}", color = p.fg1, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(24.dp))
    BasicTextField(
        value = code,
        onValueChange = { v ->
            val digits = v.filter(Char::isDigit).take(6)
            code = digits
            if (digits.length == 6) submit(digits)
        },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
        modifier = Modifier.focusRequester(focus),
        decorationBox = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                repeat(6) { i ->
                    val ch = code.getOrNull(i)?.toString() ?: ""
                    val active = i == code.length
                    val border by animateColorAsState(if (active) p.accent else p.line, tween(180), label = "digit")
                    Box(
                        Modifier.weight(1f).aspectRatio(0.8f).clip(RoundedCornerShape(12.dp)).background(p.surface2)
                            .border(1.5.dp, border, RoundedCornerShape(12.dp)),
                        contentAlignment = Alignment.Center,
                    ) {
                        AnimatedContent(ch, transitionSpec = { scaleIn(spring(Spring.DampingRatioMediumBouncy)) + fadeIn() togetherWith fadeOut(tween(90)) }, label = "ch") {
                            Text(it, color = p.fg1, fontSize = 26.sp, fontWeight = FontWeight.SemiBold, fontFamily = FontFamily.Monospace)
                        }
                    }
                }
            }
        },
    )
    Spacer(Modifier.height(14.dp))
    AnimatedVisibility(s.attemptsLeft != null && s.attemptsLeft < 5) {
        Text("That code didn't match. ${s.attemptsLeft} tries left before the computer shows a new one.", color = p.warn, fontSize = 14.sp)
    }
    Spacer(Modifier.weight(1f))
    SecondaryButton("Cancel", Icons.Outlined.Close, Modifier.fillMaxWidth(), cancel)
}

@Composable
private fun ColumnScope.LiveScreen(s: LinkState.Connected, m: UiModel, a: UiActions, onDim: () -> Unit) {
    val p = LocalPalette.current
    val tally by animateColorAsState(if (s.streaming) p.accent else p.fg3, tween(250), label = "tally")
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(10.dp).clip(CircleShape).background(tally))
        Spacer(Modifier.size(10.dp))
        Column(Modifier.weight(1f)) {
            Text(if (s.streaming) "Streaming" else "Standby", color = p.fg1, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            Text("to ${s.desktop.name}", color = p.fg3, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        AnimatedVisibility(s.streaming, enter = fadeIn(), exit = fadeOut()) {
            Text("${m.sentFps} fps", color = p.fg2, fontSize = 13.sp, fontFamily = FontFamily.Monospace)
        }
    }
    Spacer(Modifier.height(18.dp))
    Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
        val bmp = m.preview
        val ratio = bmp?.let { it.width.toFloat() / it.height } ?: (3f / 4f)
        Viewfinder(Modifier.aspectRatio(ratio, matchHeightConstraintsFirst = ratio < 1f)) {
            if (s.streaming && bmp != null) {
                Image(
                    bmp.asImageBitmap(), contentDescription = "What this phone sends",
                    contentScale = ContentScale.Crop,
                    // Show the front camera like a mirror, the way people expect to see themselves.
                    modifier = Modifier.fillMaxSize().graphicsLayer { scaleX = if (m.frontCamera) -1f else 1f },
                )
            } else {
                Column(Modifier.padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(Icons.Outlined.Laptop, null, tint = p.fg3, modifier = Modifier.size(28.dp))
                    Spacer(Modifier.height(10.dp))
                    Text(
                        if (s.streaming) "Starting the camera…" else "The camera is off. ${s.desktop.name} is using another input; pick this phone there to start.",
                        color = p.fg2, fontSize = 14.sp, textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
    Spacer(Modifier.height(18.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        SecondaryButton(if (m.frontCamera) "Back camera" else "Front camera", Icons.Outlined.Cameraswitch, Modifier.weight(1f), a.flipCamera)
        SecondaryButton("Dim screen", Icons.Outlined.DarkMode, Modifier.weight(1f), onDim)
    }
    Spacer(Modifier.height(10.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        SecondaryButton("Disconnect", Icons.Outlined.LinkOff, Modifier.weight(1f), a.cancel)
        SecondaryButton("Forget", Icons.Outlined.Close, Modifier.weight(1f), a.forget, danger = true)
    }
}

@Composable
private fun ColumnScope.FailedScreen(s: LinkState.Failed, connect: (Desktop) -> Unit, back: () -> Unit) {
    val p = LocalPalette.current
    Brand("Phone camera for Mudra")
    Spacer(Modifier.weight(1f))
    IconBadge(Icons.Outlined.WifiFind, tint = p.danger)
    Spacer(Modifier.height(16.dp))
    Text("Couldn't connect to ${s.desktop.name}", color = p.fg1, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(6.dp))
    Text(s.message, color = p.fg2, fontSize = 15.sp)
    Spacer(Modifier.weight(1f))
    PrimaryButton("Try again", Modifier.fillMaxWidth()) { connect(s.desktop) }
    Spacer(Modifier.height(10.dp))
    SecondaryButton("Back", Icons.Outlined.Close, Modifier.fillMaxWidth(), back)
}

@Composable
private fun DimOverlay(streaming: Boolean, wake: () -> Unit) {
    Box(
        Modifier.fillMaxSize().background(Color.Black)
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = wake),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            if (streaming) "Streaming · tap to wake" else "Standby · tap to wake",
            color = Color.White.copy(alpha = 0.18f), fontSize = 13.sp,
        )
    }
}

// ---------- pieces ----------

@Composable
private fun Label(text: String) {
    Text(
        text.uppercase(), color = LocalPalette.current.fg3, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
        letterSpacing = 1.sp, modifier = Modifier.padding(start = 4.dp, bottom = 2.dp),
    )
}

@Composable
private fun DesktopRow(name: String, detail: String, paired: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val p = LocalPalette.current
    Row(
        modifier.fillMaxWidth().pressable(onClick).clip(RoundedCornerShape(14.dp)).background(p.surface)
            .border(1.dp, p.line, RoundedCornerShape(14.dp)).padding(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(40.dp).clip(RoundedCornerShape(11.dp)).background(p.accentSoft), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.Laptop, null, tint = p.accent, modifier = Modifier.size(22.dp))
        }
        Spacer(Modifier.size(12.dp))
        Column(Modifier.weight(1f)) {
            Text(name, color = p.fg1, fontSize = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, color = p.fg3, fontSize = 12.sp, fontFamily = FontFamily.Monospace, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (paired) {
            Text(
                "Paired", color = p.accent, fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
                modifier = Modifier.clip(RoundedCornerShape(99.dp)).background(p.accentSoft).padding(horizontal = 8.dp, vertical = 3.dp),
            )
        }
    }
}

@Composable
private fun IconBadge(icon: ImageVector, tint: Color = LocalPalette.current.accent) {
    Box(
        Modifier.size(52.dp).clip(RoundedCornerShape(14.dp)).background(tint.copy(alpha = 0.14f)),
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, tint = tint, modifier = Modifier.size(26.dp)) }
}

/** Viewfinder brackets around the preview, matching the desktop monitor. */
@Composable
private fun Viewfinder(modifier: Modifier, content: @Composable BoxScope.() -> Unit) {
    val p = LocalPalette.current
    Box(
        modifier.clip(RoundedCornerShape(18.dp)).background(p.surface).border(1.dp, p.line, RoundedCornerShape(18.dp))
            .drawWithContent {
                drawContent()
                val inset = 12.dp.toPx()
                val len = 18.dp.toPx()
                val w = 2.dp.toPx()
                val c = Color.White.copy(alpha = 0.35f)
                listOf(
                    Offset(inset, inset) to Offset(1f, 1f), Offset(size.width - inset, inset) to Offset(-1f, 1f),
                    Offset(inset, size.height - inset) to Offset(1f, -1f), Offset(size.width - inset, size.height - inset) to Offset(-1f, -1f),
                ).forEach { (o, d) ->
                    drawLine(c, o, Offset(o.x + d.x * len, o.y), w, StrokeCap.Round)
                    drawLine(c, o, Offset(o.x, o.y + d.y * len), w, StrokeCap.Round)
                }
            },
        contentAlignment = Alignment.Center,
        content = content,
    )
}

@Composable
private fun Field(value: String, onChange: (String) -> Unit, hint: String, type: KeyboardType, modifier: Modifier) {
    val p = LocalPalette.current
    BasicTextField(
        value, onChange, singleLine = true,
        textStyle = TextStyle(color = p.fg1, fontSize = 15.sp, fontFamily = FontFamily.Monospace),
        keyboardOptions = KeyboardOptions(keyboardType = type),
        cursorBrush = androidx.compose.ui.graphics.SolidColor(p.accent),
        modifier = modifier.clip(RoundedCornerShape(12.dp)).background(p.surface2).border(1.dp, p.line, RoundedCornerShape(12.dp))
            .heightIn(min = 48.dp).padding(horizontal = 14.dp, vertical = 14.dp),
        decorationBox = { inner ->
            if (value.isEmpty()) Text(hint, color = p.fg3, fontSize = 15.sp, fontFamily = FontFamily.Monospace)
            inner()
        },
    )
}

@Composable
private fun PrimaryButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val p = LocalPalette.current
    val bg by animateColorAsState(if (enabled) p.accent else p.surface2, tween(180), label = "btn")
    Box(
        modifier.pressable(onClick, enabled).clip(RoundedCornerShape(14.dp)).background(bg).heightIn(min = 48.dp).padding(horizontal = 20.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = if (enabled) p.accentInk else p.fg3, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun SecondaryButton(text: String, icon: ImageVector, modifier: Modifier = Modifier, onClick: () -> Unit, danger: Boolean = false) {
    val p = LocalPalette.current
    val fg = if (danger) p.danger else p.fg1
    Row(
        modifier.pressable(onClick).clip(RoundedCornerShape(14.dp)).background(p.surface).border(1.dp, p.line, RoundedCornerShape(14.dp))
            .heightIn(min = 48.dp).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Icon(icon, null, tint = fg, modifier = Modifier.size(18.dp))
        Spacer(Modifier.size(8.dp))
        Text(text, color = fg, fontSize = 14.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Click with a quick spring "press" scale instead of a ripple. */
@Composable
private fun Modifier.pressable(onClick: () -> Unit, enabled: Boolean = true): Modifier {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val s by animateFloatAsState(if (pressed) 0.96f else 1f, spring(dampingRatio = 0.6f, stiffness = 900f), label = "press")
    return this.scale(s).clickable(source, indication = null, enabled = enabled, onClick = onClick)
}
