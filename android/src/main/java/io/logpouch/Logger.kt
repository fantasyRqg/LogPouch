package io.logpouch

/** A tag-bound convenience wrapper over the [LogPouch] facade. */
class Logger internal constructor(private val tag: String) {
    @JvmOverloads fun v(msg: String, tr: Throwable? = null) = LogPouch.v(tag, msg, tr)
    @JvmOverloads fun d(msg: String, tr: Throwable? = null) = LogPouch.d(tag, msg, tr)
    @JvmOverloads fun i(msg: String, tr: Throwable? = null) = LogPouch.i(tag, msg, tr)
    @JvmOverloads fun w(msg: String, tr: Throwable? = null) = LogPouch.w(tag, msg, tr)
    @JvmOverloads fun e(msg: String, tr: Throwable? = null) = LogPouch.e(tag, msg, tr)

    @JvmOverloads fun trace(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.TRACE, tag, message, metadata)
    @JvmOverloads fun debug(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.DEBUG, tag, message, metadata)
    @JvmOverloads fun info(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.INFO, tag, message, metadata)
    @JvmOverloads fun notice(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.NOTICE, tag, message, metadata)
    @JvmOverloads fun warning(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.WARNING, tag, message, metadata)
    @JvmOverloads fun error(message: String, throwable: Throwable? = null, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.ERROR, tag, message, metadata, throwable)
    @JvmOverloads fun critical(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.CRITICAL, tag, message, metadata)
    @JvmOverloads fun fault(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.FAULT, tag, message, metadata)

    @JvmOverloads
    fun log(level: LogLevel, msg: String, metadata: Map<String, LogValue> = emptyMap(), tr: Throwable? = null) =
        LogPouch.log(level, tag, msg, metadata, tr)
}
