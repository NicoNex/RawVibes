package com.niconex.rawvibes

import java.io.InputStream
import java.nio.ByteBuffer

/** The Rust editor (`android/rust/src/lib.rs`, over `ffi/src/lib.rs`): commands in, state out as JSON. */
object Native {
    init {
        System.loadLibrary("rawvibes")
    }

    /** What the editor calls back: on the main thread, inside [start] or [pump], but [wake], which comes from any thread. */
    interface Sink {
        fun wake()

        /** `kind`: state, constants, gallery, libraryPhotos, library, roll, or written (a path, as a JSON string). */
        fun publish(kind: String, json: String)

        /** RGBA8, or for "hdr" (`half`) a byte of gain for each pixel of the photo that follows: valid only during the call. */
        fun image(key: String, pixels: ByteBuffer, width: Int, height: Int, half: Boolean)

        fun dropImage(key: String)

        fun shrinkImage(key: String)

        /** A message, and the label of a button that answers with `toastAction {id}` (empty: none). */
        fun toast(text: String, action: String, id: Int)

        /** `url` from byte `from` on; on a thread of the editor's. Throws, as the stream does, without a connection. */
        fun download(url: String, from: Long): InputStream

        /** open, openMany, save, folder, confirm or presetName; its options as JSON with an `id`. */
        fun dialog(kind: String, options: String)
    }

    /**
     * Networks whose last run began after `since` (milliseconds of the epoch) and did not come back may run again
     * (`core/src/guard.rs`). Before [start].
     */
    external fun forgive(since: Long)

    /** Once, on the main thread; `share` is the installed data (models, lens database, translations). */
    external fun start(sink: Sink, share: String): Boolean

    /** Runs the messages that arrived and publishes what changed: on the main thread, after [Sink.wake]. */
    external fun pump()

    /** A command of `shell/src/app/command.rs` with its JSON arguments; any thread. */
    external fun cmd(name: String, args: String): Boolean

    external fun tr(text: String): String
}
