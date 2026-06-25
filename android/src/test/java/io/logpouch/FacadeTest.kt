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
}
