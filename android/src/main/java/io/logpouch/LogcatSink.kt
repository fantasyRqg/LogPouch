package io.logpouch

import android.util.Log
import uniffi.logpouch_ffi.ConsoleSink
import uniffi.logpouch_ffi.FfiLevel

/**
 * Bridges the native `ConsoleSink` callback interface to `android.util.Log`.
 * Invoked by the Rust core (on its own thread) when console mirroring is enabled.
 */
internal class LogcatSink : ConsoleSink {
    override fun write(level: FfiLevel, tag: String, message: String) {
        when (level) {
            FfiLevel.TRACE, FfiLevel.DEBUG -> Log.d(tag, message)
            FfiLevel.INFO, FfiLevel.NOTICE -> Log.i(tag, message)
            FfiLevel.WARNING -> Log.w(tag, message)
            FfiLevel.ERROR, FfiLevel.CRITICAL, FfiLevel.FAULT -> Log.e(tag, message)
        }
    }
}
