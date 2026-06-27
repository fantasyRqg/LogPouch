# Migrating from `NSLog` / `os.Logger`

LogPouch provides a `Logger` type that is source-compatible with Apple's `os.Logger`.
For existing codebases, switching is an **import change, not a rewrite** (FR-MIG-2).

## One-line migration

Replace the import:

```swift
import LogPouch   // was: import os
```

`LogPouch.Logger` mirrors `os.Logger`:

- Same initializer: `Logger(subsystem:category:)` (and `Logger(category:)`).
- Same methods: `trace`, `debug`, `info`, `notice`, `warning`, `error`, `critical`,
  `fault`, plus `log`.

```swift
let log = Logger(subsystem: "com.example.app", category: "Checkout")
log.info("Payment authorized")
log.error("Charge failed")
```

> **Note:** in v0.1 `subsystem` is advisory and not yet routed through the core — the
> effective OSLog subsystem is the app's bundle identifier, and only `category` is
> recorded (as the log tag).

## The `privacy:` specifier drives redaction

`os.Logger`-style string interpolation with a `privacy:` specifier is supported and
maps directly onto LogPouch redaction (FR-MIG-3):

```swift
log.info("user \(email, privacy: .private) order \(orderId, privacy: .public)")
```

| `os` privacy | LogPouch behavior |
| --- | --- |
| `.public` | stored raw |
| `.private` | stored `<redacted>` |
| `.sensitive` | stored `<redacted>` (always) |

Interpolated values are also captured as structured metadata fields, so redaction
applies whether or not the regex scanner catches them.

## One-time setup

Configure LogPouch once, early (e.g. in your `App` initializer or
`application(_:didFinishLaunchingWithOptions:)`):

```swift
import LogPouch

LogPouch.configure(.releaseDefault())
```

## `NSLog` / `print`

For older codebases, prefer the branded global calls:

```swift
LogPouch.info("Request completed", tag: "Network")
LogPouch.error("Request failed", tag: "Network", error: error)
```

## Limitations

The shim covers plain strings and the `privacy:` specifier (FR-MIG-6). C-style
`OSLogMessage` format specifiers (e.g. `%{public}d`) are **not** interpreted — call
sites using them require a small per-site edit to Swift string interpolation. The
recommended surface for new code remains the branded `LogPouch` / `Logger` API
(FR-MIG-5).
