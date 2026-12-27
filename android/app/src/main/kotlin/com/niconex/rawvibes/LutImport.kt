package com.niconex.rawvibes

import android.content.Context
import android.net.Uri
import android.os.Environment
import java.io.File
import java.io.InputStream
import java.util.zip.ZipInputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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

    /** Whether `uri` is something to import as LUTs rather than a photo to open. */
    fun accepts(context: Context, uri: Uri, type: String?): Boolean {
        val n = Paths.name(context, uri).lowercase()
        return n.endsWith(".zip") || type?.contains("zip") == true || isLut(n)
    }

    /** What an import did: the LUTs added, and why some could not be (empty: none failed). */
    class Result(val added: List<String>, val errors: List<String>)

    /** A LUT is a few MB at most: anything far larger in a zip is not one (or is a zip bomb). */
    private const val MAX_BYTES = 64L shl 20

    /**
     * The folder LUTs go into: the one set (made if it is gone), else the default one, made and set. Only an unset folder
     * falls back: one the user chose is never replaced.
     */
    suspend fun folder(): File {
        // The editor's state is the main thread's.
        val set = withContext(Dispatchers.Main) {
            Engine.awaitState()
            Engine.s("lutFolder").string?.takeIf { it.isNotEmpty() }
        }
        val dir = set?.let(::File) ?: File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS), "RawVibes/LUT")
        withContext(Dispatchers.IO) { dir.mkdirs() }
        if (set == null) Engine.cmd("lutFolder", "path" to dir.path)
        return dir
    }

    /** `input` into `out`, unless it runs past [MAX_BYTES]. */
    private fun write(input: InputStream, out: File): Boolean = out.outputStream().use { o ->
        val buf = ByteArray(64 shl 10)
        var left = MAX_BYTES
        var n = input.read(buf)
        while (n in 0..left) {
            o.write(buf, 0, n)
            left -= n
            n = input.read(buf)
        }
        n < 0
    }

    /**
     * `uris` unpacked into the LUT folder. Only a file's own name is kept from inside a zip, never its folders: nothing is
     * written outside the LUT folder. A LUT already there, under its name or a numbered one, is not copied again.
     */
    suspend fun import(context: Context, uris: List<Uri>): Result {
        val dir = folder()
        val added = mutableListOf<String>()
        val errors = mutableListOf<String>()
        if (!dir.isDirectory) return Result(added, listOf(dir.path))
        fun save(raw: String, input: InputStream) {
            val base = raw.substringAfterLast('/').substringAfterLast('\\')
            if (base.isEmpty() || base.startsWith(".") || !isLut(base)) return
            // Beside its place, then moved there whole: the editor watches the folder.
            val part = File(dir, ".$base.part")
            try {
                if (!write(input, part)) return run { errors += base }
                val stem = base.substringBeforeLast('.')
                val ext = base.substringAfterLast('.')
                val names = generateSequence(1) { it + 1 }.map { if (it == 1) File(dir, base) else File(dir, "$stem ($it).$ext") }
                val taken = names.takeWhile { it.exists() }.toList()
                if (taken.any { it.length() == part.length() && it.readBytes().contentEquals(part.readBytes()) }) return
                val out = names.first { !it.exists() }
                if (part.renameTo(out)) added += out.name else errors += base
            } finally {
                part.delete()
            }
        }
        for (uri in uris) {
            val n = Paths.name(context, uri)
            runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    if (n.lowercase().endsWith(".zip") || !isLut(n)) {
                        ZipInputStream(input).use { zip ->
                            generateSequence { zip.nextEntry }.filter { !it.isDirectory }.forEach { save(it.name, zip) }
                        }
                    } else {
                        save(n, input)
                    }
                } ?: error("unreadable")
            }.onFailure { errors += n.ifEmpty { uri.toString() } }
        }
        // The folder is watched; scanned again anyway, for a folder just made.
        if (added.isNotEmpty()) Engine.cmd("reload")
        return Result(added, errors)
    }
}
