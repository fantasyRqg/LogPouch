package io.logpouch

/**
 * Public exception type thrown by the blocking LogPouch operations
 * ([LogPouch.flush], [LogPouch.deleteAllLogs], [LogPouch.createSupportBundle]).
 *
 * Wraps the internal/generated FFI error so the public API never leaks a
 * generated type. The original cause is preserved.
 */
class LogPouchException internal constructor(message: String?, cause: Throwable?) : Exception(message, cause)
