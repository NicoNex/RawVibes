package io.github.rawvibes

import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.OpenableColumns
import java.io.File
import java.io.InputStream
import java.util.zip.ZipInputStream

/**
 * LUTs shared with RawVibes (Lumix Lab shares them zipped): each `.cube`, `.vlt` or HALD `.png` into the LUT folder, the
 * one chosen or else Documents/RawVibes/LUT, which then becomes the LUT folder.
 */
object LutImport {
    private val formats = setOf("cube", "vlt")

    /** A LUT by its name; a PNG only when it says it is a HALD, as any photo is a PNG too. */
    private fun isLut(name: String): Boolean {
        val ext = name.substringAfterLast('.', "").lowercase()
        return ext in formats || ext == "png" && "hald" in name.lowercase()
    }

    private fun name(context: Context, uri: Uri): String =
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: uri.lastPathSegment?.substringAfterLast('/') ?: ""

    /** Whether `uri` is something to import as LUTs rather than a photo to open. */
    fun accepts(context: Context, uri: Uri, type: String?): Boolean {
        val n = name(context, uri).lowercase()
        return n.endsWith(".zip") || type?.contains("zip") == true || isLut(n)
    }

    /** The folder LUTs go into: the editor's, else the default one, made and set. */
    private fun folder(): File {
        Engine.s("lutFolder").string?.let(::File)?.takeIf { it.isDirectory }?.let { return it }
        val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS), "RawVibes/LUT").apply { mkdirs() }
        Engine.cmd("lutFolder", "path" to dir.path)
        return dir
    }

    /**
     * `uris` unpacked into the LUT folder; the names of the LUTs added. Only a file's own name is kept from inside a zip,
     * never its folders: nothing is written outside the LUT folder.
     */
    fun import(context: Context, uris: List<Uri>): List<String> {
        val dir = folder()
        val added = mutableListOf<String>()
        fun save(raw: String, input: InputStream) {
            val base = raw.substringAfterLast('/').substringAfterLast('\\')
            if (base.isEmpty() || base.startsWith(".") || !isLut(base)) return
            val bytes = input.readBytes()
            val same = File(dir, base)
            // The same LUT shared again is not copied twice; another one with its name gets a number.
            if (same.exists() && same.length() == bytes.size.toLong()) return
            val stem = base.substringBeforeLast('.')
            val ext = base.substringAfterLast('.')
            val out = generateSequence(1) { it + 1 }.map { if (it == 1) same else File(dir, "$stem ($it).$ext") }.first { !it.exists() }
            out.writeBytes(bytes)
            added += out.name
        }
        for (uri in uris) {
            val n = name(context, uri)
            runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    if (n.lowercase().endsWith(".zip") || !isLut(n)) {
                        ZipInputStream(input).use { zip ->
                            generateSequence { zip.nextEntry }.filter { !it.isDirectory }.forEach { save(it.name, zip) }
                        }
                    } else {
                        save(n, input)
                    }
                }
            }
        }
        // The folder is watched; scanned again anyway, for a folder just made.
        if (added.isNotEmpty()) Engine.cmd("reload")
        return added
    }
}
