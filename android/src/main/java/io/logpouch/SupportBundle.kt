package io.logpouch

import java.io.File

/** Result of [LogPouch.createSupportBundle]: the file written by the native core. */
data class SupportBundle(val file: File)
