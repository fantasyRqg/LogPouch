package io.logpouch

import uniffi.logpouch_ffi.FfiLogValue
import uniffi.logpouch_ffi.FfiValue

class LogValue private constructor(internal val ffi: FfiLogValue) {
    internal fun toFfi(): FfiLogValue = ffi
    companion object {
        @JvmStatic fun public(v: String) = LogValue(FfiLogValue.Public(FfiValue.Str(v)))
        @JvmStatic fun public(v: Long) = LogValue(FfiLogValue.Public(FfiValue.I64(v)))
        @JvmStatic fun public(v: Double) = LogValue(FfiLogValue.Public(FfiValue.F64(v)))
        @JvmStatic fun public(v: Boolean) = LogValue(FfiLogValue.Public(FfiValue.Bool(v)))
        @JvmStatic fun private(v: String) = LogValue(FfiLogValue.Private(FfiValue.Str(v)))
        @JvmStatic fun secret(v: String) = LogValue(FfiLogValue.Secret(FfiValue.Str(v)))
    }
}
