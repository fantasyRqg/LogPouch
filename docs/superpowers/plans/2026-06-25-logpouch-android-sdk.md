# LogPouch Android SDK (Kotlin) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the Kotlin-first `LogPouch` Android SDK — a hand-designed public API (including a drop-in `io.logpouch.Log`) wrapping the generated UniFFI Kotlin bindings — as a Gradle Android library, verified by host-JVM (Robolectric) unit tests.

**Architecture:** A Gradle Android library module. The Rust `logpouch-ffi` cdylib is cross-compiled per-ABI into `jniLibs/`; UniFFI's generated Kotlin bindings (committed) load it via JNA. A hand-written Kotlin API (`LogPouch`, `Logger`, `LogPouchConfig`, `LogLevel`, `LogValue`, drop-in `Log`) wraps the bindings; Logcat mirroring and `Context`-based path resolution live in the wrapper. Verified with Robolectric JVM unit tests running on the host JVM, with JNA loading the host-built `.dylib`.

**Tech Stack:** Kotlin, Android Gradle Plugin, `logpouch-ffi` (UniFFI proc-macro, uniffi 0.31) + `net.java.dev.jna:jna` runtime, `cargo-ndk` (per-ABI `.so`), Robolectric (host-JVM unit tests for `android.util.Log`/`Context`).

## Global Constraints

- **The generated UniFFI bindings are NOT the public API** (TECHNICAL_DESIGN §32). The hand-written `LogPouch`/`Logger`/`Log` API wraps them; generated `Ffi*` types stay internal (`internal`).
- **Android feels like `android.util.Log`** (PRD §9): static `LogPouch.v/d/i/w/e(tag, msg[, throwable])` + instance `LogPouch.logger(tag)`.
- **Drop-in migration (FR-MIG-1):** a class `io.logpouch.Log` matching `android.util.Log` EXACTLY (`v/d/i/w/e/wtf/println`, the `(tag,msg)`/`(tag,msg,tr)`/`(tag,tr)` overloads, `Int` return, priority constants). Migrating = replace `import android.util.Log` with `import io.logpouch.Log`.
- **Eight levels** (PRD §10). **Default log dir:** `context.filesDir/logpouch/` (PRD §14), resolved in the wrapper at `configure`, passed to the core as an absolute path. No storage permission.
- **Logcat mirroring** (FR-MIR-1/2): when `mirrorToLogcat`, mirror each event to `android.util.Log.{v,d,i,w,e}` via a `ConsoleSink` passed to the FFI `configure`; default on in debug.
- **Redaction stays in the core.** The Kotlin layer selects the policy and tags values; never redacts.
- **Java-compatible** (PRD §44): `@JvmStatic`/`@JvmOverloads` on the public boundary; no Kotlin-only types in public signatures of the static API.
- **`minSdk 23`, no external-storage permission; R8/ProGuard-safe** — ship `consumer-rules.pro` keeping JNI/JNA entry points.
- **Package:** Kotlin sources under `android/src/main/java/io/logpouch/`; generated bindings under `android/src/main/java/uniffi/logpouch_ffi/` (committed); `.so` under `android/src/main/jniLibs/<abi>/` (gitignored, built by `scripts/build-android.sh`).
- **uniffi version lock:** committed generated Kotlin bindings + the `.so` must come from the SAME uniffi build (regenerate together).
- **Commit style:** `feat:`/`fix:`/`refactor:`/`test:`/`chore:`, sentence case, no scope, **no `Co-Authored-By`** (a hook strips it).

### Verification tiers (HONEST — this is a headless macOS environment)

- **Verifiable here (REQUIRED to pass):** (1) per-ABI `.so` build via `cargo-ndk` with the installed NDK (`$HOME/Library/Android/sdk/ndk/27.1.12297006`); (2) UniFFI Kotlin binding generation; (3) **host-JVM Robolectric unit tests** of the Kotlin API — JNA loads the host `liblogpouch_ffi.dylib` (`target/aarch64-apple-darwin/release/`) via `-Djna.library.path`, Robolectric stubs `android.util.Log`/`Context`. Task 1 establishes this harness; if it cannot be made green, ESCALATE rather than fake.
- **Deferred (run on an Android-tooled machine / emulator):** on-device **instrumentation tests** (`androidTest`, real `.so` per ABI, emulator) and **AAR publishing** — the scripts/config are written and reviewed here; running them needs an emulator + Maven creds. Each such task's deliverable is the reviewed Gradle config/script + the documented command, explicitly labeled "not run here."
- Environment is set per-task via `export ANDROID_HOME="$HOME/Library/Android/sdk"` and `export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006"`. Gradle is bootstrapped via the committed Gradle wrapper (`./gradlew`).

---

## File Structure

```
settings.gradle.kts                         # includes ":logpouch-android"
android/
  build.gradle.kts                          # Android library module (AGP), JNA + Robolectric deps
  consumer-rules.pro                         # R8/ProGuard keep rules (JNA/JNI)
  src/main/java/io/logpouch/
    LogLevel.kt  LogValue.kt  Redaction.kt
    LogPouchConfig.kt  LogPouchStatus.kt
    LogPouch.kt                              # static facade (configure/log/flush/bundle/...)
    Logger.kt                                # instance logger
    Log.kt                                   # drop-in android.util.Log (FR-MIG-1)
    SupportBundle.kt                         # bundle result wrapper
  src/main/java/uniffi/logpouch_ffi/
    logpouch_ffi.kt                          # GENERATED bindings, COMMITTED
  src/main/jniLibs/<abi>/liblogpouch_ffi.so  # GENERATED (gitignored)
  src/test/java/io/logpouch/                 # Robolectric JVM unit tests (host)
  src/androidTest/java/io/logpouch/          # instrumentation (deferred)
scripts/build-android.sh                     # cargo-ndk → jniLibs (already exists; extend to regen bindings)
gradle/wrapper/gradle-wrapper.properties     # Gradle wrapper (bootstrapped)
gradlew, gradlew.bat
```

---

## Task 1: Gradle module, .so build, bindings, Robolectric JVM harness

Foundational + highest-risk: establishes the Gradle Android library, the native `.so`, the committed bindings, and a host-JVM Robolectric unit test that calls into Rust (proving JNA loads the host dylib). Pins the canonical `./gradlew` test command.

**Files:**
- Create: `settings.gradle.kts`, `android/build.gradle.kts`, `android/consumer-rules.pro`, `android/src/main/AndroidManifest.xml`, the Gradle wrapper, `android/src/main/java/uniffi/logpouch_ffi/logpouch_ffi.kt` (generated, committed), `android/src/test/java/io/logpouch/SmokeTest.kt`
- Modify: `scripts/build-android.sh` (regenerate Kotlin bindings + still build `.so`)

**Interfaces:**
- Produces: a Gradle module `:logpouch-android` that compiles + runs Robolectric JVM unit tests with JNA loading the host dylib; the pinned `./gradlew :logpouch-android:testDebugUnitTest` command.

- [ ] **Step 1: Build the per-ABI .so and regenerate the Kotlin bindings**

Extend `scripts/build-android.sh` so it (a) builds the `.so` for each ABI via cargo-ndk and (b) regenerates the Kotlin bindings into the module. Use:

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to your Android NDK path}"

OUT=android/src/main/jniLibs
mkdir -p "$OUT"
cargo ndk -t arm64-v8a -t x86_64 -t armeabi-v7a -o "$OUT" build -p logpouch-ffi --release

# Regenerate Kotlin bindings (committed) from a built library.
cargo build -p logpouch-ffi --release
LIB="target/release/liblogpouch_ffi.dylib"; [ -f "$LIB" ] || LIB="target/release/liblogpouch_ffi.so"
[ -f "$LIB" ] || { echo "native lib not found: $LIB" >&2; exit 1; }
cargo run -p logpouch-ffi --bin uniffi-bindgen -- generate --library "$LIB" --language kotlin --out-dir build/kotlin-bindings
mkdir -p android/src/main/java/uniffi/logpouch_ffi
cp build/kotlin-bindings/uniffi/logpouch_ffi/logpouch_ffi.kt android/src/main/java/uniffi/logpouch_ffi/logpouch_ffi.kt
echo "Built jniLibs + regenerated Kotlin bindings"
```

Run (with env set):
```bash
export ANDROID_HOME="$HOME/Library/Android/sdk"
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.1.12297006"
chmod +x scripts/build-android.sh && ./scripts/build-android.sh
```
Expected: `android/src/main/jniLibs/{arm64-v8a,x86_64,armeabi-v7a}/liblogpouch_ffi.so` exist and `android/src/main/java/uniffi/logpouch_ffi/logpouch_ffi.kt` is written. If the NDK path differs, use whichever installed NDK version exists under `.../ndk/`.

- [ ] **Step 2: Create `settings.gradle.kts`**

```kotlin
pluginManagement {
    repositories { google(); mavenCentral(); gradlePluginPortal() }
}
dependencyResolutionManagement {
    repositories { google(); mavenCentral() }
}
rootProject.name = "logpouch"
include(":logpouch-android")
project(":logpouch-android").projectDir = file("android")
```

- [ ] **Step 3: Create `android/build.gradle.kts`**

```kotlin
plugins {
    id("com.android.library") version "8.5.0"
    kotlin("android") version "2.0.0"
}

android {
    namespace = "io.logpouch"
    compileSdk = 34
    defaultConfig {
        minSdk = 23
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            isReturnDefaultValues = true
            all {
                // JNA loads the host dylib for host-JVM unit tests.
                it.systemProperty("jna.library.path", "${rootDir}/target/aarch64-apple-darwin/release")
            }
        }
    }
}

kotlin { jvmToolchain(17) }

dependencies {
    implementation("net.java.dev.jna:jna:5.14.0@aar")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("androidx.test:core:1.6.1")
}
```

> Note: uniffi's generated Kotlin uses JNA. On Android it needs `jna:...@aar`; for host-JVM unit tests JNA also needs the desktop JNA classes — `@aar` includes them. If Robolectric can't find the JNA native dispatch on the host, add `testImplementation("net.java.dev.jna:jna:5.14.0")` (the plain jar) alongside. Adapt and document.

- [ ] **Step 4: Gradle wrapper + manifest + consumer rules**

Bootstrap the wrapper (pins Gradle 8.9):
```bash
mkdir -p gradle/wrapper
cat > gradle/wrapper/gradle-wrapper.properties <<'EOF'
distributionBase=GRADLE_USER_HOME
distributionPath=wrapper/dists
distributionUrl=https\://services.gradle.org/distributions/gradle-8.9-bin.zip
zipStoreBase=GRADLE_USER_HOME
zipStorePath=wrapper/dists
EOF
```
Obtain `gradlew` + `gradle-wrapper.jar`: if no `gradle` is on PATH, fetch the wrapper jar (it is tiny) or run `gradle wrapper` once if available. Document the method used. Create `android/src/main/AndroidManifest.xml`:

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android" />
```

Create `android/consumer-rules.pro`:

```
# Keep JNA + uniffi JNI entry points for R8/ProGuard consumers.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.logpouch_ffi.** { *; }
-keep class io.logpouch.** { *; }
```

- [ ] **Step 5: Write the Robolectric smoke test**

`android/src/test/java/io/logpouch/SmokeTest.kt`:

```kotlin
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
```

> Confirm the generated Kotlin exposes `status()` as a top-level function in package `uniffi.logpouch_ffi` (uniffi 0.31). Adjust the import/call to the real generated symbol.

- [ ] **Step 6: Run the JVM unit test (pin the canonical command)**

```bash
export ANDROID_HOME="$HOME/Library/Android/sdk"
./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -30
```
Expected: `BUILD SUCCESSFUL`, the smoke test passes. The FIRST run downloads Gradle 8.9 + AGP + Robolectric (network). If `UnsatisfiedLinkError`/JNA can't find `logpouch_ffi`, verify `jna.library.path` points at the dir holding `liblogpouch_ffi.dylib` (build it first via `cargo build -p logpouch-ffi --release --target aarch64-apple-darwin`) and that the dylib basename matches what the generated bindings request (`logpouch_ffi`). Pin the exact working command in the report.

> ESCALATE (BLOCKED) if, after real effort, Gradle/AGP/Robolectric cannot be bootstrapped headlessly or JNA cannot load the host dylib — do NOT fake a pass. The controller will decide whether to fall back to "reviewed-but-unverified Kotlin + verified .so/bindings."

- [ ] **Step 7: Gitignore artifacts and commit**

```bash
printf '\n/android/src/main/jniLibs\n/.gradle\n/android/build\n/build\n' >> .gitignore
git add settings.gradle.kts android/build.gradle.kts android/consumer-rules.pro android/src/main/AndroidManifest.xml gradle/ gradlew gradlew.bat android/src/main/java/uniffi/logpouch_ffi/logpouch_ffi.kt android/src/test/java/io/logpouch/SmokeTest.kt scripts/build-android.sh .gitignore
git commit -m "chore: scaffold android gradle module, jni bindings, and robolectric harness"
```

> The generated `logpouch_ffi.kt` IS committed; `.so` + Gradle build dirs are gitignored.

---

## Task 2: Public value types — `LogLevel`, `Redaction`, `LogValue`, `LogPouchConfig`, `LogPouchStatus`

**Files:**
- Create: `android/src/main/java/io/logpouch/{LogLevel,Redaction,LogValue,LogPouchConfig,LogPouchStatus}.kt`
- Create: `android/src/test/java/io/logpouch/ValueTypeTest.kt`

**Interfaces:**
- Consumes: generated `FfiLevel`, `FfiRedaction`, `FfiValue`, `FfiLogValue`, `FfiConfig`, `FfiStatus`.
- Produces: public `LogLevel`, `Redaction`, `LogValue` (`public`/`private`/`secret` factories), `LogPouchConfig` (+ `releaseDefault`/`debugDefault`), `LogPouchStatus`, with internal `toFfi()`/`fromFfi()` bridges. `LogPouchConfig.toFfi(directory)` takes the resolved absolute dir.

- [ ] **Step 1: Write the failing Robolectric test**

`android/src/test/java/io/logpouch/ValueTypeTest.kt`:

```kotlin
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
    }

    @Test fun logValueTags() {
        assertTrue(LogValue.private("x").toFfi() is uniffi.logpouch_ffi.FfiLogValue.Private)
        assertTrue(LogValue.public(3L).toFfi() is uniffi.logpouch_ffi.FfiLogValue.Public)
    }
}
```

> Confirm the generated Kotlin enum case spelling (uniffi renders Rust `Error` as `FfiLevel.ERROR` — uppercase — in Kotlin) and the `FfiLogValue`/`FfiValue` sealed-class/case shape; adapt assertions to the real generated forms.

- [ ] **Step 2: Run to verify it fails**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: FAIL — `LogLevel`/`toFfi` unresolved.

- [ ] **Step 3: Implement the value types**

`LogLevel.kt`:

```kotlin
package io.logpouch

import uniffi.logpouch_ffi.FfiLevel

enum class LogLevel { TRACE, DEBUG, INFO, NOTICE, WARNING, ERROR, CRITICAL, FAULT;
    internal fun toFfi(): FfiLevel = when (this) {
        TRACE -> FfiLevel.TRACE; DEBUG -> FfiLevel.DEBUG; INFO -> FfiLevel.INFO; NOTICE -> FfiLevel.NOTICE
        WARNING -> FfiLevel.WARNING; ERROR -> FfiLevel.ERROR; CRITICAL -> FfiLevel.CRITICAL; FAULT -> FfiLevel.FAULT
    }
    internal companion object {
        fun fromFfi(f: FfiLevel): LogLevel = when (f) {
            FfiLevel.TRACE -> TRACE; FfiLevel.DEBUG -> DEBUG; FfiLevel.INFO -> INFO; FfiLevel.NOTICE -> NOTICE
            FfiLevel.WARNING -> WARNING; FfiLevel.ERROR -> ERROR; FfiLevel.CRITICAL -> CRITICAL; FfiLevel.FAULT -> FAULT
        }
    }
}
```

`Redaction.kt`:

```kotlin
package io.logpouch

import uniffi.logpouch_ffi.FfiRedaction

enum class Redaction { MOBILE_SAFE, NONE;
    internal fun toFfi(): FfiRedaction = if (this == MOBILE_SAFE) FfiRedaction.MOBILE_SAFE else FfiRedaction.NONE
    companion object { @JvmStatic fun mobileSafe() = MOBILE_SAFE }
}
```

`LogValue.kt`:

```kotlin
package io.logpouch

import uniffi.logpouch_ffi.FfiLogValue
import uniffi.logpouch_ffi.FfiValue

class LogValue private constructor(internal val ffi: FfiLogValue) {
    internal fun toFfi(): FfiLogValue = ffi
    companion object {
        @JvmStatic fun public(v: String) = LogValue(FfiLogValue.Public(FfiValue.Str(v)))
        @JvmStatic fun public(v: Long) = LogValue(FfiLogValue.Public(FfiValue.I64(v)))
        @JvmStatic fun public(v: Boolean) = LogValue(FfiLogValue.Public(FfiValue.Bool(v)))
        @JvmStatic fun private(v: String) = LogValue(FfiLogValue.Private(FfiValue.Str(v)))
        @JvmStatic fun secret(v: String) = LogValue(FfiLogValue.Secret(FfiValue.Str(v)))
    }
}
```

`LogPouchConfig.kt`:

```kotlin
package io.logpouch

import uniffi.logpouch_ffi.FfiConfig
import uniffi.logpouch_ffi.FfiFormat
import uniffi.logpouch_ffi.FfiOverflowPolicy

data class LogPouchConfig(
    val minimumLevel: LogLevel,
    val maxFileSizeBytes: Long = 2L * 1024 * 1024,
    val maxFiles: Int = 10,
    val maxTotalSizeBytes: Long = 20L * 1024 * 1024,
    val maxFileAgeSecs: Long = 7L * 24 * 3600,
    val compressionEnabled: Boolean = true,
    val mirrorToLogcat: Boolean = false,
    val flushIntervalMs: Long = 1000,
    val queueSize: Int = 4096,
    val journalSizeBytes: Int = 512 * 1024,
    val redaction: Redaction = Redaction.MOBILE_SAFE,
) {
    internal fun toFfi(directory: String, appVersion: String, appBuild: String): FfiConfig = FfiConfig(
        minimumLevel = minimumLevel.toFfi(), logDirectory = directory, platform = "android",
        appVersion = appVersion, appBuild = appBuild,
        fileNamePrefix = "logpouch", fileExtension = "jsonl", format = FfiFormat.JSONL,
        maxFileSizeBytes = maxFileSizeBytes.toULong(), maxFiles = maxFiles.toUInt(),
        maxTotalSizeBytes = maxTotalSizeBytes.toULong(), maxFileAgeSecs = maxFileAgeSecs.toULong(),
        compressionEnabled = compressionEnabled, mirrorToNativeConsole = mirrorToLogcat,
        flushIntervalMs = flushIntervalMs.toULong(), queueSize = queueSize.toUInt(),
        overflowPolicy = FfiOverflowPolicy.DROP_LOWEST_LEVEL, journalSizeBytes = journalSizeBytes.toUInt(),
        sessionTrackingEnabled = true, crashMarkerEnabled = true, redaction = redaction.toFfi())

    companion object {
        @JvmStatic fun releaseDefault() = LogPouchConfig(minimumLevel = LogLevel.INFO, maxFiles = 10, mirrorToLogcat = false)
        @JvmStatic fun debugDefault() = LogPouchConfig(minimumLevel = LogLevel.DEBUG, maxFiles = 5, mirrorToLogcat = true)
    }
}
```

> Confirm the generated `FfiConfig(...)` constructor param names + types (uniffi maps Rust `u64`→Kotlin `ULong`, `u32`→`UInt`, `usize`→`ULong`/`UInt` — CHECK whether `queueSize`/`journalSizeBytes` are `UInt` or `ULong` in the generated Kotlin and cast accordingly) and the `appVersion`/`appBuild` labels. Adapt.

`LogPouchStatus.kt`:

```kotlin
package io.logpouch

import uniffi.logpouch_ffi.FfiStatus

data class LogPouchStatus(
    val enabled: Boolean, val queueDepth: Long, val droppedLogCount: Long, val lastError: String?,
) {
    internal companion object {
        fun fromFfi(s: FfiStatus) = LogPouchStatus(s.enabled, s.queueDepth.toLong(), s.droppedLogCount.toLong(), s.lastError)
    }
}
```

- [ ] **Step 4: Run to verify it passes**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: `BUILD SUCCESSFUL`, ValueTypeTest passes.

- [ ] **Step 5: Commit**

```bash
git add android/src/main/java/io/logpouch/LogLevel.kt android/src/main/java/io/logpouch/Redaction.kt android/src/main/java/io/logpouch/LogValue.kt android/src/main/java/io/logpouch/LogPouchConfig.kt android/src/main/java/io/logpouch/LogPouchStatus.kt android/src/test/java/io/logpouch/ValueTypeTest.kt
git commit -m "feat: add public value types bridging to FFI"
```

---

## Task 3: `LogPouch` facade — configure, log, flush, bundle, delete, status, shutdown, Logcat mirroring

**Files:**
- Create: `android/src/main/java/io/logpouch/{LogPouch,SupportBundle,LogcatSink}.kt`
- Create: `android/src/test/java/io/logpouch/FacadeTest.kt`

**Interfaces:**
- Consumes: generated free funcs `configure`, `logEvent`, `flush`, `createSupportBundle`, `deleteAllLogs`, `setMinimumLevel`, `status`, `shutdown`; `FfiLogEvent`/`FfiErrorInfo`/`FfiBundleOptions`/`FfiBundleMetadata`; the `ConsoleSink` interface; the Task 2 value types; `android.content.Context`; `android.util.Log`.
- Produces: `LogPouch.configure(context, config)`, `LogPouch.v/d/i/w/e(tag, msg[, throwable])`, `LogPouch.log(level, tag, msg, metadata, throwable)`, `LogPouch.flush()`, `LogPouch.createSupportBundle(...) : SupportBundle`, `LogPouch.deleteAllLogs()`, `LogPouch.setMinimumLevel(level)`, `LogPouch.status()`, `LogPouch.shutdown()`, `LogPouch.logger(tag)`. (Blocking calls run on a background `ExecutorService`; `flush`/`createSupportBundle` are synchronous-blocking but documented to call off the main thread, matching Android norms.)

- [ ] **Step 1: Write the failing Robolectric test**

`android/src/test/java/io/logpouch/FacadeTest.kt`:

```kotlin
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
```

- [ ] **Step 2: Run to verify it fails**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: FAIL — `LogPouch.configure` unresolved.

- [ ] **Step 3: Implement `LogcatSink` + the facade**

`LogcatSink.kt`:

```kotlin
package io.logpouch

import android.util.Log
import uniffi.logpouch_ffi.ConsoleSink
import uniffi.logpouch_ffi.FfiLevel

internal class LogcatSink : ConsoleSink {
    override fun write(level: FfiLevel, tag: String, message: String) {
        when (level) {
            FfiLevel.TRACE, FfiLevel.DEBUG -> Log.d(tag, message)
            FfiLevel.INFO, FfiLevel.NOTICE -> Log.i(tag, message)
            FfiLevel.WARNING -> Log.w(tag, message)
            FfiLevel.ERROR, FfiLevel.CRITICAL, FfiLevel.FAULT -> Log.e(tag, message)
        }
    }
}
```

`SupportBundle.kt`:

```kotlin
package io.logpouch
import java.io.File
data class SupportBundle(val file: File)
```

`LogPouch.kt`:

```kotlin
package io.logpouch

import android.content.Context
import uniffi.logpouch_ffi.ConsoleSink
import uniffi.logpouch_ffi.FfiBundleMetadata
import uniffi.logpouch_ffi.FfiBundleOptions
import uniffi.logpouch_ffi.FfiErrorInfo
import uniffi.logpouch_ffi.FfiLogEvent
import uniffi.logpouch_ffi.configure as ffiConfigure
import uniffi.logpouch_ffi.createSupportBundle as ffiCreateSupportBundle
import uniffi.logpouch_ffi.deleteAllLogs as ffiDeleteAllLogs
import uniffi.logpouch_ffi.flush as ffiFlush
import uniffi.logpouch_ffi.logEvent as ffiLogEvent
import uniffi.logpouch_ffi.setMinimumLevel as ffiSetMinimumLevel
import uniffi.logpouch_ffi.shutdown as ffiShutdown
import uniffi.logpouch_ffi.status as ffiStatus
import java.io.File

object LogPouch {
    @Volatile private var minLevel: LogLevel = LogLevel.INFO
    @Volatile private var appVersion: String = "0"
    @Volatile private var appBuild: String = "0"

    @JvmStatic
    fun configure(context: Context, config: LogPouchConfig) {
        val dir = File(context.filesDir, "logpouch").absolutePath
        minLevel = config.minimumLevel
        try {
            val pkg = context.packageManager.getPackageInfo(context.packageName, 0)
            appVersion = pkg.versionName ?: "0"
            @Suppress("DEPRECATION") run { appBuild = pkg.versionCode.toString() }
        } catch (_: Throwable) { /* keep defaults */ }
        val console: ConsoleSink? = if (config.mirrorToLogcat) LogcatSink() else null
        runCatching { ffiConfigure(config.toFfi(dir, appVersion, appBuild), console) }
    }

    @JvmStatic @JvmOverloads fun v(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.TRACE, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun d(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.DEBUG, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun i(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.INFO, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun w(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.WARNING, tag, msg, tr = tr)
    @JvmStatic @JvmOverloads fun e(tag: String, msg: String, tr: Throwable? = null) = log(LogLevel.ERROR, tag, msg, tr = tr)

    @JvmStatic @JvmOverloads
    fun log(level: LogLevel, tag: String, msg: String, metadata: Map<String, LogValue> = emptyMap(), tr: Throwable? = null) {
        if (level < minLevel) return
        val err = tr?.let { FfiErrorInfo(it.javaClass.name, it.message ?: "", android.util.Log.getStackTraceString(it)) }
        val ffiMeta = HashMap<String, uniffi.logpouch_ffi.FfiLogValue>()
        for ((k, value) in metadata) ffiMeta[k] = value.toFfi()
        ffiLogEvent(FfiLogEvent(
            tsMillis = System.currentTimeMillis().toULong(), level = level.toFfi(), tag = tag, message = msg,
            thread = Thread.currentThread().name, source = null, error = err, metadata = ffiMeta, sessionId = ""))
    }

    @JvmStatic fun logger(tag: String): Logger = Logger(tag)
    @JvmStatic fun setMinimumLevel(level: LogLevel) { minLevel = level; ffiSetMinimumLevel(level.toFfi()) }
    @JvmStatic fun status(): LogPouchStatus = LogPouchStatus.fromFfi(ffiStatus())
    @JvmStatic fun flush() { ffiFlush() }
    @JvmStatic fun deleteAllLogs() { ffiDeleteAllLogs() }
    @JvmStatic fun shutdown() { runCatching { ffiShutdown() } }

    @JvmStatic @JvmOverloads
    fun createSupportBundle(outputDir: File, includeDeviceInfo: Boolean = true, includeSessionInfo: Boolean = true, compress: Boolean = true): SupportBundle {
        val opts = FfiBundleOptions(includeDeviceInfo, includeSessionInfo, compress)
        val meta = FfiBundleMetadata(platform = "android", logpouchVersion = "0.1.0",
            appBundleId = "io.logpouch", appVersion = appVersion, appBuild = appBuild)
        val path = ffiCreateSupportBundle(outputDir.absolutePath, opts, meta)
        return SupportBundle(File(path))
    }
}
```

> Confirm generated free-function names + arg labels + `FfiLogEvent`/`FfiErrorInfo`/`FfiBundleMetadata` constructor labels + whether the throwing funcs declare checked exceptions in Kotlin (uniffi maps `Result<_, FfiError>` to a thrown `FfiError` — wrap `flush`/`createSupportBundle`/`deleteAllLogs` accordingly). The `level < minLevel` gate uses enum `compareTo` (declaration order = severity, which matches Trace<…<Fault). Adapt to the real generated symbols.

- [ ] **Step 4: Run to verify it passes**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: `BUILD SUCCESSFUL`, FacadeTest passes (redaction crosses FFI; file written under Robolectric's `filesDir`, read back, deleted).

- [ ] **Step 5: Commit**

```bash
git add android/src/main/java/io/logpouch/LogPouch.kt android/src/main/java/io/logpouch/LogcatSink.kt android/src/main/java/io/logpouch/SupportBundle.kt android/src/test/java/io/logpouch/FacadeTest.kt
git commit -m "feat: add LogPouch facade with logcat mirroring and support bundles"
```

---

## Task 4: Instance `Logger` + structured metadata

**Files:**
- Create: `android/src/main/java/io/logpouch/Logger.kt`
- Create: `android/src/test/java/io/logpouch/LoggerTest.kt`

**Interfaces:**
- Consumes: `LogPouch.log(...)`, `LogValue`, `LogLevel`.
- Produces: `Logger` (a category instance) with `trace/debug/info/notice/warning/error/critical/fault(message, metadata, throwable)`.

- [ ] **Step 1: Write the failing test**

`android/src/test/java/io/logpouch/LoggerTest.kt`:

```kotlin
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
```

- [ ] **Step 2: Run to verify it fails**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: FAIL — `LogPouch.logger(...).info(message, metadata)` overload unresolved.

- [ ] **Step 3: Implement `Logger`**

```kotlin
package io.logpouch

class Logger internal constructor(private val tag: String) {
    @JvmOverloads fun trace(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.TRACE, tag, message, metadata)
    @JvmOverloads fun debug(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.DEBUG, tag, message, metadata)
    @JvmOverloads fun info(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.INFO, tag, message, metadata)
    @JvmOverloads fun notice(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.NOTICE, tag, message, metadata)
    @JvmOverloads fun warning(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.WARNING, tag, message, metadata)
    @JvmOverloads fun error(message: String, throwable: Throwable? = null, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.ERROR, tag, message, metadata, throwable)
    @JvmOverloads fun critical(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.CRITICAL, tag, message, metadata)
    @JvmOverloads fun fault(message: String, metadata: Map<String, LogValue> = emptyMap()) = LogPouch.log(LogLevel.FAULT, tag, message, metadata)
}
```

- [ ] **Step 4: Run to verify it passes**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: `BUILD SUCCESSFUL`, LoggerTest passes (private metadata redacted by core).

- [ ] **Step 5: Commit**

```bash
git add android/src/main/java/io/logpouch/Logger.kt android/src/test/java/io/logpouch/LoggerTest.kt
git commit -m "feat: add instance logger with structured metadata"
```

---

## Task 5: Drop-in `io.logpouch.Log` (FR-MIG-1) + Java compatibility

**Files:**
- Create: `android/src/main/java/io/logpouch/Log.kt`
- Create: `android/src/test/java/io/logpouch/DropInLogTest.kt`

**Interfaces:**
- Consumes: `LogPouch.log(...)`, `LogLevel`.
- Produces: `io.logpouch.Log` — an object with `@JvmStatic` methods matching `android.util.Log` exactly (`v/d/i/w/e/wtf/println` + overloads, `Int` return, priority constants), routing into LogPouch.

- [ ] **Step 1: Write the failing test**

`android/src/test/java/io/logpouch/DropInLogTest.kt`:

```kotlin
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
```

- [ ] **Step 2: Run to verify it fails**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: FAIL — `io.logpouch.Log` unresolved.

- [ ] **Step 3: Implement the drop-in `Log`**

```kotlin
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
```

- [ ] **Step 4: Run to verify it passes**

Run: `./gradlew :logpouch-android:testDebugUnitTest --console=plain 2>&1 | tail -20`
Expected: `BUILD SUCCESSFUL`, DropInLogTest passes.

- [ ] **Step 5: Commit**

```bash
git add android/src/main/java/io/logpouch/Log.kt android/src/test/java/io/logpouch/DropInLogTest.kt
git commit -m "feat: add drop-in android.util.Log replacement"
```

---

## Task 6: AAR assembly + publishing config (deferred-run)

**Files:**
- Modify: `android/build.gradle.kts` (add `maven-publish` + POM coordinates `io.logpouch:logpouch-android`)

**Interfaces:**
- Produces: a `./gradlew :logpouch-android:assembleRelease` AAR (bundles `jniLibs`) + a `publishToMavenLocal` config.

> The AAR `assembleRelease` IS runnable here (no emulator needed) and SHOULD be run; Maven Central publishing is config-only (deferred — needs creds).

- [ ] **Step 1: Add the publishing block to `android/build.gradle.kts`**

```kotlin
// at top-level plugins {}: add
//   id("maven-publish")
afterEvaluate {
    publishing {
        publications {
            create<MavenPublication>("release") {
                from(components["release"])
                groupId = "io.logpouch"; artifactId = "logpouch-android"; version = "0.1.0"
            }
        }
    }
}
```
Also add `publishing { singleVariant("release") }` inside `android {}` if AGP 8 requires it for the `release` component.

- [ ] **Step 2: Assemble the AAR (run here)**

Run: `./gradlew :logpouch-android:assembleRelease --console=plain 2>&1 | tail -15`
Expected: `BUILD SUCCESSFUL`; `android/build/outputs/aar/logpouch-android-release.aar` exists. Verify it bundles `jniLibs/*/liblogpouch_ffi.so` (`unzip -l .../logpouch-android-release.aar | grep liblogpouch_ffi`). If AGP requires the `singleVariant` publishing declaration, add it and rerun. Document the result.

- [ ] **Step 3: Commit**

```bash
git add android/build.gradle.kts
git commit -m "chore: add AAR publishing configuration"
```

---

## Out of scope (later)

- On-device **instrumentation tests** (`src/androidTest/`, real per-ABI `.so`, emulator) — write/run on an Android-tooled machine.
- Maven Central credentials/signing + actual publish; an `examples/android-demo` app; CocoaPods/CI.
- Obj-C-style niceties; advanced crash handling.

## Self-review notes

- **Spec coverage:** Kotlin-first + Java-compatible API feeling like `android.util.Log` (Tasks 3/5) ✓; eight levels (Task 2) ✓; `context.filesDir/logpouch/` default (Task 3 `configure`) ✓; Logcat mirroring via `ConsoleSink` (Task 3) ✓; `LogValue` public/private/secret (Task 2) ✓; `LogPouchConfig` presets (Task 2) ✓; **drop-in `io.logpouch.Log` FR-MIG-1** (Task 5) ✓; structured metadata (Task 4) ✓; support bundle (Task 3) ✓; status/deleteAllLogs/setMinimumLevel/shutdown (Task 3) ✓; AAR/Maven (Task 6) ✓; redaction stays in core (Tasks 3/4 design) ✓; session_id stamped by core (`sessionId = ""` → core fills, per the session-wiring fix already on dev). minSdk 23, consumer ProGuard rules (Task 1) ✓.
- **Verification:** native `.so` (cargo-ndk, Task 1) + Kotlin binding generation (Task 1) + host-JVM Robolectric unit tests (Tasks 1-5, JNA loads the host dylib) are the in-environment proof; AAR assembly (Task 6) is runnable here; emulator instrumentation + Maven publish are deferred with reviewed config. Task 1 ESCALATES if the Gradle/Robolectric/JNA harness can't be made green rather than faking.
- **Known adaptation points (flagged in-task):** exact generated Kotlin symbol spellings — `FfiLevel.ERROR` (uppercase enum), `FfiLogValue.Public`/`FfiValue.Str` sealed-class shapes, `FfiConfig(...)` `ULong`/`UInt` param types and `appVersion`/`appBuild` labels, free-function names + thrown `FfiError` on the `Result`-returning ones — must be matched against the committed `uniffi/logpouch_ffi/logpouch_ffi.kt`. Task 1 produces it; Tasks 2-5 adapt.
- **Type consistency:** `toFfi()`/`fromFfi()` bridge naming uniform; facade, Logger, and drop-in `Log` all route through `LogPouch.log(...)`; `LogPouchConfig.toFfi(dir, appVersion, appBuild)` matches the post-session-fix `FfiConfig` (with `appVersion`/`appBuild`).
```
