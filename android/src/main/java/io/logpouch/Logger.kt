package io.logpouch

/** A tag-bound convenience wrapper over the [LogPouch] facade. */
class Logger internal constructor(private val tag: String) {
    @JvmOverloads fun v(msg: String, tr: Throwable? = null) = LogPouch.v(tag, msg, tr)
    @JvmOverloads fun d(msg: String, tr: Throwable? = null) = LogPouch.d(tag, msg, tr)
    @JvmOverloads fun i(msg: String, tr: Throwable? = null) = LogPouch.i(tag, msg, tr)
    @JvmOverloads fun w(msg: String, tr: Throwable? = null) = LogPouch.w(tag, msg, tr)
    @JvmOverloads fun e(msg: String, tr: Throwable? = null) = LogPouch.e(tag, msg, tr)

    @JvmOverloads
    fun log(level: LogLevel, msg: String, metadata: Map<String, LogValue> = emptyMap(), tr: Throwable? = null) =
        LogPouch.log(level, tag, msg, metadata, tr)
}
