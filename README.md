# LogPouch

**Production-safe logging & diagnostics for Android and iOS, with a shared Rust core.**

LogPouch stores app-owned, rotated log files locally, redacts sensitive data by
default, mirrors to the native console (Logcat / OSLog), and exports a single-call
**support bundle** you can attach to a bug report — all without standing up a backend.

> **Native API outside, shared correctness inside.** LogPouch is a mobile SDK with a
> Rust engine inside, not a Rust library with mobile bindings. Kotlin and Swift
> developers never see, configure, or build the Rust toolchain.

See [`docs/PRD.md`](docs/PRD.md) and [`docs/TECHNICAL_DESIGN.md`](docs/TECHNICAL_DESIGN.md)
for the full product and engineering rationale.

## Why

Logcat and OSLog are ephemeral and can't be pulled from a user's device after the
fact. Hand-rolled file loggers leak PII, never rotate, fill the disk, or corrupt on
crash. Crash reporters capture the crash but not the breadcrumbs leading up to it.

LogPouch closes that gap with a small, safe, native-feeling SDK on both platforms.

## Features

- **Eight log levels** — `trace, debug, info, notice, warning, error, critical, fault`.
- **Idiomatic APIs** — Android feels like `android.util.Log`; iOS feels like Apple's
  `Logger`. Drop-in `io.logpouch.Log` and `LogPouch.Logger` shims let you migrate by
  changing an import.
- **Safe by default** — built-in `mobileSafe` redaction (emails, phone numbers,
  tokens, JWTs, auth headers, card numbers, …) plus per-value `public` / `private` /
  `secret` privacy tags. Redaction runs in the Rust core, so it's identical on both
  platforms and can't be bypassed.
- **App-owned storage** — JSON Lines logs in private app storage (Android
  `filesDir/logpouch/`, iOS `Application Support/LogPouch/`). No storage permission.
- **Rotation & retention** — size-based rotation with hard ceilings on file count,
  total bytes, and age. Rotated files are immutable, gzip-compressed, and sort
  chronologically. Logging can never fill the disk.
- **Crash-safe & durable** — a durable mmap-journal staging layer means logs written
  before a crash are recoverable on the next launch; high-severity events flush
  promptly.
- **Never blocks, never crashes the host** — log calls enqueue and return; all I/O
  happens off the caller's thread. A bounded queue with a configurable overflow policy
  caps memory, and every failure path (disk full, rename failure, corrupt file) is
  recorded in `status()` rather than thrown.
- **One-call support bundles** — `createSupportBundle(...)` produces a compressed
  archive with a `manifest.json`, copied logs, and `app`/`device`/`session` metadata,
  each file's SHA-256, and the redaction policy applied.

## Repository layout

| Path | Contents |
| --- | --- |
| `core/` | `logpouch-core` — the platform-agnostic Rust engine (fully host-unit-testable). |
| `ffi/` | `logpouch-ffi` — the UniFFI layer over the core. |
| `android/` | Kotlin SDK (`io.logpouch`), packaged as an AAR. |
| `ios/` | Swift SDK (`LogPouch`), distributed as a binary `XCFramework` via SwiftPM. |
| `bindings/` | Generated UniFFI binding sources. |
| `scripts/` | `build-android.sh`, `build-ios.sh`, `build-xcframework.sh`, `generate-bindings.sh`. |
| `docs/` | PRD, technical design, and migration guides. |

## Installation

### Android (Maven Central)

```kotlin
dependencies {
    implementation("io.github.fantasyrqg:logpouch-android:0.1.1")
}
```

Requires `minSdk 23`. The AAR bundles the native libraries and ships consumer
ProGuard/R8 rules.

### iOS (Swift Package Manager)

```swift
.package(url: "https://github.com/fantasyRqg/LogPouch.git", from: "0.1.0")
```

Requires iOS 13.0+. No Rust toolchain required.

## Quick start

### Android

```kotlin
import io.logpouch.LogPouch
import io.logpouch.LogPouchConfig
import io.logpouch.LogValue

// In Application.onCreate()
LogPouch.configure(this, LogPouchConfig.releaseDefault())

// Simple, android.util.Log-style calls
LogPouch.i("Network", "Request completed")
LogPouch.e("Network", "Request failed", throwable)

// Structured metadata with privacy tags
val log = LogPouch.logger("Checkout")
log.info("Payment authorized", mapOf(
    "orderId" to LogValue.public("A-1001"),
    "email"   to LogValue.private(userEmail),   // stored <redacted>
    "cardPan" to LogValue.secret(pan),          // always <redacted>
))

// Export a support bundle (off the main thread)
val bundle = LogPouch.createSupportBundle(outputDir = cacheDir)
```

Already using `android.util.Log`? Migrate by changing one import — call sites compile
and run unchanged, now routed through LogPouch:

```kotlin
import io.logpouch.Log   // was: import android.util.Log
```

See [`docs/migration-from-android-log.md`](docs/migration-from-android-log.md) and
[`docs/migration-from-nslog-oslog.md`](docs/migration-from-nslog-oslog.md) for the full
migration guides.

### iOS

```swift
import LogPouch

// At launch
LogPouch.configure(.releaseDefault())

// Simple global calls
LogPouch.info("Request completed", tag: "Network")
LogPouch.error("Request failed", tag: "Network", error: error)

// Category logger, os.Logger-style
let log = LogPouch.logger(category: "Checkout")
log.info("Payment authorized")

// Export a support bundle
let url = try await LogPouch.createSupportBundle(
    outputDirectory: NSTemporaryDirectory()
)
```

## Configuration

`LogPouchConfig` ships `debugDefault()` and `releaseDefault()` presets. Key knobs
(defaults shown):

| Setting | Default | Notes |
| --- | --- | --- |
| `minimumLevel` | `INFO` (release) / `DEBUG` (debug) | Disabled-level calls are near-free. |
| `maxFileSizeBytes` | 2 MiB | Rotate the active file past this size. |
| `maxFiles` | 10 | Retained rotated files. |
| `maxTotalSizeBytes` | 20 MiB | Hard storage ceiling. |
| `maxFileAgeSecs` | 7 days | Age-based retention. |
| `compressionEnabled` | `true` | Gzip rotated files (active file never compressed). |
| `mirrorToLogcat` / `mirrorToOSLog` | `false` (release) / `true` (debug) | Native console mirror, redaction-honoring. |
| `redaction` | `mobileSafe` | Built-in redactor. |

## Privacy & control

Both platforms provide `flush()`, `shutdown()`, `setMinimumLevel(...)`,
`deleteAllLogs()`, and `status()` (reports `enabled`, current file path/size, rotated
file count, queue depth, dropped-log count, and last error). Logs stay app-private
until you explicitly share or upload a bundle.

## Building from source

The Rust core has no FFI or platform dependencies, so it unit-tests on the host:

```bash
cargo test                      # core + ffi tests
./scripts/build-android.sh      # native libs + AAR
./scripts/build-ios.sh          # XCFramework + Swift package
```

## Development

LogPouch is built with **test-driven development** — see [`CLAUDE.md`](CLAUDE.md).
Stable contracts (JSONL output, bundle `manifest.json`, redaction output, rotation
naming) are guarded by golden-file tests, and failure paths are covered explicitly.

## Status

LogPouch is at **v0.1 (MVP)**. The log and support-bundle schemas are versioned and
will be frozen at v1.0.

## License

Apache-2.0.
