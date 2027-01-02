package com.niconex.rawvibes

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Redo
import androidx.compose.material.icons.automirrored.outlined.Undo
import androidx.compose.material.icons.automirrored.outlined.ViewSidebar
import androidx.compose.material.icons.outlined.BarChart
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Flare
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Compare
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.HdrOn
import androidx.compose.material.icons.outlined.IosShare
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarDefaults
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.runtime.key
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex

/**
 * The editor. A phone holds it upright, as Snapseed: the photo, the open tab's tools under the thumb and the tabs at the
 * bottom; a tool replaces both with its sliders. A tablet (or a phone on its side) gets the photo beside a floating panel
 * with the tab's tools open at once, which can be put away.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditorScreen(scale: Float, openSettings: () -> Unit) {
    val all = remember(Engine.constants) { tools() }
    var active by rememberSaveable { mutableStateOf<String?>(null) }
    var beside by rememberSaveable { mutableStateOf(true) }
    val tool = all.firstOrNull { it.id == active }
    val haptics = LocalHapticFeedback.current
    val section by remember { derivedStateOf(Section::current) }
    // Out here: closing a tool, or coming back to a tab, brings its tray back where it was scrolled to.
    val trays = Section.entries.associateWith { key(it) { rememberLazyListState() } }
    // Out here too: closing a mask's tool comes back to its adjustments, not to its shape.
    var adjust by rememberSaveable { mutableStateOf(false) }

    fun open(t: Tool?) {
        // The crop is edited on the photo while its tool is open.
        if ((tool?.id == "crop") != (t?.id == "crop")) Engine.cmd("cropEdit", "on" to (t?.id == "crop"))
        if (t != null) haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        active = t?.id
    }

    // Undo or a paste can turn the photo grey under a tool that only changes colours.
    val idle = tool != null && !tool.works()
    LaunchedEffect(idle) { if (idle) open(null) }

    BackHandler {
        when {
            tool != null -> open(null)
            // Beside a panel no tool is open: Back ends the crop, not the edit.
            Engine.s("crop")["editing"].bool -> Engine.cmd("cropEdit", "on" to false)
            section != Section.Photo -> Engine.cmd("tab", "tab" to Section.Photo.key)
            else -> leave()
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(backdrop() ?: surround())) {
        val wide = maxWidth >= 840.dp || (maxWidth > maxHeight && maxWidth >= 600.dp)
        val panel = if (maxWidth >= 1000.dp) 400.dp else 340.dp
        val titled = maxWidth >= 600.dp
        // At most this much under the photo: a long panel (LUT Lab, curves) scrolls, the photo stays in sight.
        val most = maxHeight * 0.55f
        // Upright, the crop tool is open exactly while the crop is edited, however that began (the tablet's card,
        // before a rotation).
        val editing by remember { derivedStateOf { Engine.s("crop")["editing"].bool } }
        LaunchedEffect(editing, wide) {
            if (!wide && editing != (active == "crop")) active = if (editing) "crop" else null
        }
        val slide = MaterialTheme.motionScheme.fastSpatialSpec<IntOffset>()
        val fade = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
        Column(Modifier.fillMaxSize()) {
            EditorBar(openSettings, showTitle = titled, panelShown = beside.takeIf { wide }) { beside = it }
            if (wide) {
                WideEditor(scale, all, section, panel, beside, Modifier.weight(1f))
            } else {
                var index by remember(active) { mutableIntStateOf(0) }
                val params = rememberParams(tool?.params)
                // Of the sliders that answer now: the finger moves one of them, the one picked or else the first.
                val live = params.filter { it.enabled() }
                val picked = params.getOrNull(index)?.takeIf { it.enabled() } ?: live.firstOrNull()
                val at = maxOf(0, params.indexOf(picked))
                val adjuster = tool?.let { Adjuster(live, maxOf(0, live.indexOf(picked))) { i -> index = params.indexOf(live[i]) } }
                // Without a tool, the finger draws the masks on the Masks tab; with one it moves the tool's slider.
                PhotoCanvas(scale, adjuster, Modifier.weight(1f).fillMaxWidth(), masking = section == Section.Masks && tool == null)
                AnimatedContent(
                    tool,
                    transitionSpec = {
                        (slideInVertically(slide) { it / 3 } + fadeIn(fade)).togetherWith(slideOutVertically(slide) { it / 3 } + fadeOut(fade))
                    },
                    contentKey = { it?.id },
                    label = "tools",
                ) { t ->
                    if (t == null) SectionTray(all, section, trays, most, adjust, { adjust = it }, ::open) else ToolPanel(t, at, most, { index = it }) { open(null) }
                }
            }
        }
    }
}

/** The photo with the tools' panel floating beside it, while `shown`. */
@Composable
private fun WideEditor(scale: Float, all: List<Tool>, section: Section, panel: Dp, shown: Boolean, modifier: Modifier) {
    val gap = 12.dp
    val slide = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
    // Hidden, the panel keeps where it was scrolled to and which cards were open.
    val kept = rememberSaveableStateHolder()
    val backdrop = backdrop()
    DisposableEffect(backdrop) {
        navigationOnLight = backdrop?.let { it == Color.White }
        onDispose { navigationOnLight = null }
    }
    Box(modifier.windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Horizontal))) {
        // The photo moves aside at once and the panel slides: resized on the way, the photo would be rendered at every step.
        PhotoCanvas(
            scale, null, Modifier.fillMaxSize().navigationBarsPadding().padding(end = if (shown) panel + gap else 0.dp),
            masking = section == Section.Masks,
        )
        AnimatedVisibility(shown, Modifier.align(Alignment.CenterEnd), enter = slideInHorizontally(slide) { it }, exit = slideOutHorizontally(slide) { it }) {
            kept.SaveableStateProvider("panel") {
                SidePanel(
                    all, section,
                    Modifier.padding(top = gap, end = gap).windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets(bottom = gap)))
                        .width(panel).fillMaxHeight(),
                )
            }
        }
    }
}

@Composable
private fun Scrolled(most: Dp, content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().heightIn(max = most).verticalScroll(rememberScrollState()).padding(top = 12.dp), content = content)

/** The bottom of a phone's screen: what the open tab offers, and the tabs. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SectionTray(
    all: List<Tool>, section: Section, trays: Map<Section, LazyListState>, most: Dp,
    adjust: Boolean, setAdjust: (Boolean) -> Unit, open: (Tool) -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)) {
        Column(Modifier.imePadding()) {
            AnimatedContent(section, label = "tab") { s ->
                val tray = @Composable { ToolTray(all.filter { it.on(s) }, trays.getValue(s), open) }
                val inset = Modifier.padding(horizontal = 16.dp)
                when (s) {
                    Section.Photo -> tray()
                    Section.Grade -> Column {
                        Box(Modifier.padding(start = 20.dp, end = 20.dp, top = 12.dp)) { Hint(tr("In the exported LUT")) }
                        tray()
                    }
                    Section.Masks -> Scrolled(most) { MasksTray(inset, adjust, setAdjust, tray) }
                    Section.Meta -> Scrolled(most) { Column(inset) { InfoContent() } }
                    Section.Lab -> Scrolled(most) { Column(inset.padding(bottom = 12.dp)) { LabPanel() } }
                }
            }
            // Not over a keyboard: there is little room left, and it is for the field.
            if (!WindowInsets.isImeVisible) SectionBar(section, ShortNavigationBarDefaults.windowInsets)
        }
    }
}

/** The editor's tabs, an icon over each name. */
@Composable
private fun SectionBar(section: Section, insets: WindowInsets) {
    ShortNavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer, windowInsets = insets) {
        for (s in Section.entries) {
            ShortNavigationBarItem(
                selected = s == section,
                onClick = felt(HapticFeedbackType.SegmentTick) { Engine.cmd("tab", "tab" to s.key) },
                icon = { Icon(s.icon, null) },
                label = { Text(tr(s.label), maxLines = 1) },
            )
        }
    }
}

/** The photo's name, back to the photos, undo and redo, the before (held), the export, the panel's switch and a menu. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun EditorBar(openSettings: () -> Unit, showTitle: Boolean, panelShown: Boolean?, showPanel: (Boolean) -> Unit) {
    val haptics = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    val hasPhoto = Engine.s("hasPhoto").bool
    TopAppBar(
        title = {
            if (showTitle) Text(Engine.s("title").string ?: "", maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
        },
        navigationIcon = {
            IconButton(::leave) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, tr("Back to the photos")) }
        },
        actions = {
            IconButton(felt(HapticFeedbackType.Confirm) { Engine.cmd("undo") }, enabled = Engine.s("undo").bool) {
                Icon(Icons.AutoMirrored.Outlined.Undo, tr("Undo"))
            }
            IconButton(felt(HapticFeedbackType.Confirm) { Engine.cmd("redo") }, enabled = Engine.s("redo").bool) {
                Icon(Icons.AutoMirrored.Outlined.Redo, tr("Redo"))
            }
            // Held, the photo as it was: let go, as it is now.
            Box(
                Modifier
                    .size(48.dp)
                    .semantics { contentDescription = tr("Hold to see the original") }
                    .pointerInput(hasPhoto) {
                        if (!hasPhoto) return@pointerInput
                        detectTapGestures(onPress = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            // The whole photo before (the split only moves while comparing).
                            Engine.cmd("compare", "on" to true)
                            Engine.cmd("split", "x" to 1.0)
                            tryAwaitRelease()
                            Engine.cmd("compare", "on" to false)
                        })
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Outlined.Compare, null, Modifier.alpha(if (hasPhoto) 1f else 0.38f))
            }
            val exporting = part("export", "busy").bool
            // While one runs, how far it is; a tap shows its sheet again.
            // Filled: with some system colours the tonal one is nearly the bar's.
            Button(felt { Engine.cmd("exportPhoto") }, enabled = hasPhoto || exporting) {
                if (exporting) {
                    val ink = LocalContentColor.current
                    CircularProgressIndicator(
                        { (Engine.s("export")["progress"].double ?: 0.0).toFloat() },
                        Modifier.size(ButtonDefaults.IconSize),
                        color = ink, strokeWidth = 2.dp, trackColor = ink.copy(alpha = 0.3f),
                    )
                } else {
                    Icon(Icons.Outlined.IosShare, null, Modifier.size(ButtonDefaults.IconSize))
                }
                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                Text(tr("Export"))
            }
            if (panelShown != null) IconToggleButton(panelShown, feltSwitch(showPanel)) {
                Icon(Icons.AutoMirrored.Outlined.ViewSidebar, if (panelShown) tr("Hide panel") else tr("Show panel"))
            }
            IconButton({ menu = true }) { Icon(Icons.Outlined.MoreVert, tr("More")) }
            DropdownMenu(menu, { menu = false }) {
                val close = { menu = false }
                MenuItem(tr("As in camera"), Icons.Outlined.CameraAlt, close, Engine.s("raw").bool) { Engine.cmd("asInCamera") }
                MenuItem(tr("Copy Edits"), Icons.Outlined.ContentCopy, close, hasPhoto) { Engine.cmd("copyEdits") }
                MenuItem(tr("Paste Edits"), Icons.Outlined.ContentPaste, close, Engine.s("clipboard").bool) { Engine.cmd("pasteEdits") }
                MenuItem(tr("Reset All Edits"), Icons.Outlined.RestartAlt, close, hasPhoto, type = HapticFeedbackType.Reject) { Engine.cmd("resetAll") }
                HorizontalDivider()
                // What to watch the exposure by: a scope in the photo's corner, and the clipped areas painted on it.
                val context = LocalContext.current
                val clipping = Engine.s("overlay").bool
                MenuItem(tr("Scopes"), Icons.Outlined.BarChart, close, on = Prefs.scopes) { Prefs.setScopes(context, !Prefs.scopes) }
                MenuItem(tr("Clipping warning"), Icons.Outlined.Flare, close, on = clipping) { Engine.cmd("overlay", "on" to !clipping) }
                val hdr = Engine.s("hdrPreview").bool
                if (hdrScreen()) MenuItem(tr("HDR preview"), Icons.Outlined.HdrOn, close, on = hdr) { Engine.cmd("hdrPreview", "on" to !hdr) }
                HorizontalDivider()
                MenuItem(tr("Preferences"), Icons.Outlined.Settings, close, run = openSettings)
            }
        },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = surround()),
    )
}

/** Behind the photo: near black, or grey in the light theme, where white would make every photo look dark. */
@Composable
private fun surround() = MaterialTheme.colorScheme.run { if (darkTheme()) surfaceContainerLowest else surfaceDim }

/** The plain colour chosen for behind the photo (the desktop's "Preview background"), or null for the theme's own. */
@Composable
fun backdrop(): Color? = when (part("prefs", "background").string) {
    "black" -> Color.Black
    "white" -> Color.White
    else -> null
}

/** Whether the system's navigation icons lie on something light, where that may not go with the theme: the activity sets them. */
var navigationOnLight by mutableStateOf<Boolean?>(null)
    private set

/** Back to the photos. */
private fun leave() = Engine.cmd("libraryShow")

/** Whether the tool works on the photo open: development tools need a RAW, colour tools a photo in colour. */
private fun Tool.usable(): Boolean = Engine.s("hasPhoto").bool && works() && (!raw || Engine.s("raw").bool) && !(id == "crop" && Engine.s("chart").bool)

/** The photo open is not a RAW (known only once it is loaded). */
private fun developed(): Boolean = Engine.s("canvas").string == "image" && Engine.s("hasPhoto").bool && !Engine.s("raw").bool

/** The grade's tools that also act on a mask (`GradeTools(mask: true)`). */
private val maskTools = setOf("warmth", "tone", "curves", "wheels", "color", "selective", "huecurves", "skin", "film", "mixer")

/** Whether tab `s` offers the tool: the Masks tab the grade's that act on a mask too, and none a photo cannot use. */
private fun Tool.on(s: Section): Boolean = (phase.section == s || (s == Section.Masks && id in maskTools)) && !(raw && developed())

/** Whether it shows its eye: never on a mask, as the eyes are the photo's. */
private fun Tool.hasEye(): Boolean = eye.isNotEmpty() && eyed() && Section.current() != Section.Masks

private fun Tool.off(): Boolean = hasEye() && eye in Engine.s("off").strings

/** The tools in a row under the thumb, in their phases' order, each phase named over its first. */
@Composable
private fun ToolTray(all: List<Tool>, state: LazyListState, open: (Tool) -> Unit) {
    Column {
        if (all.any { it.phase.section == Section.Photo } && developed()) {
            Box(Modifier.padding(start = 20.dp, end = 20.dp, top = 12.dp)) { Hint(tr("RAW development: open a RAW file to use it")) }
        }
        LazyRow(
            Modifier.fillMaxWidth(),
            state = state,
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            itemsIndexed(all, key = { _, t -> t.id }) { i, t ->
                val first = i == 0 || all[i - 1].phase != t.phase
                Row {
                    Column {
                        // Wider than its tile: it runs on over the next ones, which have none.
                        Text(
                            if (first) tr(t.phase.label) else "",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                            maxLines = 1,
                            softWrap = false,
                            modifier = Modifier.width(76.dp).wrapContentWidth(Alignment.Start, unbounded = true).padding(start = 8.dp, bottom = 4.dp),
                        )
                        ToolTile(t, open)
                    }
                    if (i < all.lastIndex && all[i + 1].phase != t.phase) Spacer(Modifier.width(12.dp))
                }
            }
        }
    }
}

@Composable
private fun ToolTile(t: Tool, open: (Tool) -> Unit) {
    val usable = t.usable()
    Column(
        Modifier
            .width(76.dp)
            .clip(RoundedCornerShape(20.dp))
            .clickable(enabled = usable, role = Role.Button) { open(t) }
            .padding(vertical = 6.dp)
            .alpha(if (usable) 1f else 0.38f),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = if (t.off()) MaterialTheme.colorScheme.surfaceContainerHighest else MaterialTheme.colorScheme.secondaryContainer,
            modifier = Modifier.size(52.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(t.icon, null, tint = MaterialTheme.colorScheme.onSecondaryContainer)
                // A dot on the tools that change the photo: where the edits are, at a glance.
                val params = rememberParams(t.all)
                val moved by remember(params) { derivedStateOf { params.any(Param::moved) || t.changes() } }
                if (usable && moved) {
                    Box(Modifier.align(Alignment.TopEnd).padding(7.dp).size(8.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        // Long names ("Bilanciamento del bianco") break at a syllable, not anywhere.
        Text(
            t.name,
            style = MaterialTheme.typography.labelMedium.copy(hyphens = Hyphens.Auto, lineBreak = LineBreak.Paragraph),
            maxLines = 2,
            textAlign = TextAlign.Center,
            minLines = 2,
        )
    }
}

/** The eye that switches a tool's section off and on, as on the desktop. */
@Composable
private fun EyeButton(t: Tool) {
    if (!t.hasEye()) return
    val off = t.off()
    IconToggleButton(!off, feltSwitch { Engine.cmd("off", "key" to t.eye, "off" to !it) }) {
        Icon(if (off) Icons.Outlined.VisibilityOff else Icons.Outlined.Visibility, if (off) tr("Enable section") else tr("Disable section"))
    }
}

/** Those a reset puts back: one that does not answer now keeps its value. */
private fun List<Param>.resettable() = filter { it.moved() && it.enabled() }

/** A tool open on a phone: its name and actions, what it offers over its sliders, the sliders as chips, one slider large. */
@Composable
private fun ToolPanel(t: Tool, index: Int, most: Dp, select: (Int) -> Unit, done: () -> Unit) {
    val params = rememberParams(t.params)
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)) {
        Column(
            Modifier.fillMaxWidth().imePadding().heightIn(max = most).verticalScroll(rememberScrollState()).navigationBarsPadding()
                .padding(horizontal = 16.dp).padding(top = 8.dp, bottom = 12.dp).animateContentSize(),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(t.icon, null, tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.width(12.dp))
                Text(t.name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                EyeButton(t)
                // One slider has its own; this is for all of them together.
                if (params.size > 1) {
                    val all = rememberParams(t.all)
                    val moved by remember(all) { derivedStateOf { all.resettable().isNotEmpty() } }
                    IconButton(felt(HapticFeedbackType.Reject) { all.resettable().forEach { it.send(it.rest()) } }, enabled = moved) { Icon(Icons.Outlined.RestartAlt, tr("Reset all")) }
                }
                FilledIconButton(felt(HapticFeedbackType.Confirm, done), shapes = IconButtonDefaults.shapes()) { Icon(Icons.Outlined.Check, tr("Done")) }
            }
            ToolExtras(t, index)
            if (t.stacked) params.forEach { ParamSlider(it) } else ParamPicker(params, index, select)
            ToolNotes(t)
            if (t.id != "crop") when {
                params.size > 1 -> Hint(tr("Or drag across the photo; up or down picks another slider."))
                params.size == 1 -> Hint(tr("Or drag across the photo."))
            }
        }
    }
}

/** The tablet's floating panel: the tabs, and the open one's tools, each a card with all its sliders. */
@Composable
private fun SidePanel(all: List<Tool>, section: Section, modifier: Modifier) {
    Surface(modifier, color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(28.dp), shadowElevation = 6.dp) {
        Column(Modifier.imePadding()) {
            // Over the list: what has scrolled up behind the tabs would hide them from a screen reader.
            Box(Modifier.zIndex(1f).padding(top = 4.dp)) { SectionBar(section, WindowInsets(0)) }
            val adjusts = section != Section.Masks || !Engine.s("masks")["selected"].isNull
            val shown = if (adjusts) all.filter { it.on(section) } else emptyList()
            key(section) {
                LazyColumn(
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    item {
                        when (section) {
                            Section.Masks -> MasksPanel()
                            Section.Meta -> InfoContent()
                            Section.Lab -> LabPanel()
                            Section.Photo -> if (developed()) Hint(tr("RAW development: open a RAW file to use it"))
                            Section.Grade -> Hint(tr("In the exported LUT"))
                        }
                    }
                    items(shown, key = { it.id }) { ToolCard(it) }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ToolCard(t: Tool) {
    var open by rememberSaveable(t.id) { mutableStateOf(t.phase != Phase.Effects) }
    val usable = t.usable()
    val shown = open && usable
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh, shape = RoundedCornerShape(20.dp), modifier = Modifier.alpha(if (usable) 1f else 0.5f)) {
        Column(Modifier.animateContentSize(MaterialTheme.motionScheme.defaultSpatialSpec())) {
            Row(
                Modifier.fillMaxWidth().clickable(usable, role = Role.Button) { open = !open }.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(t.icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(12.dp))
                Text(t.name, style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                if (usable) EyeButton(t)
                Icon(if (shown) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore, null, Modifier.padding(12.dp))
            }
            if (shown) {
                Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp)) {
                    if (t.id == "crop") {
                        val editing = Engine.s("crop")["editing"].bool
                        ToggleButton(editing, feltSwitch { Engine.cmd("cropEdit", "on" to it) }, modifier = Modifier.padding(bottom = 4.dp)) { Text(tr("Edit crop")) }
                    }
                    ToolExtras(t)
                    rememberParams(t.params).forEach { ParamSlider(it) }
                    ToolNotes(t)
                }
            }
        }
    }
}
