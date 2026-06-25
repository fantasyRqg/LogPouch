package io.logpouch

import uniffi.logpouch_ffi.FfiLevel

enum class LogLevel { TRACE, DEBUG, INFO, NOTICE, WARNING, ERROR, CRITICAL, FAULT;
    internal fun toFfi(): FfiLevel = when (this) {
        TRACE -> FfiLevel.TRACE; DEBUG -> FfiLevel.DEBUG; INFO -> FfiLevel.INFO; NOTICE -> FfiLevel.NOTICE
        WARNING -> FfiLevel.WARNING; ERROR -> FfiLevel.ERROR; CRITICAL -> FfiLevel.CRITICAL; FAULT -> FfiLevel.FAULT
    }
    internal companion object {
        fun fromFfi(f: FfiLevel): LogLevel = when (f) {
            FfiLevel.TRACE -> TRACE; FfiLevel.DEBUG -> DEBUG; FfiLevel.INFO -> INFO; FfiLevel.NOTICE -> NOTICE
            FfiLevel.WARNING -> WARNING; FfiLevel.ERROR -> ERROR; FfiLevel.CRITICAL -> CRITICAL; FfiLevel.FAULT -> FAULT
        }
    }
}
