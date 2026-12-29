# SigmaOS-wdctl

wdctl(8)-compatible hardware watchdog status tool: identity/options/status/bootstatus/timeouts via WDIOC_* ioctls + /sys/dev/char backend, flags table (libsmartcols), -s/-p/-g watchdog configuration with magic-close disarm (util-linux wdctl port)

## Overview

`SigmaOS-wdctl` — wdctl(8)-compatible hardware watchdog status tool: identity/options/status/bootstatus/timeouts via WDIOC_* ioctls + /sys/dev/char backend, flags table (libsmartcols), -s/-p/-g watchdog configuration with magic-close disarm (util-linux wdctl port). It follows the fleet-wide
engineering principles: single responsibility, fail-fast errors, secure
defaults, AAA-tested code, and SigmaOS identity only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
