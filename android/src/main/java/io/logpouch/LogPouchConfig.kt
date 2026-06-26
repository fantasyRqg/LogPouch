package io.logpouch

import uniffi.logpouch_ffi.FfiConfig
import uniffi.logpouch_ffi.FfiFormat
import uniffi.logpouch_ffi.FfiOverflowPolicy

data class LogPouchConfig(
    val minimumLevel: LogLevel,
    val maxFileSizeBytes: Long = 2L * 1024 * 1024,
    val maxFiles: Int = 10,
    val maxTotalSizeBytes: Long = 20L * 1024 * 1024,
    val maxFileAgeSecs: Long = 7L * 24 * 3600,
    val compressionEnabled: Boolean = true,
    val mirrorToLogcat: Boolean = false,
    val flushIntervalMs: Long = 1000,
    val queueSize: Int = 4096,
    val journalSizeBytes: Int = 512 * 1024,
    val redaction: Redaction = Redaction.MOBILE_SAFE,
    val fileNamePrefix: String = "logpouch",
) {
    internal fun toFfi(directory: String, appVersion: String, appBuild: String): FfiConfig = FfiConfig(
        minimumLevel = minimumLevel.toFfi(), logDirectory = directory, platform = "android",
        appVersion = appVersion, appBuild = appBuild,
        fileNamePrefix = fileNamePrefix, fileExtension = "jsonl", format = FfiFormat.JSONL,
        maxFileSizeBytes = maxFileSizeBytes.toULong(), maxFiles = maxFiles.toUInt(),
        maxTotalSizeBytes = maxTotalSizeBytes.toULong(), maxFileAgeSecs = maxFileAgeSecs.toULong(),
        compressionEnabled = compressionEnabled, mirrorToNativeConsole = mirrorToLogcat,
        flushIntervalMs = flushIntervalMs.toULong(), queueSize = queueSize.toUInt(),
        overflowPolicy = FfiOverflowPolicy.DROP_LOWEST_LEVEL, journalSizeBytes = journalSizeBytes.toUInt(),
        sessionTrackingEnabled = true, crashMarkerEnabled = true, redaction = redaction.toFfi())

    companion object {
        @JvmStatic fun releaseDefault() = LogPouchConfig(minimumLevel = LogLevel.INFO, maxFiles = 10, mirrorToLogcat = false)
        @JvmStatic fun debugDefault() = LogPouchConfig(minimumLevel = LogLevel.DEBUG, maxFiles = 5, mirrorToLogcat = true)
    }
}
