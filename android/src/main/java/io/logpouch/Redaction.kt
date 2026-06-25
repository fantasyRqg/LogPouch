package io.logpouch

import uniffi.logpouch_ffi.FfiRedaction

enum class Redaction { MOBILE_SAFE, NONE;
    internal fun toFfi(): FfiRedaction = if (this == MOBILE_SAFE) FfiRedaction.MOBILE_SAFE else FfiRedaction.NONE
    companion object { @JvmStatic fun mobileSafe() = MOBILE_SAFE }
}
