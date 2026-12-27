package com.niconex.rawvibes

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.system.Os
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.SdStorage
import androidx.compose.material3.Button
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
class MainActivity : ComponentActivity() {
    /** The editor is running: the data it reads is unpacked and the storage it works on is allowed. */
    private var ready by mutableStateOf(false)
    private var allowed by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Light system icons over the always-dark app.
        enableEdgeToEdge(SystemBarStyle.dark(android.graphics.Color.TRANSPARENT), SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        allowed = storageAllowed()
        setContent {
            Theme {
                when {
                    !allowed -> StorageGate { askStorage() }
                    !ready -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { LoadingIndicator() }
                    else -> Root()
                }
            }
        }
        lifecycleScope.launch {
            Prefs.load(this@MainActivity)
            start()
            ready = true
            handle(intent)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    override fun onResume() {
        super.onResume()
        allowed = storageAllowed()
    }

    override fun onStop() {
        super.onStop()
        if (ready) Engine.save()
    }

    /** The editor once per process: its folders in the app's own, then its data unpacked when the app changed. */
    private suspend fun start() {
        if (started) return
        started = true
        // Rust finds its settings, data and cache by the XDG variables, as on Linux.
        Os.setenv("HOME", filesDir.path, true)
        Os.setenv("XDG_CONFIG_HOME", File(filesDir, "config").path, true)
        Os.setenv("XDG_DATA_HOME", File(filesDir, "data").path, true)
        Os.setenv("XDG_CACHE_HOME", cacheDir.path, true)
        // The interface's languages, as gettext reads them (shell/src/i18n.rs): "it_IT:it:en_GB:en".
        val locales = resources.configuration.locales
        val languages = (0 until locales.size()).map(locales::get).flatMap { listOf("${it.language}_${it.country}", it.language) }
        Os.setenv("LANGUAGE", languages.distinct().joinToString(":"), true)
        val share = File(filesDir, "share")
        withContext(Dispatchers.IO) { unpack(share) }
        withContext(Dispatchers.IO) { forgive(File(filesDir, "data/rawvibes/models")) }
        Engine.start(share.path)
        // Back to the folder or the photos of last time; the first time, the welcome rather than a picker out of nowhere.
        Engine.cmd("libraryResume", "pick" to false)
    }

    /**
     * A network that was running when the app ended is not run a third time (`core/src/guard.rs`): unless it was the user
     * who closed the app, as Android remembers. Only the run of that time is forgiven, not those that ended the app before.
     */
    private fun forgive(models: File) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val exits = getSystemService(ActivityManager::class.java).getHistoricalProcessExitReasons(null, 0, 2)
        val last = exits.firstOrNull() ?: return
        val closed = setOf(ApplicationExitInfo.REASON_USER_REQUESTED, ApplicationExitInfo.REASON_USER_STOPPED, ApplicationExitInfo.REASON_EXIT_SELF)
        if (last.reason !in closed) return
        val before = exits.getOrNull(1)?.timestamp ?: 0
        models.listFiles { f -> f.extension == "running" && f.lastModified() > before }?.forEach { mark ->
            val written = mark.lastModified()
            val runs = mark.readLines().dropLast(1)
            if (runs.isEmpty()) mark.delete() else {
                mark.writeText(runs.joinToString("") { "$it\n" })
                mark.setLastModified(written)
            }
        }
    }

    /** `assets/share` into `share`, once per installed version. */
    private fun unpack(share: File) {
        val stamp = File(share, ".version")
        val version = packageManager.getPackageInfo(packageName, 0).lastUpdateTime.toString()
        if (stamp.exists() && stamp.readText() == version) return
        share.deleteRecursively()
        fun copy(path: String) {
            val list = assets.list(path).orEmpty()
            if (list.isEmpty()) {
                val out = File(filesDir, path)
                out.parentFile?.mkdirs()
                assets.open(path).use { i -> out.outputStream().use { i.copyTo(it) } }
            } else {
                list.forEach { copy("$path/$it") }
            }
        }
        if (assets.list("share").orEmpty().isNotEmpty()) copy("share")
        share.mkdirs()
        stamp.writeText(version)
    }

    private fun storageAllowed() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        Environment.isExternalStorageManager()
    } else {
        checkSelfPermission(android.Manifest.permission.WRITE_EXTERNAL_STORAGE) == android.content.pm.PackageManager.PERMISSION_GRANTED
    }

    private val legacyAsk = registerForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it }

    private fun askStorage() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val app = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName"))
            runCatching { startActivity(app) }.onFailure { startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
        } else {
            legacyAsk.launch(android.Manifest.permission.WRITE_EXTERNAL_STORAGE)
        }
    }

    /**
     * What another app opened or shared with RawVibes: LUTs (alone or zipped, as Lumix Lab shares them) go into the LUT
     * folder; a photo opens, by its path when it has one, else a copy in the cache.
     */
    private fun handle(intent: Intent?) {
        val uris: List<Uri> = when (intent?.action) {
            Intent.ACTION_VIEW, Intent.ACTION_EDIT -> listOfNotNull(intent.data)
            Intent.ACTION_SEND -> listOfNotNull(
                if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_STREAM),
            )
            Intent.ACTION_SEND_MULTIPLE ->
                (if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                else @Suppress("DEPRECATION") intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)).orEmpty()
            else -> emptyList()
        }
        if (uris.isEmpty()) return
        val type = intent?.type
        setIntent(Intent())
        lifecycleScope.launch {
            val (luts, photos) = withContext(Dispatchers.IO) { uris.partition { LutImport.accepts(this@MainActivity, it, type) } }
            if (luts.isNotEmpty()) {
                // Without access to the storage the LUTs could not be written: asked for first, not lost.
                if (!storageAllowed()) {
                    Engine.toasts += Toast(tr("Allow access to your files, then share the LUTs again."), "", 0)
                } else {
                    val r = withContext(Dispatchers.IO) { LutImport.import(this@MainActivity, luts) }
                    val added = r.added
                    Engine.toasts += Toast(
                        when {
                            r.errors.isNotEmpty() -> tr("Could not add: {}", r.errors.joinToString(", "))
                            added.isEmpty() -> tr("No new LUTs in what was shared.")
                            added.size == 1 -> tr("LUT added: {}", added[0])
                            else -> tr("{} LUTs added", added.size)
                        },
                        "", 0,
                    )
                }
            }
            // One photo at a time on a phone: the first of those shared.
            val path = photos.firstOrNull()?.let { withContext(Dispatchers.IO) { Paths.open(this@MainActivity, it) } } ?: return@launch
            Engine.cmd("rollAdd", "paths" to listOf(path))
        }
    }

    companion object {
        private var started = false
    }
}

/**
 * Dark always: a photo is judged against a dark neutral surround, as in every editor. The wallpaper's colours where
 * Android offers them (12 and later), a warm film-orange otherwise; the expressive motion scheme.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Theme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val scheme: ColorScheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        dynamicDarkColorScheme(context)
    } else {
        darkColorScheme(
            primary = Color(0xFFFFB77C), onPrimary = Color(0xFF4D2600), primaryContainer = Color(0xFF6E3900), onPrimaryContainer = Color(0xFFFFDCC2),
            secondaryContainer = Color(0xFF5A4232), onSecondaryContainer = Color(0xFFFFDCC6),
        )
    }
    MaterialExpressiveTheme(colorScheme = scheme, motionScheme = MotionScheme.expressive(), content = content)
}

/** The editor or the photos, the snackbars, and the dialogs the editor asks for. */
@Composable
private fun Root() {
    val context = LocalContext.current
    val snackbar = remember { SnackbarHostState() }
    var settings by remember { mutableStateOf(false) }
    Surface(color = MaterialTheme.colorScheme.surfaceContainerLowest) {
        Box(Modifier.fillMaxSize()) {
            Crossfade(Engine.s("library").bool, label = "screen") { library ->
                if (library) LibraryScreen() else EditorScreen(Prefs.scale(context)) { settings = true }
            }
            SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 120.dp))
        }
    }
    Dialogs()
    ExportSheet()
    // The default LUT folder from the first start: there to be found, and filled, by the file manager too.
    LaunchedEffect(Unit) { LutImport.folder() }
    if (settings) Preferences { settings = false }

    // The editor's messages, one at a time; one with a button answers with its id.
    val toast = Engine.toasts.firstOrNull()
    LaunchedEffect(toast) {
        toast ?: return@LaunchedEffect
        val r = snackbar.showSnackbar(toast.text, toast.action.ifEmpty { null }, duration = if (toast.action.isEmpty()) SnackbarDuration.Short else SnackbarDuration.Long)
        if (r == SnackbarResult.ActionPerformed) Engine.cmd("toastAction", "id" to toast.id)
        Engine.toasts.remove(toast)
    }
    // An export written: into the gallery, and offered to share.
    val written = Engine.written
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(written) {
        written ?: return@LaunchedEffect
        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
        android.media.MediaScannerConnection.scanFile(context, arrayOf(written), null, null)
        val r = snackbar.showSnackbar(tr("Saved in Pictures/RawVibes"), tr("Share"), duration = SnackbarDuration.Long)
        if (r == SnackbarResult.ActionPerformed) {
            val file = File(written)
            val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
            val send = Intent(Intent.ACTION_SEND).setType(context.contentResolver.getType(uri) ?: "image/*").putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            context.startActivity(Intent.createChooser(send, file.name))
        }
        // Last: clearing the key cancels this effect, and the snackbar with it.
        Engine.written = null
    }
}

/** Before anything: RawVibes edits photos where they are, and writes its edits beside them. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StorageGate(ask: () -> Unit) {
    Hero(
        MaterialShapes.Sunny.toShape(), MaterialTheme.colorScheme.tertiaryContainer, MaterialTheme.colorScheme.onTertiaryContainer,
        Icons.Outlined.SdStorage, tr("Your photos, where they are"),
        tr("RawVibes opens RAW photos in their folders and saves your edits in a small file beside each, so nothing is copied or lost. Android asks you to allow access to all files for that."),
    ) {
        Button(ask, Modifier.fillMaxWidth().height(56.dp)) { Text(tr("Allow access"), style = MaterialTheme.typography.titleMedium) }
    }
}
