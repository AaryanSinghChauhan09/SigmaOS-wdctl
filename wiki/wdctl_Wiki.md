# SigmaOS-wdctl Component Wiki

wdctl(8)-compatible hardware watchdog status tool: identity/options/status/bootstatus/timeouts via WDIOC_* ioctls + /sys/dev/char backend, flags table (libsmartcols), -s/-p/-g watchdog configuration with magic-close disarm (util-linux wdctl port)

## Overview

SigmaOS-wdctl is a SigmaOS component. **Language:** rust · **Tier:** ? · **Stability:** stable

**Provides:** `sigmaos-wdctl`

**Depends on:** (none)

**License:** GPL-3.0-or-later · **Maturity:** Implemented

**Test evidence:** cargo test

## Engineering principles

SigmaOS components follow fleet-wide rules: single responsibility,
fail-fast errors, secure defaults, SOLID/GRASP, DRY/KISS/YAGNI,
AAA + FIRST testing, SigmaOS identity only, GPL-3.0-or-later, and
`#![forbid(unsafe_code)]` outside kernel/driver modules.

## Development & verification

Run the build/test/lint gates before committing:

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `COMPONENT.toml` for the full contract and agent rules.

## Roadmap

**Next milestone:** Maintained

## See Also

- [Home](Home.md)
- [SigmaOS connector](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet registry and hub

---

*This page summarizes registry metadata; implementation details are established from the component repository's source, CI, and release evidence.*
