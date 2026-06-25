package io.logpouch

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@RunWith(RobolectricTestRunner::class)
class LoggerTest {
    @Test fun loggerWritesWithCategoryAndPrivateMetadataRedacted() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE, redaction = Redaction.MOBILE_SAFE))
        val log = LogPouch.logger("Checkout")
        log.info("Payment submitted", mapOf("cartId" to LogValue.private("cart-7788"), "itemCount" to LogValue.public(3L)))
        LogPouch.flush()

        val text = File(ctx.filesDir, "logpouch/logpouch-active.jsonl").readText()
        assertTrue(text.contains("Checkout"))
        assertFalse("private value redacted", text.contains("cart-7788"))
        assertTrue(text.contains("itemCount"))
        LogPouch.shutdown()
    }
}
