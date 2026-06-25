package io.logpouch

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@RunWith(RobolectricTestRunner::class)
class FacadeTest {
    @Test fun configureLogFlushRedactDeleteShutdown() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE))
        LogPouch.i("Net", "contact user@example.com now")
        LogPouch.flush()

        val active = File(ctx.filesDir, "logpouch/logpouch-active.jsonl")
        val text = active.readText()
        assertTrue(text.contains("\"message\""))
        assertFalse("email must be redacted", text.contains("user@example.com"))
        assertTrue(text.contains("Net"))

        assertTrue(LogPouch.status().enabled)
        LogPouch.deleteAllLogs()
        assertFalse(active.exists())
        LogPouch.shutdown()
    }

    /** FR-THR-3: logging init must never crash the host app. */
    @Test fun configureDoesNotThrowWhenDirIsUnusable() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        // Block the "logpouch" directory by occupying its path with a regular file,
        // so mkdirs() fails and the native configure cannot use the directory.
        val blocker = File(ctx.filesDir, "logpouch")
        blocker.deleteRecursively()
        blocker.parentFile?.mkdirs()
        blocker.writeText("not a directory")
        // Must not throw, regardless of native outcome.
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE))
        blocker.delete()
        LogPouch.shutdown()
    }

    /** §32: blocking ops surface the public [LogPouchException], not the generated FfiException. */
    @Test fun flushAfterShutdownThrowsLogPouchException() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE))
        LogPouch.shutdown()
        // After shutdown the core is NotConfigured; the FFI returns Err, which is
        // rethrown as the public LogPouchException.
        assertThrows(LogPouchException::class.java) { LogPouch.flush() }
    }
}
