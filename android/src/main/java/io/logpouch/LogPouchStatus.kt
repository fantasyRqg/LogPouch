package io.logpouch

import uniffi.logpouch_ffi.FfiStatus

data class LogPouchStatus(
    val enabled: Boolean, val queueDepth: Long, val droppedLogCount: Long, val lastError: String?,
) {
    internal companion object {
        fun fromFfi(s: FfiStatus) = LogPouchStatus(s.enabled, s.queueDepth.toLong(), s.droppedLogCount.toLong(), s.lastError)
    }
}
