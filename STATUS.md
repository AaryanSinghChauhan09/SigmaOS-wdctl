# Status

- Implemented: full wdctl(8) port (util-linux 2.41.3 sys-utils/wdctl.c + lib/strutils.c parsers + carefulputc quoting + libsmartcols table).
- Verified: 130+ differential invocations byte-identical vs /usr/bin/wdctl (stdout+stderr+rc), incl. getopt edges, POSIXLY_CORRECT, /dev/full, flag/column tail-print quirks.
- Hardware watchdog paths (real WDIOC_* success, sysfs attribute reads) are device-gated; ENOTTY/missing-device paths fully verified on /dev/null, /tmp, nonexistent nodes.

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `implemented`
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
