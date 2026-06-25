package io.logpouch

import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@RunWith(RobolectricTestRunner::class)
class DropInLogTest {
    @Test fun dropInLogRoutesToLogPouch() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        LogPouch.configure(ctx, LogPouchConfig(minimumLevel = LogLevel.TRACE))
        // Same call shape as android.util.Log — only the import differs.
        val r = Log.i("Checkout", "Started")
        Log.e("Checkout", "Failed", RuntimeException("boom"))
        assertTrue("returns a non-negative int like android.util.Log", r >= 0)
        LogPouch.flush()
        val text = File(ctx.filesDir, "logpouch/logpouch-active.jsonl").readText()
        assertTrue(text.contains("Started"))
        assertTrue(text.contains("Checkout"))
        LogPouch.shutdown()
    }
}
