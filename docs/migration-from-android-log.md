# Migrating from `android.util.Log`

LogPouch ships a drop-in replacement for `android.util.Log`. For existing codebases,
switching is an **import change, not a rewrite** (FR-MIG-1).

## One-line migration

Replace the import at each call site:

```kotlin
import io.logpouch.Log   // was: import android.util.Log
```

Every `android.util.Log` call site now compiles and runs unchanged, routed through
LogPouch — and still mirrored to Logcat if you enable `mirrorToLogcat`.

`io.logpouch.Log` matches `android.util.Log` exactly:

- Methods: `v`, `d`, `i`, `w`, `e`, `wtf`, `println`.
- Overloads: `(tag, msg)`, `(tag, msg, throwable)`, and `(tag, throwable)` for `w`.
- Priority constants: `VERBOSE`, `DEBUG`, `INFO`, `WARN`, `ERROR`, `ASSERT`.
- The `Int` return type (the number of bytes/length, as the platform API returns).

Level mapping:

| `android.util.Log` | LogPouch level |
| --- | --- |
| `v` (VERBOSE) | `trace` |
| `d` (DEBUG) | `debug` |
| `i` (INFO) | `info` |
| `w` (WARN) | `warning` |
| `e` (ERROR) | `error` |
| `wtf` (ASSERT) | `fault` |

## One-time setup

The drop-in shim only records logs once the core is configured. Configure LogPouch
once, early (e.g. in `Application.onCreate()`):

```kotlin
import io.logpouch.LogPouch
import io.logpouch.LogPouchConfig

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        LogPouch.configure(this, LogPouchConfig.releaseDefault())
    }
}
```

Before `configure()` succeeds, log calls are dropped rather than throwing (FR-THR-3),
so adding the import is safe even on code paths that run before init.

## Moving to the recommended API

The drop-in shim is a thin layer over the branded `LogPouch` / `Logger` API
(FR-MIG-5), which is recommended for new code. It unlocks structured metadata with
privacy tags:

```kotlin
import io.logpouch.LogPouch
import io.logpouch.LogValue

val log = LogPouch.logger("Checkout")
log.info("Payment authorized", mapOf(
    "orderId" to LogValue.public("A-1001"),
    "email"   to LogValue.private(userEmail),   // stored <redacted>
    "cardPan" to LogValue.secret(pan),          // always <redacted>
))
```

## Limitations

- `Log.isLoggable(tag, level)` is governed by LogPouch's `minimumLevel`, not the
  system `setprop log.tag.*` settings.
- The `Int` return value is provided for source compatibility; don't rely on its exact
  numeric meaning.
