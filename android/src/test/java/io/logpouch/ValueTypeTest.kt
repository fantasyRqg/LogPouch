package io.logpouch

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.logpouch_ffi.FfiLevel
import uniffi.logpouch_ffi.FfiRedaction

@RunWith(RobolectricTestRunner::class)
class ValueTypeTest {
    @Test fun levelBridges() {
        assertEquals(FfiLevel.ERROR, LogLevel.ERROR.toFfi())
        assertEquals(LogLevel.FAULT, LogLevel.fromFfi(FfiLevel.FAULT))
    }

    @Test fun configToFfiCarriesValues() {
        val cfg = LogPouchConfig.releaseDefault()
        val ffi = cfg.toFfi("/tmp/lp", "1.2.0", "120")
        assertEquals("/tmp/lp", ffi.logDirectory)
        assertEquals(10u, ffi.maxFiles)
        assertEquals(FfiRedaction.MOBILE_SAFE, ffi.redaction)
        assertEquals("android", ffi.platform)
        assertEquals("1.2.0", ffi.appVersion)
        assertEquals("120", ffi.appBuild)
    }

    @Test fun logValueTags() {
        assertTrue(LogValue.private("x").toFfi() is uniffi.logpouch_ffi.FfiLogValue.Private)
        assertTrue(LogValue.public(3L).toFfi() is uniffi.logpouch_ffi.FfiLogValue.Public)
    }

    @Test fun statusBridges() {
        val status = LogPouchStatus.fromFfi(
            uniffi.logpouch_ffi.FfiStatus(
                enabled = true, queueDepth = 5u, droppedLogCount = 7uL, lastError = "boom"
            )
        )
        assertEquals(true, status.enabled)
        assertEquals(5L, status.queueDepth)
        assertEquals(7L, status.droppedLogCount)
        assertEquals("boom", status.lastError)
    }
}
