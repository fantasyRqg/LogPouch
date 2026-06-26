package io.logpouch

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@RunWith(RobolectricTestRunner::class)
class CustomPrefixTest {
    @Test
    fun configurableFileNamePrefix() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        // Custom, hyphenated prefix flows through configure -> core.
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE, fileNamePrefix = "acme-mobile"))
        LogPouch.i("App", "started")
        LogPouch.flush()

        val logDir = File(ctx.filesDir, "logpouch")
        assertTrue(
            "active file should use the configured prefix",
            File(logDir, "acme-mobile-active.jsonl").exists(),
        )
        assertFalse(
            "no default-prefix file should be created",
            File(logDir, "logpouch-active.jsonl").exists(),
        )
        LogPouch.shutdown()
    }
}
