package com.niconex.rawvibes

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.distinctUntilChanged

/**
 * The photos of a folder, to pick one to edit (`LibraryView.swift`): a grid of thumbnails and the folders under it. A tap
 * opens the photo; on a phone one photo at a time is the way, so there is no picking several.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LibraryScreen(openSettings: () -> Unit) {
    val lib = Engine.library
    val photos = Engine.libraryPhotos
    val folders = lib["folders"].array
    val crumbs = lib["crumbs"].array
    val haptics = LocalHapticFeedback.current
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    fun act(a: Any) = Engine.cmd("library", "act" to a)

    if (lib["dir"].isNull) return Welcome()

    // The photo just edited is still the editor's selection, which the count would name: here nothing is ever selected.
    LaunchedEffect(lib["dir"].string) { act("Clear") }

    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            LargeFlexibleTopAppBar(
                title = { Text(crumbs.lastOrNull()["name"].string ?: "RawVibes", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                subtitle = { Text(lib["count"].string ?: "") },
                navigationIcon = {
                    if (crumbs.size > 1) IconButton(felt { act("Up") }) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, tr("Folder above")) }
                },
                actions = {
                    IconButton({ Engine.cmd("libraryChoose") }) { Icon(Icons.Outlined.CreateNewFolder, tr("Open Folder…")) }
                    IconButton(openSettings) { Icon(Icons.Outlined.Settings, tr("Preferences")) }
                },
                // The filter under it stays the page's colour: so does this.
                colors = TopAppBarDefaults.topAppBarColors(scrolledContainerColor = MaterialTheme.colorScheme.surface),
                scrollBehavior = scroll,
            )
        },
    ) { pad ->
        val grid = rememberLazyGridState()
        // Which thumbnails to read: those in sight, a few rows more either side.
        LaunchedEffect(grid, folders.size) {
            snapshotFlow { grid.layoutInfo.visibleItemsInfo.let { v -> (v.firstOrNull()?.index ?: 0) to (v.lastOrNull()?.index ?: 0) } }
                .distinctUntilChanged()
                .collect { (a, b) -> Engine.cmd("librarySeen", "from" to maxOf(0, a - folders.size - 12), "to" to maxOf(0, b - folders.size + 12)) }
        }
        // The grid scrolls on under the system's bar: its last row ends above it.
        val dir = LocalLayoutDirection.current
        val bar = pad.calculateBottomPadding()
        val kinds = Engine.constants["libraryKinds"].array
        val names = remember(kinds) { kinds.map { it["name"].string ?: "" } }
        val kind = kinds.indexOfFirst { it["key"].string == lib["order"]["kind"].string }
        Column(Modifier.fillMaxSize().padding(pad.calculateStartPadding(dir), pad.calculateTopPadding(), pad.calculateEndPadding(dir))) {
            // Where there is something to filter, or to show again.
            if (photos.isNotEmpty() || kind > 0) {
                ChoiceRow(names, kind, Modifier.padding(horizontal = 12.dp)) { act(mapOf("Kind" to kinds[it]["key"].key)) }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                LazyVerticalGrid(
                    // Larger on a tablet: a photo is judged by its thumbnail.
                    GridCells.Adaptive(if (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 600) 200.dp else 112.dp),
                    state = grid,
                    contentPadding = PaddingValues(12.dp, 12.dp, 12.dp, 12.dp + bar),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    itemsIndexed(folders, key = { _, f -> "f" + f["path"].key }, span = { _, _ -> GridItemSpan(maxLineSpan) }) { _, f ->
                        FolderRow(f["name"].string ?: "") { act(mapOf("Open" to f["path"].key)) }
                    }
                    itemsIndexed(photos, key = { _, p -> "p" + p["id"].key }) { i, p ->
                        PhotoTile(p["id"].key, p["name"].string ?: "", p["rating"].int ?: 0, p["format"].string ?: "") {
                            haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
                            act("Clear")
                            act(mapOf("Preview" to i))
                            Engine.cmd("libraryEdit")
                        }
                    }
                }
                when {
                    lib["loading"].bool && photos.isEmpty() -> LoadingIndicator(Modifier.align(Alignment.Center))
                    photos.isEmpty() && folders.isEmpty() -> Text(
                        lib["error"].string ?: if (kind > 0) tr("No photos of this kind here") else tr("No photos here"),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.align(Alignment.Center).padding(32.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun FolderRow(name: String, open: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).clickable(role = Role.Button, onClick = open).padding(horizontal = 12.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Outlined.Folder, null, tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.width(16.dp))
        Text(name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun PhotoTile(id: String, name: String, rating: Int, format: String, open: () -> Unit) {
    val thumb by Engine.frame("small/$id")
    Box(
        Modifier
            .aspectRatio(1f)
            .clip(RoundedCornerShape(12.dp))
            .clickable(role = Role.Button, onClickLabel = name, onClick = open),
    ) {
        Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxSize()) {
            thumb?.let { Image(it, name, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
        }
        // RAWs in the accent colour, the others muted: told apart at a glance.
        ThumbBadge(format, Modifier.align(Alignment.TopEnd).padding(6.dp), accent = format == "RAW")
        if (rating > 0) {
            Row(Modifier.align(Alignment.BottomStart).padding(6.dp)) {
                repeat(rating) { Icon(Icons.Rounded.Star, null, Modifier.size(12.dp), tint = androidx.compose.ui.graphics.Color.White) }
            }
        }
    }
}

/** No folder yet: what RawVibes does, and the ways in. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Welcome() {
    val last = Engine.library["last"].takeUnless { it.isNull }
    Hero(
        MaterialShapes.Cookie9Sided.toShape(), MaterialTheme.colorScheme.primaryContainer, MaterialTheme.colorScheme.onPrimaryContainer,
        Icons.Outlined.PhotoLibrary, "RawVibes",
        tr("Develop RAW photos and grade them, then export a JPEG, an HDR photo or a LUT."),
    ) {
        // On a phone the photos are almost always the camera's: one tap there, any other folder a tap away.
        val dcim = android.os.Environment.getExternalStoragePublicDirectory(android.os.Environment.DIRECTORY_DCIM)
        Button({ Engine.cmd("library", "act" to mapOf("Open" to dcim.path)) }, Modifier.fillMaxWidth().height(56.dp)) {
            IconText(Icons.Outlined.PhotoCamera, tr("Camera photos"))
        }
        OutlinedButton({ Engine.cmd("libraryChoose") }, Modifier.fillMaxWidth().height(48.dp)) { IconText(Icons.Outlined.FolderOpen, tr("Open Folder…")) }
        if (last != null) {
            OutlinedButton({ Engine.cmd("library", "act" to mapOf("Open" to last["path"].key)) }, Modifier.fillMaxWidth().height(48.dp)) {
                IconText(Icons.Outlined.History, last["label"].string ?: "")
            }
        }
    }
}
