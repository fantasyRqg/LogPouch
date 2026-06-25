package io.logpouch

import org.junit.Assert.assertFalse
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.logpouch_ffi.status

@RunWith(RobolectricTestRunner::class)
class SmokeTest {
    @Test
    fun ffiStatusReachableBeforeConfigure() {
        // Generated binding top-level `status()` → FfiStatus; before configure, enabled == false.
        // Proves JNA loaded the host dylib through the generated bindings.
        assertFalse(status().enabled)
    }
}
