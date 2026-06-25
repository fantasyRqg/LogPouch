package io.logpouch

/** Drop-in replacement for android.util.Log: change `import android.util.Log` to `import io.logpouch.Log`. */
object Log {
    const val VERBOSE = 2; const val DEBUG = 3; const val INFO = 4
    const val WARN = 5; const val ERROR = 6; const val ASSERT = 7

    @JvmStatic fun v(tag: String, msg: String): Int = emit(LogLevel.TRACE, tag, msg, null)
    @JvmStatic fun v(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.TRACE, tag, msg, tr)
    @JvmStatic fun d(tag: String, msg: String): Int = emit(LogLevel.DEBUG, tag, msg, null)
    @JvmStatic fun d(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.DEBUG, tag, msg, tr)
    @JvmStatic fun i(tag: String, msg: String): Int = emit(LogLevel.INFO, tag, msg, null)
    @JvmStatic fun i(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.INFO, tag, msg, tr)
    @JvmStatic fun w(tag: String, msg: String): Int = emit(LogLevel.WARNING, tag, msg, null)
    @JvmStatic fun w(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.WARNING, tag, msg, tr)
    @JvmStatic fun w(tag: String, tr: Throwable?): Int = emit(LogLevel.WARNING, tag, "", tr)
    @JvmStatic fun e(tag: String, msg: String): Int = emit(LogLevel.ERROR, tag, msg, null)
    @JvmStatic fun e(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.ERROR, tag, msg, tr)
    @JvmStatic fun wtf(tag: String, msg: String): Int = emit(LogLevel.FAULT, tag, msg, null)
    @JvmStatic fun wtf(tag: String, msg: String, tr: Throwable?): Int = emit(LogLevel.FAULT, tag, msg, tr)
    @JvmStatic fun println(priority: Int, tag: String, msg: String): Int = emit(levelFor(priority), tag, msg, null)

    private fun levelFor(p: Int): LogLevel = when (p) {
        VERBOSE -> LogLevel.TRACE; DEBUG -> LogLevel.DEBUG; INFO -> LogLevel.INFO
        WARN -> LogLevel.WARNING; ERROR -> LogLevel.ERROR; ASSERT -> LogLevel.FAULT; else -> LogLevel.INFO
    }
    private fun emit(level: LogLevel, tag: String, msg: String, tr: Throwable?): Int {
        LogPouch.log(level, tag, msg, tr = tr)
        return msg.length
    }
}
