package io.logpouch

import android.content.Context
import uniffi.logpouch_ffi.ConsoleSink
import uniffi.logpouch_ffi.FfiBundleMetadata
import uniffi.logpouch_ffi.FfiBundleOptions
import uniffi.logpouch_ffi.FfiErrorInfo
import uniffi.logpouch_ffi.FfiException
import uniffi.logpouch_ffi.FfiLogEvent
import uniffi.logpouch_ffi.FfiLogValue
import uniffi.logpouch_ffi.configure as ffiConfigure
import uniffi.logpouch_ffi.createSupportBundle as ffiCreateSupportBundle
import uniffi.logpouch_ffi.deleteAllLogs as ffiDeleteAllLogs
import uniffi.logpouch_ffi.flush as ffiFlush
import uniffi.logpouch_ffi.logEvent as ffiLogEvent
import uniffi.logpouch_ffi.setMinimumLevel as ffiSetMinimumLevel
import uniffi.logpouch_ffi.shutdown as ffiShutdown
import uniffi.logpouch_ffi.status as ffiStatus
import java.io.File

/**
 * Static facade over the native LogPouch core.
 *
 * Logs are written by the Rust core (redaction, batching, rotation all happen across the FFI).
 * Blocking calls ([flush], [createSupportBundle]) should be invoked off the main thread, per
 * Android norms; [log] and friends are cheap (they enqueue into the native ring buffer).
 */
object LogPouch {
    @Volatile private var configured = false
    @Volatile private var minLevel: LogLevel = LogLevel.INFO
    @Volatile private var appVersion: String = "0"
    @Volatile private var appBuild: String = "0"
    @Volatile private var packageName: String = "io.logpouch"

    /**
     * Configures the native core. Per FR-THR-3, logging init must never crash the host app:
     * any failure from the native layer is swallowed (one breadcrumb is emitted to logcat).
     * This method does not throw.
     */
    @JvmStatic
    fun configure(context: Context, config: LogPouchConfig) {
        val dirFile = File(context.filesDir, "logpouch")
        dirFile.mkdirs()
        val dir = dirFile.absolutePath
        minLevel = config.minimumLevel
        packageName = context.packageName
        try {
            val pkg = context.packageManager.getPackageInfo(context.packageName, 0)
            appVersion = pkg.versionName ?: "0"
            @Suppress("DEPRECATION") run { appBuild = pkg.versionCode.toString() }
        } catch (_: Throwable) { /* keep defaults */ }
        val console: ConsoleSink? = if (config.mirrorToLogcat) LogcatSink() else null
        runCatching { ffiConfigure(config.toFfi(dir, appVersion, appBuild), console) }
            .onSuccess { configured = true }
            .onFailure { android.util.Log.e("LogPouch", "configure failed", it) }
    }

    @JvmStatic @JvmOverloads fun v(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.TRACE, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun d(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.DEBUG, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun i(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.INFO, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun w(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.WARNING, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun e(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.ERROR, tag, msg, tr = tr)

    @JvmStatic @JvmOverloads
    fun log(level: LogLevel, tag: String, msg: String, metadata: Map<String, LogValue> = emptyMap(), tr: Throwable? = null) {
        // Until configure() succeeds the native core is absent (e.g. a host-JVM unit test with
        // no JNA dispatch library); drop the event rather than crash the caller (FR-THR-3).
        if (!configured) return
        // Enum declaration order is severity order (TRACE..FAULT), so compareTo gates correctly.
        if (level < minLevel) return
        val err = tr?.let {
            FfiErrorInfo(it.javaClass.name, it.message ?: "", android.util.Log.getStackTraceString(it))
        }
        val ffiMeta = HashMap<String, FfiLogValue>()
        for ((k, value) in metadata) ffiMeta[k] = value.toFfi()
        // logEvent does not throw across the FFI; it never fails the caller.
        ffiLogEvent(
            FfiLogEvent(
                tsMillis = System.currentTimeMillis().toULong(),
                level = level.toFfi(),
                tag = tag,
                message = msg,
                thread = Thread.currentThread().name,
                source = null,
                error = err,
                metadata = ffiMeta,
                sessionId = "",
            ),
        )
    }

    @JvmStatic fun logger(tag: String): Logger = Logger(tag)

    @JvmStatic fun setMinimumLevel(level: LogLevel) {
        minLevel = level
        // setMinimumLevel does not throw across the FFI.
        ffiSetMinimumLevel(level.toFfi())
    }

    /** Current native status. Does not throw across the FFI. */
    @JvmStatic fun status(): LogPouchStatus = LogPouchStatus.fromFfi(ffiStatus())

    /** Blocks until queued logs are written. Throws [LogPouchException] on I/O failure. */
    @JvmStatic @Throws(LogPouchException::class)
    fun flush() {
        try { ffiFlush() } catch (e: FfiException) { throw LogPouchException(e.message, e) }
    }

    /** Deletes all on-disk logs. Throws [LogPouchException] on I/O failure. */
    @JvmStatic @Throws(LogPouchException::class)
    fun deleteAllLogs() {
        try { ffiDeleteAllLogs() } catch (e: FfiException) { throw LogPouchException(e.message, e) }
    }

    /** Stops the core and flushes. Tolerant of being called when not configured. */
    @JvmStatic fun shutdown() { runCatching { ffiShutdown() } }

    /**
     * Produces a support bundle under [outputDir]. Blocking; throws
     * [LogPouchException] on failure. Call off the main thread.
     */
    @JvmStatic @JvmOverloads @Throws(LogPouchException::class)
    fun createSupportBundle(
        outputDir: File,
        includeDeviceInfo: Boolean = true,
        includeSessionInfo: Boolean = true,
        compress: Boolean = true,
    ): SupportBundle {
        val opts = FfiBundleOptions(includeDeviceInfo, includeSessionInfo, compress)
        val meta = FfiBundleMetadata(
            platform = "android",
            logpouchVersion = "0.1.0",
            appBundleId = packageName,
            appVersion = appVersion,
            appBuild = appBuild,
        )
        val path = try {
            ffiCreateSupportBundle(outputDir.absolutePath, opts, meta)
        } catch (e: FfiException) {
            throw LogPouchException(e.message, e)
        }
        return SupportBundle(File(path))
    }
}
