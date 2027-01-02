package com.niconex.rawvibes

import android.app.UiModeManager
import android.content.ContentUris
import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SheetValue
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import java.io.File

/** Android's documents as the paths the editor works with: it reads and writes beside the photos (all-files access). */
object Paths {
    /** A storage document id ("primary:DCIM/x.RW2", "1234-ABCD:…", "raw:/storage/…") as a path. */
    private fun volume(id: String): String {
        if (id.startsWith("raw:")) return id.removePrefix("raw:")
        val (v, rel) = id.split(':', limit = 2).let { it[0] to it.getOrElse(1) { "" } }
        val root = if (v.equals("primary", true)) Environment.getExternalStorageDirectory().path else "/storage/$v"
        return if (rel.isEmpty()) root else "$root/$rel"
    }

    /** A folder picked in the system's picker, when it is one on the device's storage (not Downloads' or a cloud's view). */
    fun tree(uri: Uri): String? = runCatching {
        volume(DocumentsContract.getTreeDocumentId(uri)).takeIf { uri.authority == "com.android.externalstorage.documents" }
    }.getOrNull()?.takeIf { File(it).isDirectory }

    /** The file behind `uri`, when there is one this app can read. */
    fun of(context: Context, uri: Uri): String? = runCatching {
        when {
            uri.scheme == "file" -> uri.path
            uri.authority == "com.android.externalstorage.documents" -> volume(DocumentsContract.getDocumentId(uri))
            uri.authority == "com.android.providers.downloads.documents" ->
                DocumentsContract.getDocumentId(uri).takeIf { it.startsWith("raw:") }?.let(::volume)
            uri.authority == "com.android.providers.media.documents" -> {
                val (type, id) = DocumentsContract.getDocumentId(uri).split(':', limit = 2)
                val base = if (type == "video") MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
                data(context, ContentUris.withAppendedId(base, id.toLong()))
            }
            else -> data(context, uri)
        }
    }.getOrNull()?.takeIf { File(it).canRead() }

    private fun column(context: Context, uri: Uri, name: String): String? =
        context.contentResolver.query(uri, arrayOf(name), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }

    @Suppress("DEPRECATION")
    private fun data(context: Context, uri: Uri): String? = column(context, uri, MediaStore.MediaColumns.DATA)

    /** What `uri` is called, without folders; empty when nothing says. */
    fun name(context: Context, uri: Uri): String =
        (column(context, uri, OpenableColumns.DISPLAY_NAME) ?: uri.lastPathSegment ?: "").substringAfterLast('/')

    /** A copy of `uri` in the cache, under its own name: for a photo shared from an app that keeps it to itself. */
    fun copy(context: Context, uri: Uri): String? = runCatching {
        val out = File(context.cacheDir, "opened/" + name(context, uri).ifEmpty { "photo" })
        out.parentFile?.mkdirs()
        context.contentResolver.openInputStream(uri)?.use { i -> out.outputStream().use { i.copyTo(it) } } ?: return null
        out.path
    }.getOrNull()

    /** `uri` as a path the editor can open: the file itself, else a copy of it. */
    fun open(context: Context, uri: Uri): String? = of(context, uri) ?: copy(context, uri)

    /** Where an export goes unless another folder is chosen. */
    val exports get() = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES), "RawVibes")

    /** `dir` as the file manager shows it: "Pictures/RawVibes", without the storage it is on. */
    fun label(dir: File): String =
        dir.path.removePrefix(Environment.getExternalStorageDirectory().path).removePrefix("/storage").trim('/').ifEmpty { dir.path }

    /** `stem`, or `stem-1` and on: what no file in `dir` is called yet, `ending` after it. */
    fun free(dir: File, stem: String, ending: String): String =
        generateSequence(0) { it + 1 }.map { if (it == 0) stem else "$stem-$it" }.first { !File(dir, it + ending).exists() }

    /** What of an export's `name` is not the user's to change: its extension, and what says a PNG is a LUT ([LutImport.isLut]). */
    fun ending(name: String): String = Regex("(_hald)?\\.[^.]*$").find(name)?.value ?: ""

    /** `name` as typed, without what the phone's storage refuses in a name, or a first dot, which would hide the file. */
    fun clean(name: String): String = name.filter { it >= ' ' && it !in "/\\:*?\"<>|" }.trimStart('.', ' ')
}

/** The dialogs the editor asks for (`DialogHost.swift`): the system's pickers, and confirmations as Material dialogs. */
@Composable
fun Dialogs() {
    val context = LocalContext.current
    val req = Engine.dialog
    fun cancel() {
        req?.let { Engine.answer(it.id, cancelled = true) }
    }
    fun answer(paths: List<String>) {
        req?.let { if (paths.isEmpty()) Engine.answer(it.id, cancelled = true) else Engine.answer(it.id, paths) }
    }
    val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        val path = uri?.let(Paths::tree)
        if (uri != null && path == null) Engine.toasts += Toast(tr("Choose a folder on the phone's storage or its SD card."), "", 0)
        answer(listOfNotNull(path))
    }
    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        answer(uris.mapNotNull { Paths.open(context, it) })
    }
    LaunchedEffect(req?.id) {
        val r = req ?: return@LaunchedEffect
        when (r.kind) {
            "folder" -> folder.launch(null)
            "open", "openMany" -> open.launch(arrayOf("*/*"))
        }
    }
    when (req?.kind) {
        "confirm" -> ConfirmDialog(req.options["title"].string ?: "", req.options["body"].string, req.options["action"].string ?: "OK", ::cancel) { Engine.answer(req.id) }
        "presetName" -> key(req.id) {
            NameDialog(tr("Save Preset"), tr("Preset name"), req.options["name"].string ?: "", ::cancel) { Engine.answer(req.id, name = it) }
        }
        "save" -> key(req.id) {
            SaveDialog(req.options["title"].string ?: "", req.options["name"].string ?: "export", ::cancel) { Engine.answer(req.id, listOf(it.path)) }
        }
    }
}

/** Something that cannot be undone, asked first. */
@Composable
fun ConfirmDialog(title: String, body: String?, action: String, cancel: () -> Unit, confirm: () -> Unit) = AlertDialog(
    onDismissRequest = cancel,
    title = { Text(title) },
    text = body?.takeIf { it.isNotEmpty() }?.let { { Text(it) } },
    confirmButton = { TextButton(felt(HapticFeedbackType.Reject, confirm)) { Text(action) } },
    dismissButton = { TextButton(cancel) { Text(tr("Cancel")) } },
)

/** A name to give: `save` gets it trimmed, never empty. */
@Composable
fun NameDialog(title: String, label: String, initial: String, cancel: () -> Unit, save: (String) -> Unit) {
    var name by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = cancel,
        title = { Text(title) },
        text = { OutlinedTextField(name, { name = it }, label = { Text(label) }, singleLine = true) },
        confirmButton = { TextButton({ save(name.trim()) }, enabled = name.isNotBlank()) { Text(tr("Save")) } },
        dismissButton = { TextButton(cancel) { Text(tr("Cancel")) } },
    )
}

/**
 * What an export is called and the folder it goes to: the name `proposed` and Pictures/RawVibes, until changed. Never over
 * a file already there.
 */
@Composable
private fun SaveDialog(title: String, proposed: String, cancel: () -> Unit, save: (File) -> Unit) {
    val context = LocalContext.current
    val ending = Paths.ending(proposed)
    val own = Paths.exports
    val download = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
    var folder by rememberSaveable { mutableStateOf(own.path) }
    val dir = File(folder)
    // Null until typed: the proposed name, free in whichever folder is chosen.
    var typed by rememberSaveable { mutableStateOf<String?>(null) }
    var refused by rememberSaveable { mutableStateOf(false) }
    val name = typed ?: remember(folder) { Paths.free(dir, proposed.removeSuffix(ending), ending) }
    // The extension typed too is not written twice.
    val stem = name.trim().let { if (it.endsWith(ending, ignoreCase = true)) it.dropLast(ending.length) else it }
    val file = File(dir, stem + ending)
    val taken = remember(file) { file.exists() }
    fun pick(path: String) {
        folder = path
        refused = false
    }
    val other = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        // Before Android 11 an SD card can be read, not written.
        if (uri != null) Paths.tree(uri)?.takeIf { File(it).canWrite() }?.let {
            pick(it)
            Prefs.setExportsTo(context, uri)
        } ?: run { refused = true }
    }
    AlertDialog(
        onDismissRequest = cancel,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                OutlinedTextField(
                    name, { typed = Paths.clean(it) },
                    label = { Text(tr("File name")) },
                    suffix = { Text(ending) },
                    isError = taken,
                    supportingText = if (taken) ({ Text(tr("This folder already has a file with this name.")) }) else null,
                    keyboardOptions = plain,
                    singleLine = true,
                )
                Spacer(Modifier.height(16.dp))
                Text(tr("Save in"), style = MaterialTheme.typography.labelLarge)
                // The system's picker does not give Download away: it has a chip of its own.
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(dir == own, felt(HapticFeedbackType.SegmentTick) { pick(own.path) }, { Text("RawVibes") })
                    FilterChip(dir == download, felt(HapticFeedbackType.SegmentTick) { pick(download.path) }, { Text("Download") })
                    FilterChip(dir != own && dir != download, felt(HapticFeedbackType.SegmentTick) { other.launch(Prefs.exportsTo(context)) }, { Text(tr("Other folder…")) })
                }
                Hint(Paths.label(dir))
                if (refused) Text(tr("RawVibes cannot save in that folder: choose another."), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = {
            TextButton(felt(HapticFeedbackType.Confirm) {
                dir.mkdirs()
                save(file)
            }, enabled = stem.isNotBlank() && !taken) { Text(tr("Save")) }
        },
        dismissButton = { TextButton(cancel) { Text(tr("Cancel")) } },
    )
}

/** The export (`Export.swift`): the format, its quality, what comes out, then the progress. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ExportSheet() {
    val e = Engine.s("export")
    if (!e["open"].bool) return
    val formats = Engine.constants["formats"].array
    val fi = formats.indexOfFirst { it["tag"].string == e["format"].string }.coerceAtLeast(0)
    val fmt = formats.getOrNull(fi)
    val busy = e["busy"].bool
    val quality = e["quality"].int ?: 90
    fun settings(format: String, q: Int) = Engine.cmd("exportSettings", "format" to format, "quality" to q, "all" to false)
    // Swiped away while exporting, it goes on: the Export button brings the sheet back.
    ModalBottomSheet({ Engine.cmd("exportHidden") }, sheetState = rememberBottomSheetState(SheetValue.Hidden, setOf(SheetValue.Hidden, SheetValue.Expanded))) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 24.dp).padding(bottom = 16.dp)) {
            Text(tr("Export Photo"), style = MaterialTheme.typography.headlineSmall)
            Spacer(Modifier.height(16.dp))
            // "JPEG · 8-bit, for sharing": the name on the chip, what it is under the chips.
            val names = formats.map { it["name"].string ?: "" }
            ChoiceRow(names.map { it.substringBefore(" · ") }, fi) { if (!busy) settings(formats[it]["tag"].key, quality) }
            names.getOrNull(fi)?.substringAfter(" · ", "")?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
            if (fmt["lossy"].bool) {
                Spacer(Modifier.height(12.dp))
                ParamSlider(Param("quality", tr("Quality"), 1.0, 100.0, neutral = { 90.0 }, enabled = { !Engine.s("export")["busy"].bool }, value = { Engine.s("export")["quality"].double }) {
                    settings(Engine.s("export")["format"].key, it.toInt())
                })
            }
            Spacer(Modifier.height(8.dp))
            Fact(tr("Size"), e["size"].string ?: "")
            Fact(tr("File size"), e["estimate"].string ?: "…")
            if (fmt["hdr"].bool) Fact(tr("HDR headroom"), e["headroom"].string ?: "")
            if (busy) {
                Spacer(Modifier.height(16.dp))
                Text(e["step"].string ?: tr("Developing…"), style = MaterialTheme.typography.bodyMedium)
                LinearWavyProgressIndicator(progress = { (e["progress"].double ?: 0.0).toFloat() }, modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp))
            } else {
                // The grade as a LUT, for the camera (a Lumix's VLT) or another editor.
                Spacer(Modifier.height(16.dp))
                Text(tr("Or the grade as a LUT"), style = MaterialTheme.typography.labelLarge)
                LutExports("grade") { Engine.cmd("exportClosed") }
            }
            Spacer(Modifier.height(20.dp))
            Row(horizontalArrangement = Arrangement.End, modifier = Modifier.fillMaxWidth()) {
                if (!busy) TextButton({ Engine.cmd("exportClosed") }) { Text(tr("Cancel")) }
                Spacer(Modifier.width(8.dp))
                Button(felt(HapticFeedbackType.Confirm) { Engine.cmd("exportGo") }) { Text(if (busy) tr("Stop") else tr("Export")) }
            }
        }
    }
}

@Composable
private fun Fact(label: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}

/** The phone's own choices: the theme, how sharp the photo is drawn, the scope over it. */
object Prefs {
    const val SYSTEM = 0
    const val LIGHT = 1
    const val DARK = 2

    var theme by mutableIntStateOf(SYSTEM)
        private set

    var full by mutableStateOf(false)
        private set

    /** The scope over the photo's corner, and which one (histogram, waveform, vectorscope). */
    var scopes by mutableStateOf(false)
        private set
    var scope by mutableIntStateOf(0)
        private set

    /** Where the scope was dragged to, in pixels from its corner (top right). */
    var scopeAt by mutableStateOf(Offset.Zero)
        private set

    private fun store(context: Context) = context.getSharedPreferences("rawvibes", Context.MODE_PRIVATE)

    fun load(context: Context) {
        val s = store(context)
        theme = s.getInt("theme", SYSTEM)
        full = s.getBoolean("full", false)
        scopes = s.getBoolean("scopes", false)
        scope = s.getInt("scope", 0)
        scopeAt = Offset(s.getFloat("scopeX", 0f), s.getFloat("scopeY", 0f))
    }

    private fun save(context: Context, write: SharedPreferences.Editor.() -> Unit) = store(context).edit().apply(write).apply()

    fun setTheme(context: Context, i: Int) {
        theme = i
        save(context) { putInt("theme", i) }
        // Told to the system too, which remembers it: the splash screen is its own, drawn before the app runs.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(UiModeManager::class.java).setApplicationNightMode(
                when (i) {
                    LIGHT -> UiModeManager.MODE_NIGHT_NO
                    DARK -> UiModeManager.MODE_NIGHT_YES
                    else -> UiModeManager.MODE_NIGHT_AUTO
                },
            )
        }
    }

    fun setFull(context: Context, on: Boolean) {
        full = on
        save(context) { putBoolean("full", on) }
    }

    fun setScopes(context: Context, on: Boolean) {
        scopes = on
        save(context) { putBoolean("scopes", on) }
    }

    fun setScopeAt(context: Context, at: Offset) {
        scopeAt = at
        save(context) { putFloat("scopeX", at.x).putFloat("scopeY", at.y) }
    }

    /** Where the picker of an export's folder opens: at the last one picked, or at Pictures (the storage itself it refuses). */
    fun exportsTo(context: Context): Uri =
        store(context).getString("exportsTo", null)?.let(Uri::parse)
            ?: DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:${Environment.DIRECTORY_PICTURES}")

    fun setExportsTo(context: Context, tree: Uri) = save(context) {
        putString("exportsTo", DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree)).toString())
    }

    fun setScope(context: Context, i: Int) {
        scope = i
        save(context) { putInt("scope", i) }
    }

    /** Engine pixels per screen pixel: about 1.5 per dp by default, which is sharp at arm's length and far lighter. */
    fun scale(context: Context): Float = if (full) 1f else minOf(1f, 1.5f / context.resources.displayMetrics.density)
}

/** The preferences (`PreferencesView.swift`), over the whole screen: what exports carry, how RAWs open and preview. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Preferences(snackbar: SnackbarHostState, close: () -> Unit) {
    val context = LocalContext.current
    // A dialog, not a screen: the editor under it stays as it was left.
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        // Its own window: the bars' icons for the app's theme here too.
        val dark = darkTheme()
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        SideEffect {
            if (window != null) WindowCompat.getInsetsController(window, window.decorView).run {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
        Scaffold(
            // The editor's messages here too: this covers the ones under it.
            snackbarHost = { SnackbarHost(snackbar, Modifier.imePadding()) },
            topBar = {
                TopAppBar(
                    title = { Text(tr("Preferences")) },
                    navigationIcon = { IconButton(close) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, tr("Close")) } },
                )
            },
        ) { pad ->
            Box(Modifier.fillMaxSize().padding(pad).consumeWindowInsets(pad).imePadding().verticalScroll(rememberScrollState()), contentAlignment = Alignment.TopCenter) {
                Column(Modifier.widthIn(max = 640.dp).padding(horizontal = 24.dp).padding(bottom = 24.dp)) {
                    Group(tr("Theme"))
                    ChoiceRow(listOf(tr("System"), tr("Light"), tr("Dark")), Prefs.theme) { Prefs.setTheme(context, it) }

                    val prefs = Engine.s("prefs")
                    Group(tr("Preview background"))
                    val backgrounds = listOf("default", "black", "white")
                    ChoiceRow(listOf(tr("Default"), tr("Black"), tr("White")), backgrounds.indexOf(prefs["background"].string).coerceAtLeast(0)) {
                        Engine.cmd("background", "name" to backgrounds[it])
                    }

                    Group(tr("Export"))
                    SentField(tr("File name suffix"), prefs["suffix"].string ?: "", "_edit", keyboard = plain) { Engine.cmd("exportSuffix", "text" to it) }
                    Hint(tr("Exported photos are named after the original plus this suffix (_edit when empty)."))
                    Spacer(Modifier.height(8.dp))
                    MetadataPolicy()

                    Group(tr("Author"))
                    for ((key, label, keyboard) in listOf(
                        Triple("author", "Creator", KeyboardOptions(capitalization = KeyboardCapitalization.Words)),
                        Triple("copyright", "Copyright", KeyboardOptions.Default),
                        Triple("email", "Email", KeyboardOptions(keyboardType = KeyboardType.Email)),
                        Triple("website", "Website", KeyboardOptions(keyboardType = KeyboardType.Uri)),
                    )) SentField(tr(label), prefs[key].string ?: "", null, keyboard = keyboard) { Engine.cmd("authorDefault", "key" to key, "text" to it) }
                    Hint(tr("Written into every export whose photo leaves the field empty. In the copyright, {year} becomes the year the photo was taken and {creator} the creator."))

                    Group(tr("RAW development"))
                    SwitchRow(tr("Open RAWs as in camera"), Engine.s("asInCameraOnOpen").bool) { Engine.cmd("asInCameraOnOpen", "on" to it) }
                    Hint(tr("A RAW you have not edited yet starts from the camera's white balance and exposure."))
                    SwitchRow(tr("Full screen resolution"), Prefs.full) { Prefs.setFull(context, it) }
                    Hint(tr("Off, the photo is drawn lighter than the screen: faster, and the export is always full size."))
                    Spacer(Modifier.height(8.dp))
                    Text(tr("While a slider moves"), style = MaterialTheme.typography.labelLarge)
                    ChoiceRow(Engine.constants["qualities"].strings, Engine.s("quality").int ?: 0) { Engine.cmd("quality", "i" to it) }
                    SwitchRow(tr("Full quality when you let go"), Engine.s("refine").bool) { Engine.cmd("refine", "on" to it) }

                    Group(tr("AI models"))
                    AiModels()
                }
            }
        }
    }
}

/** Typed as it is: no capital, no correction. */
private val plain = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false)

@Composable
private fun Group(title: String) {
    Text(title, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 24.dp, bottom = 4.dp).semantics { heading() })
}
