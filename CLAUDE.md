# LogPouch — Working Agreement

LogPouch is a mobile logging & diagnostics SDK: a shared **Rust core**
(`logpouch-core`) with native **Kotlin (Android)** and **Swift (iOS)** wrappers
over a UniFFI layer. See [`docs/PRD.md`](docs/PRD.md) and
[`docs/TECHNICAL_DESIGN.md`](docs/TECHNICAL_DESIGN.md).

## Development approach: Test-Driven Development (TDD)

Develop every feature and bugfix using TDD. No implementation code is written
before a failing test that specifies it.

**The cycle (Red → Green → Refactor):**
1. **Red** — write the smallest test that captures the next behavior. Run it; watch
   it fail for the expected reason.
2. **Green** — write the minimum code to make it pass. Nothing more.
3. **Refactor** — clean up with tests green.

**Rules:**
- Tests come first. If you catch yourself writing implementation before a test,
  stop and write the test.
- One behavior per test; name tests by the behavior they assert.
- Keep the suite green — never commit on red.
- The Rust `core` crate has no FFI/platform deps, so it is fully unit-testable on
  the host (`cargo test`). Exercise it there before touching the wrappers.
- Use **golden-file tests** for the stable contracts: JSONL output, bundle
  `manifest.json`, redaction output, rotation naming (see TECHNICAL_DESIGN §9).
- Cover the failure paths explicitly (disk full, corrupt journal/CRC, queue
  overflow, rename failure) — robustness is a product requirement (FR-THR-3).
- Android: JUnit unit tests + instrumentation tests. iOS: XCTest.

When in doubt, write the test that would have caught the bug.


## Commit Style

When asked to commit, follow this format:

- `feat:` — new functionality
- `fix:` — bug fixes
- `refactor:` — restructuring without behavior change
- `test:` — test-only changes
- `chore:` — build/config changes

Message should be sentence case, concise, describing the *what*. No parenthetical scope. One commit
per logical chunk of work, not per tiny step.

Don't add `Co-Authored-By` lines to commit messages.