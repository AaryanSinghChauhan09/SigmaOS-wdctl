# SigmaOS-SigmaOS-wdctl

`wdctl(8)`-compatible hardware watchdog status tool — a faithful Rust
port of util-linux 2.41.3 `sys-utils/wdctl.c`.

## Features

- Watchdog identity, firmware version, options, status, boot status,
  timeout, timeleft and pretimeout reporting.
- Flags table via libsmartcols (FLAG/DESCRIPTION/STATUS/BOOT-STATUS/
  DEVICE columns, raw mode, no-headings, `-o` column selection).
- One-line `NAME="value"` output (`-O`), flag filtering (`-f`/`-F`),
  identity/timeout suppression (`-I`/`-T`/`-x`).
- Sysfs (`/sys/dev/char/<maj>:<min>`) and ioctl (`WDIOC_*`) backends
  with the same precedence rules as upstream.
- Watchdog configuration: `-s`/`--settimeout`, `-p`/`--setpretimeout`,
  `-g`/`--setpregovernor` (magic-close 'V' disarm semantics).

## Usage

```sh
sigmaos-wdctl [options] [<device> ...]
sigmaos-wdctl --list-free? # see --help
```

## Verification

Differential-tested against util-linux 2.41.3 `wdctl`: 130+
invocations byte-identical (stdout, stderr, exit code), covering
`/dev/null` ENOTTY paths, missing devices, getopt_long edges,
`POSIXLY_CORRECT`, `/dev/full` write errors, flag/column parsing
quirks and mutual exclusion.
