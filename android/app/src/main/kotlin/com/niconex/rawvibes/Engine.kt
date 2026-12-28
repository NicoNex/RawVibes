package com.niconex.rawvibes

import android.graphics.Bitmap
import android.graphics.Gainmap
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.scale
import kotlinx.coroutines.flow.first
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import kotlin.math.pow

/** A dialog the editor asked for (`shell/src/app.rs`, `App::ask`), answered with [Engine.answer]. */
data class DialogRequest(val id: Int, val kind: String, val options: JsonElement)

/** A message for the snackbar, and the label of its button (empty: none) that sends `toastAction`. */
data class Toast(val text: String, val action: String, val id: Int, val key: Long = System.nanoTime())

/**
 * The Rust editor as Compose sees it: what `Engine.swift` is to the Swift interface. The state is kept one observed slot
 * per top-level key, so a slider tick redraws what reads `params`, not the whole screen.
 */
object Engine : Native.Sink {
    private val main = Handler(Looper.getMainLooper())
    private val slots = HashMap<String, MutableState<JsonElement>>()
    private val frames = HashMap<String, MutableState<ImageBitmap?>>()
    private val translations = HashMap<String, String>()

    /** The frames that change many times a second, each with the bitmap it showed before, to draw the next one into. */
    private val reused = setOf("photo", "base")
    private val spare = HashMap<String, Bitmap>()

    /** The HDR gains of the photo about to come: the editor sends them just before it. */
    private var gains: Bitmap? = null

    var constants by mutableStateOf<JsonElement>(JsonNull)
        private set
    var library by mutableStateOf<JsonElement>(JsonNull)
        private set
    var libraryPhotos by mutableStateOf<List<JsonElement>>(emptyList())
        private set

    /** The LUT browser's cards the search and folder show, with their places in the whole list (`thumb/<place>`). */
    var gallery by mutableStateOf<List<Pair<Int, JsonElement>>>(emptyList())
        private set
    var dialog by mutableStateOf<DialogRequest?>(null)
    val toasts = mutableStateListOf<Toast>()

    /** A file an export wrote, to offer to share. */
    var written by mutableStateOf<String?>(null)

    /** The state's value under `key`: reading it subscribes to that key only. */
    fun s(key: String): JsonElement = slot(key).value

    private fun slot(key: String) = slots.getOrPut(key) { mutableStateOf(JsonNull) }

    /** The frame under `key` ("photo", "base", "small/<id>", "hist"…), kept once asked for. */
    fun frame(key: String): MutableState<ImageBitmap?> = frames.getOrPut(key) { mutableStateOf(null) }

    fun cmd(name: String, vararg args: Pair<String, Any?>) {
        Native.cmd(name, json(args.toMap()).toString())
    }

    fun tr(text: String): String = translations.getOrPut(text) { Native.tr(text) }

    fun answer(id: Int, paths: List<String> = emptyList(), name: String = "", cancelled: Boolean = false) {
        if (dialog?.id == id) dialog = null
        cmd("dialogAnswer", "id" to id, "paths" to paths, "name" to name, "cancelled" to cancelled)
    }

    fun start(share: String) {
        Native.start(this, share)
    }

    /** Until the editor has said how it is: before that, what is not set and what is not known yet look the same. */
    suspend fun awaitState() {
        snapshotFlow { s("tab").isNull }.first { !it }
    }

    /** Writes pending edits now: the app goes to the background and may be killed there. */
    fun save() {
        cmd("save")
        Native.pump()
    }

    // From Rust: `wake` and `download` on any thread, the rest on the main thread.

    override fun wake() {
        main.post { Native.pump() }
    }

    override fun download(url: String, from: Long): InputStream {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 20_000
        c.readTimeout = 20_000
        c.setRequestProperty("Range", "bytes=$from-")
        // Only the bytes asked for.
        if (c.responseCode != HttpURLConnection.HTTP_PARTIAL) {
            c.disconnect()
            throw IOException("the server answered ${c.responseCode}")
        }
        return c.inputStream
    }

    override fun publish(kind: String, json: String) {
        val doc = runCatching { Json.parseToJsonElement(json) }.getOrDefault(JsonNull)
        when (kind) {
            "state" -> {
                val o = doc as? JsonObject ?: return
                // Only the keys whose value changed are written, so only their readers redraw.
                for ((k, v) in o) slot(k).let { if (it.value != v) it.value = v }
                for ((k, s) in slots) if (k !in o && s.value != JsonNull) s.value = JsonNull
            }
            "constants" -> constants = doc
            "library" -> library = doc
            "libraryPhotos" -> libraryPhotos = doc.array
            "gallery" -> gallery = doc.array.withIndex().filter { it.value["shown"].bool }.map { it.index to it.value }
            "written" -> written = doc.string
        }
    }

    override fun image(key: String, pixels: ByteBuffer, width: Int, height: Int, half: Boolean) {
        if (width <= 0 || height <= 0) return
        if (key == "hdr") {
            gains = gainsBitmap(width, height).apply { copyPixelsFromBuffer(pixels.rewind()) }
            return
        }
        val f = frame(key)
        // The photo comes at every slider tick: drawn into the bitmap shown the frame before last, not a new one.
        val bitmap = spare.remove(key)?.takeIf { it.width == width && it.height == height }
            ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        // ARGB_8888 is laid out R, G, B, A in memory: the editor's RGBA8 as it is.
        bitmap.copyPixelsFromBuffer(pixels.rewind())
        if (key == "photo") brighten(bitmap)
        if (key in reused) f.value?.let { spare[key] = it.asAndroidBitmap() }
        f.value = bitmap.asImageBitmap()
    }

    /** A byte for each pixel's gain: the ones shown the frame before last, as the photo's own bitmap. */
    private fun gainsBitmap(width: Int, height: Int): Bitmap {
        val last = if (Build.VERSION.SDK_INT >= 34) spare["photo"]?.gainmap?.gainmapContents else null
        return last?.takeIf { it.width == width && it.height == height } ?: Bitmap.createBitmap(width, height, Bitmap.Config.ALPHA_8)
    }

    /**
     * Its gains on `photo`, or none: the system applies as much of them as the screen has headroom for at the moment, all
     * from the headroom they were made for on. 255 stands for 3 stops (`GAIN_STOPS`, `shell/src/hdr.rs`).
     */
    private fun brighten(photo: Bitmap) {
        if (Build.VERSION.SDK_INT < 34) return
        photo.gainmap = gains?.let {
            Gainmap(it).apply {
                setRatioMax(8f, 8f, 8f)
                displayRatioForFullHdr = hdrPeak()
            }
        }
        gains = null
    }

    /** How many times brighter than white the HDR rendition goes. */
    fun hdrPeak(): Float = 2f.pow((s("headroom").double ?: 2.0).toFloat())

    override fun dropImage(key: String) {
        if (key == "hdr") gains = null
        spare.remove(key)
        frames[key]?.value = null
    }

    override fun shrinkImage(key: String) {
        val f = frames[key] ?: return
        val b = f.value?.asAndroidBitmap() ?: return
        f.value = b.scale(maxOf(1, b.width / 3), maxOf(1, b.height / 3)).asImageBitmap()
    }

    override fun toast(text: String, action: String, id: Int) {
        toasts += Toast(text, action, id)
    }

    override fun dialog(kind: String, options: String) {
        val o = runCatching { Json.parseToJsonElement(options) }.getOrDefault(JsonNull)
        // One at a time: the editor has dropped the one still open.
        dialog = DialogRequest(o["id"].int ?: 0, kind, o)
    }
}

/** The field `field` of the state's `key`: whoever reads it is redrawn when that field changes, not at every change beside it. */
@Composable
fun part(key: String, field: String): JsonElement? = remember(key, field) { derivedStateOf { Engine.s(key)[field] } }.value

/** `text` in the interface's language; each `{}` filled in order with `args`, as Rust's `gettext!`. */
fun tr(text: String, vararg args: Any): String {
    var t = Engine.tr(text)
    for (a in args) t = t.replaceFirst("{}", a.toString())
    return t
}

/** A Kotlin value (maps, lists, strings, numbers, booleans, null) as JSON, for a command's arguments. */
fun json(v: Any?): JsonElement = when (v) {
    null -> JsonNull
    is JsonElement -> v
    is Boolean -> JsonPrimitive(v)
    is Number -> JsonPrimitive(v)
    is String -> JsonPrimitive(v)
    is Map<*, *> -> JsonObject(v.entries.associate { (k, x) -> k.toString() to json(x) })
    is Iterable<*> -> JsonArray(v.map(::json))
    else -> JsonPrimitive(v.toString())
}

// Reading the editor's documents as QML and Swift do: a missing key or index is null, so lookups chain.

operator fun JsonElement?.get(key: String): JsonElement? = (this as? JsonObject)?.get(key)

operator fun JsonElement?.get(i: Int): JsonElement? = (this as? JsonArray)?.getOrNull(i)

val JsonElement?.double: Double? get() = (this as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull
val JsonElement?.int: Int? get() = double?.toInt()
val JsonElement?.bool: Boolean get() = (this as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull ?: false
val JsonElement?.string: String? get() = (this as? JsonPrimitive)?.takeIf { it.isString }?.content
val JsonElement?.array: List<JsonElement> get() = (this as? JsonArray) ?: emptyList()
val JsonElement?.strings: List<String> get() = array.mapNotNull { it.string }
val JsonElement?.doubles: List<Double> get() = array.mapNotNull { it.double }
val JsonElement?.isNull: Boolean get() = this == null || this == JsonNull

/** An `id` the editor sends as a string or a number, as a string. */
val JsonElement?.key: String get() = string ?: double?.toLong()?.toString() ?: ""
