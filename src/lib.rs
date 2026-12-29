// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-wdctl engine — a faithful port of util-linux 2.41.3
//! `sys-utils/wdctl.c` plus the `lib/strutils.c` list parsers and
//! `lib/carefulputc.h` quoting it uses.
//!
//! `unsafe` is used for watchdog ioctls, libsmartcols FFI and libc
//! stdio — no safe-std equivalent exists.

#![allow(missing_docs)]

use std::ffi::{CStr, CString};
use std::sync::OnceLock;

// ------------------------------------------------------------------
// diagnostics (err/warn family over libc stdio)
// ------------------------------------------------------------------

static PROG: OnceLock<String> = OnceLock::new();

/// Set the program name used in diagnostics.
pub fn set_prog(p: &str) {
    let _ = PROG.set(p.to_string());
}

/// `errno` value + string.
pub fn errno_now() -> i32 {
    // SAFETY: thread-local errno.
    unsafe { *libc::__errno_location() }
}

/// `strerror(errno)`.
pub fn errno_str(e: i32) -> String {
    if e == 0 {
        return "Success".to_string();
    }
    // SAFETY: strerror is thread-safe enough for diagnostics here.
    unsafe {
        let p = libc::strerror(e);
        if p.is_null() {
            return format!("Unknown error {}", e);
        }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// Write bytes to stderr without panicking.
pub fn stderr_write_bytes(b: &[u8]) {
    use std::io::Write;
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(b);
    let _ = e.flush();
}

/// Write a string to stderr (no newline added).
pub fn stderr_write(s: &str) {
    stderr_write_bytes(s.as_bytes());
}

extern "C" {
    /// The real glibc `stdout` global.
    static stdout: *mut libc::FILE;
}

/// Write bytes to the real glibc `stdout` FILE.
pub fn stdout_write_bytes(b: &[u8]) {
    if b.is_empty() {
        return;
    }
    // SAFETY: stdout is a valid FILE*; fwrite on a plain buffer.
    unsafe {
        libc::fwrite(b.as_ptr() as *const libc::c_void, 1, b.len(), stdout);
    }
}

/// Write a string to stdout.
pub fn stdout_write(s: &str) {
    stdout_write_bytes(s.as_bytes());
}

/// `warnx` — "prog: msg\n".
pub fn warnx(msg: &str) {
    stderr_write(&format!(
        "{}: {}\n",
        PROG.get().map(String::as_str).unwrap_or("wdctl"),
        msg
    ));
}

/// `warn` — "prog: msg: strerror(errno)\n".
pub fn warn(msg: &str) {
    let e = errno_now();
    warn_errno(msg, e);
}

/// warn with explicit errno.
pub fn warn_errno(msg: &str, e: i32) {
    stderr_write(&format!(
        "{}: {}: {}\n",
        PROG.get().map(String::as_str).unwrap_or("wdctl"),
        msg,
        errno_str(e)
    ));
}

/// `err` — warn + exit(code).
pub fn err(code: i32, msg: &str) -> ! {
    warn(msg);
    std::process::exit(code);
}

/// `errx` — warnx + exit(code).
pub fn errx(code: i32, msg: &str) -> ! {
    warnx(msg);
    std::process::exit(code);
}

/// `err` with explicit errno — warn_errno + exit(code).
pub fn err_errno(code: i32, msg: &str, e: i32) -> ! {
    warn_errno(msg, e);
    std::process::exit(code);
}

/// `strtos32_or_err` — strtoll + trailing check + i32 range.
/// Errors: errx for parse, err_errno(ERANGE) for overflow.
pub fn strtos32_or_err(s: &[u8], errmesg: &str) -> i32 {
    let shown = String::from_utf8_lossy(s);
    let m = format!("{}: '{}'", errmesg, shown);
    let c = match CString::new(s) {
        Ok(c) => c,
        Err(_) => errx(1, &m),
    };
    let mut end: *mut libc::c_char = std::ptr::null_mut();
    // SAFETY: thread-local errno.
    unsafe { *libc::__errno_location() = 0 };
    // SAFETY: strtoll on NUL-terminated input.
    let v = unsafe { libc::strtoll(c.as_ptr(), &mut end, 10) };
    let e = errno_now();
    if e != 0 {
        err_errno(1, &m, e);
    }
    unsafe {
        if std::ptr::eq(end, c.as_ptr()) || *end != 0 {
            errx(1, &m);
        }
    }
    if v < i32::MIN as i64 || v > i32::MAX as i64 {
        err_errno(1, &m, libc::ERANGE);
    }
    v as i32
}

/// Flush stdout; on error print "write error" like close_stream.
pub fn flush_stdout() -> i32 {
    // SAFETY: ferror/fflush on the real stdout FILE.
    unsafe {
        libc::fflush(stdout);
        if libc::ferror(stdout) != 0 {
            let e = errno_now();
            if e != 0 {
                warn_errno("write error", e);
            } else {
                warnx("write error");
            }
            return 1;
        }
        0
    }
}

/// Apply locale from environment.
pub fn init() {
    // SAFETY: setlocale.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
    }
}

// ------------------------------------------------------------------
// strutils: string_to_idarray / string_to_bitmask
// ------------------------------------------------------------------

/// Parse a comma list into `ary`; each token passed to `name2id`
/// as (bytes-from-token-start-to-end-of-list, token_len) so the
/// callee's `%s` diagnostics see the same tail C sees.  Mirrors
/// `string_to_idarray`.  Returns Ok(count) or Err(-1/-2).
pub fn string_to_idarray<F>(list: &[u8], ary: &mut [i32], name2id: F) -> Result<usize, i32>
where
    F: Fn(&[u8], usize) -> Option<i32>,
{
    if list.is_empty() || ary.is_empty() {
        return Err(-1);
    }
    let arysz = ary.len();
    let mut n = 0usize;
    let mut begin: Option<usize> = None;
    let mut p = 0usize;
    while p < list.len() {
        if n >= arysz {
            return Err(-2);
        }
        if begin.is_none() {
            begin = Some(p);
        }
        let mut end: Option<usize> = None;
        if list[p] == b',' {
            end = Some(p);
        }
        if p + 1 >= list.len() {
            end = Some(p + 1);
        }
        let (b, e) = match (begin, end) {
            (Some(b), Some(e)) => (b, e),
            _ => {
                p += 1;
                continue;
            }
        };
        if e <= b {
            return Err(-1);
        }
        match name2id(&list[b..], e - b) {
            Some(id) => {
                ary[n] = id;
                n += 1;
            }
            None => return Err(-1),
        }
        begin = None;
        if e >= list.len() {
            break;
        }
        p += 1;
    }
    Ok(n)
}

/// `string_to_bitmask` — comma list through `name2flag` (warns inside).
/// Returns 0 or negative error.
pub fn string_to_bitmask<F>(list: &[u8], name2flag: F) -> Result<u64, i32>
where
    F: Fn(&[u8], usize) -> i64,
{
    // C checks only !list/!name2flag/!mask — an empty string parses
    // to an empty mask (loop body never runs) and returns 0.
    let mut mask: u64 = 0;
    let mut begin: Option<usize> = None;
    let mut p = 0usize;
    while p < list.len() {
        let mut end: Option<usize> = None;
        if begin.is_none() {
            begin = Some(p);
        }
        if list[p] == b',' {
            end = Some(p);
        }
        if p + 1 >= list.len() {
            end = Some(p + 1);
        }
        let (b, e) = match (begin, end) {
            (Some(b), Some(e)) => (b, e),
            _ => {
                p += 1;
                continue;
            }
        };
        if e <= b {
            return Err(-1);
        }
        let flag = name2flag(&list[b..], e - b);
        if flag < 0 {
            return Err(flag as i32);
        }
        mask |= flag as u64;
        begin = None;
        if e >= list.len() {
            break;
        }
        p += 1;
    }
    Ok(mask)
}

// ------------------------------------------------------------------
// watchdog constants (linux/watchdog.h)
// ------------------------------------------------------------------

const WATCHDOG_IOCTL_BASE: u32 = b'W' as u32;

const fn ior(t: u32, nr: u32, size: u32) -> libc::c_ulong {
    ((2u64 << 30) | ((t as u64) << 8) | nr as u64 | ((size as u64) << 16)) as libc::c_ulong
}
const fn iowr(t: u32, nr: u32, size: u32) -> libc::c_ulong {
    ((3u64 << 30) | ((t as u64) << 8) | nr as u64 | ((size as u64) << 16)) as libc::c_ulong
}

pub const WDIOC_GETSUPPORT: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 0, 40);
pub const WDIOC_GETSTATUS: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 1, 4);
pub const WDIOC_GETBOOTSTATUS: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 2, 4);
pub const WDIOC_SETTIMEOUT: libc::c_ulong = iowr(WATCHDOG_IOCTL_BASE, 6, 4);
pub const WDIOC_GETTIMEOUT: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 7, 4);
pub const WDIOC_SETPRETIMEOUT: libc::c_ulong = iowr(WATCHDOG_IOCTL_BASE, 8, 4);
pub const WDIOC_GETPRETIMEOUT: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 9, 4);
pub const WDIOC_GETTIMELEFT: libc::c_ulong = ior(WATCHDOG_IOCTL_BASE, 10, 4);

// WDIOF_* option bits (linux/watchdog.h)
pub const WDIOF_CARDRESET: u32 = 1 << 0;
pub const WDIOF_OVERHEAT: u32 = 1 << 1;
pub const WDIOF_FANFAULT: u32 = 1 << 2;
pub const WDIOF_EXTERN1: u32 = 1 << 3;
pub const WDIOF_EXTERN2: u32 = 1 << 4;
pub const WDIOF_POWERUNDER: u32 = 1 << 5;
pub const WDIOF_CARDRESET2: u32 = 1 << 6;
pub const WDIOF_POWEROVER: u32 = 0x0040;
pub const WDIOF_SETTIMEOUT: u32 = 0x0080;
pub const WDIOF_MAGICCLOSE: u32 = 0x0100;
pub const WDIOF_PRETIMEOUT: u32 = 0x0200;
pub const WDIOF_ALARMONLY: u32 = 0x0400;
pub const WDIOF_KEEPALIVEPING: u32 = 0x8000;

pub struct WdFlag {
    pub flag: u32,
    pub name: &'static str,
    pub description: &'static str,
}

pub const WDFLAGS: &[WdFlag] = &[
    WdFlag {
        flag: WDIOF_CARDRESET,
        name: "CARDRESET",
        description: "Card previously reset the CPU",
    },
    WdFlag {
        flag: WDIOF_EXTERN1,
        name: "EXTERN1",
        description: "External relay 1",
    },
    WdFlag {
        flag: WDIOF_EXTERN2,
        name: "EXTERN2",
        description: "External relay 2",
    },
    WdFlag {
        flag: WDIOF_FANFAULT,
        name: "FANFAULT",
        description: "Fan failed",
    },
    WdFlag {
        flag: WDIOF_KEEPALIVEPING,
        name: "KEEPALIVEPING",
        description: "Keep alive ping reply",
    },
    WdFlag {
        flag: WDIOF_MAGICCLOSE,
        name: "MAGICCLOSE",
        description: "Supports magic close char",
    },
    WdFlag {
        flag: WDIOF_OVERHEAT,
        name: "OVERHEAT",
        description: "Reset due to CPU overheat",
    },
    WdFlag {
        flag: WDIOF_POWEROVER,
        name: "POWEROVER",
        description: "Power over voltage",
    },
    WdFlag {
        flag: WDIOF_POWERUNDER,
        name: "POWERUNDER",
        description: "Power bad/power fault",
    },
    WdFlag {
        flag: WDIOF_PRETIMEOUT,
        name: "PRETIMEOUT",
        description: "Pretimeout (in seconds)",
    },
    WdFlag {
        flag: WDIOF_SETTIMEOUT,
        name: "SETTIMEOUT",
        description: "Set timeout (in seconds)",
    },
    WdFlag {
        flag: WDIOF_ALARMONLY,
        name: "ALARMONLY",
        description: "Not trigger reboot",
    },
];

// columns
pub const COL_FLAG: usize = 0;
pub const COL_DESC: usize = 1;
pub const COL_STATUS: usize = 2;
pub const COL_BSTATUS: usize = 3;
pub const COL_DEVICE: usize = 4;
pub const MAX_COLUMNS: usize = 10;

pub const COLS: &[(&str, f64, i32)] = &[
    ("FLAG", 14.0, 0),
    ("DESCRIPTION", 0.1, 1), // SCOLS_FL_TRUNC
    ("STATUS", 1.0, 4),      // SCOLS_FL_RIGHT
    ("BOOT-STATUS", 1.0, 4),
    ("DEVICE", 0.1, 0),
];
pub const COL_HELP: &[&str] = &[
    "flag name",
    "flag description",
    "flag status",
    "flag boot status",
    "watchdog device name",
];

/// `name2bit` — `tail` runs from the token start to the end of the
/// -f argument; `token_len` bounds the comparison.  C's warnx %s
/// prints the whole tail.
pub fn name2bit(tail: &[u8], token_len: usize) -> i64 {
    let name = &tail[..token_len.min(tail.len())];
    for f in WDFLAGS {
        let cn = f.name.as_bytes();
        if name.len() == cn.len() && name.eq_ignore_ascii_case(cn) {
            return f.flag as i64;
        }
    }
    warnx(&format!("unknown flag: {}", String::from_utf8_lossy(tail)));
    -1
}

/// `column2id` — same tail/token_len contract as `name2bit`.
pub fn column2id(tail: &[u8], token_len: usize) -> Option<i32> {
    let name = &tail[..token_len.min(tail.len())];
    for (i, (n, _, _)) in COLS.iter().enumerate() {
        let cn = n.as_bytes();
        if name.len() == cn.len() && name.eq_ignore_ascii_case(cn) {
            return Some(i as i32);
        }
    }
    warnx(&format!(
        "unknown column: {}",
        String::from_utf8_lossy(tail)
    ));
    None
}

// ------------------------------------------------------------------
// sysfs helpers (lib/path.c equivalents)
// ------------------------------------------------------------------

/// `/sys/dev/char/<maj>:<min>` for a device node's st_rdev.
pub fn sysfs_dir(devpath: &str) -> Option<String> {
    let md = std::fs::metadata(devpath).ok()?;
    use std::os::unix::fs::MetadataExt;
    let rdev = md.rdev();
    let (maj, min) = (gnu_dev_major(rdev), gnu_dev_minor(rdev));
    let dir = format!("/sys/dev/char/{}:{}", maj, min);
    // ul_path_get_dirfd: directory must exist
    if !std::path::Path::new(&dir).is_dir() {
        return None;
    }
    // ul_path_access(F_OK, "identity")
    if std::fs::metadata(format!("{}/identity", dir)).is_err() {
        return None;
    }
    Some(dir)
}

fn gnu_dev_major(dev: u64) -> u32 {
    (((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff)) as u32
}
fn gnu_dev_minor(dev: u64) -> u32 {
    ((dev & 0xff) | ((dev >> 12) & !0xff)) as u32
}

fn read_file(path: &str, max: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; max];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(buf)
}

/// `ul_path_read_buffer` for identity (up to 32 bytes, may lack NUL).
pub fn sysfs_read_identity(dir: &str) -> Option<[u8; 32]> {
    let b = read_file(&format!("{}/identity", dir), 32)?;
    let mut out = [0u8; 32];
    out[..b.len().min(32)].copy_from_slice(&b[..b.len().min(32)]);
    Some(out)
}

/// `ul_path_read_u32`/`read_s32` — decimal parse of file contents.
pub fn sysfs_read_int(dir: &str, name: &str) -> Option<i64> {
    let b = read_file(&format!("{}/{}", dir, name), 64)?;
    let s = String::from_utf8_lossy(&b);
    s.trim().parse::<i64>().ok()
}

/// `ul_path_scanf("%x")` — hex parse.
pub fn sysfs_read_hex(dir: &str, name: &str) -> Option<u32> {
    let b = read_file(&format!("{}/{}", dir, name), 64)?;
    let s = String::from_utf8_lossy(&b);
    u32::from_str_radix(s.trim(), 16).ok()
}

/// `ul_path_read_string` — trimmed contents.
pub fn sysfs_read_string(dir: &str, name: &str) -> Option<String> {
    let b = read_file(&format!("{}/{}", dir, name), 4096)?;
    let s = String::from_utf8_lossy(&b);
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// `ul_path_write_string` — write governor name.
pub fn sysfs_write_string(dir: &str, name: &str, val: &str) -> Result<(), i32> {
    match std::fs::write(format!("{}/{}", dir, name), val) {
        Ok(()) => Ok(()),
        Err(e) => Err(e.raw_os_error().unwrap_or(1)),
    }
}

/// `pretimeout_available_governors` — non-empty trimmed lines.
pub fn sysfs_read_governors(dir: &str) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(format!("{}/pretimeout_available_governors", dir))
    else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

// ------------------------------------------------------------------
// watchdog_info + device state
// ------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WatchdogInfo {
    pub options: u32,
    pub firmware_version: u32,
    pub identity: [u8; 32],
}

#[derive(Default)]
pub struct WdDevice {
    pub devpath: String,
    pub sysfs: Option<String>,
    pub no_sysfs: bool,
    pub governor: Option<String>,
    pub available_governors: Vec<String>,
    pub timeout: i32,
    pub timeleft: i32,
    pub pretimeout: i32,
    pub status: u32,
    pub bstatus: u32,
    pub nowayout: i32,
    pub ident: WatchdogInfo,
    pub has_identity: bool,
    pub has_fw_version: bool,
    pub has_options: bool,
    pub has_status: bool,
    pub has_bootstatus: bool,
    pub has_timeout: bool,
    pub has_timeleft: bool,
    pub has_pretimeout: bool,
    pub has_nowayout: bool,
}

#[derive(Default)]
pub struct WdControl {
    pub timeout: i32,
    pub pretimeout: i32,
    pub governor: Option<String>,
    pub set_timeout: bool,
    pub set_pretimeout: bool,
    pub show_oneline: bool,
    pub show_raw: bool,
    pub hide_headings: bool,
    pub hide_flags: bool,
    pub hide_ident: bool,
    pub hide_timeouts: bool,
}

impl WdControl {
    pub fn want_set(&self) -> bool {
        self.set_timeout || self.set_pretimeout || self.governor.is_some()
    }
}

// ------------------------------------------------------------------
// ioctl wrappers
// ------------------------------------------------------------------

fn wdt_ioctl(fd: i32, req: libc::c_ulong, arg: *mut libc::c_void) -> bool {
    // SAFETY: ioctl on watchdog fd.
    unsafe { libc::ioctl(fd, req, arg) == 0 }
}

/// Open dev O_WRONLY|O_CLOEXEC; returns -errno on failure.
fn open_wdt(devpath: &str) -> Result<i32, i32> {
    let c = CString::new(devpath).unwrap_or_default();
    // SAFETY: open(2).
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
    if fd < 0 {
        Err(errno_now())
    } else {
        Ok(fd)
    }
}

/// Saved signal mask for `signals_guard`.
pub struct SigGuard {
    old: libc::sigset_t,
}

/// `sigemptyset+sigfillset+sigprocmask(SIG_BLOCK)` saving old mask.
pub fn signals_block() -> SigGuard {
    // SAFETY: sigset manipulation.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut set);
        let mut old: libc::sigset_t = std::mem::zeroed();
        libc::sigprocmask(libc::SIG_BLOCK, &set, &mut old);
        SigGuard { old }
    }
}

impl Drop for SigGuard {
    fn drop(&mut self) {
        // SAFETY: restore saved mask.
        unsafe {
            libc::sigprocmask(libc::SIG_SETMASK, &self.old, std::ptr::null_mut());
        }
    }
}

/// Write the magic close 'V' with EINTR retry (never fails hard).
fn disarm_wdt(fd: i32, devpath: &str) {
    loop {
        // SAFETY: write(2).
        let r = unsafe { libc::write(fd, b"V".as_ptr() as *const libc::c_void, 1) };
        if r >= 0 {
            break;
        }
        if errno_now() != libc::EINTR {
            warn_errno(
                &format!("{}: failed to disarm watchdog", devpath),
                errno_now(),
            );
            break;
        }
    }
}

fn close_wdt(fd: i32) {
    // SAFETY: close(2).
    if unsafe { libc::close(fd) } != 0 {
        warn("write failed");
    }
}

// ------------------------------------------------------------------
// set_watchdog / read_watchdog_from_device / read_watchdog_from_sysfs
// ------------------------------------------------------------------

/// `get_sysfs` — cached per-device sysfs dir or None (sets no_sysfs).
pub fn get_sysfs(wd: &mut WdDevice) -> Option<String> {
    if wd.no_sysfs {
        return None;
    }
    if let Some(d) = &wd.sysfs {
        return Some(d.clone());
    }
    match sysfs_dir(&wd.devpath) {
        Some(d) => {
            wd.sysfs = Some(d.clone());
            Some(d)
        }
        None => {
            wd.no_sysfs = true;
            None
        }
    }
}

/// `set_watchdog` — returns accumulated errno-style rc (0 = ok).
pub fn set_watchdog(ctl: &WdControl, wd: &mut WdDevice) -> i32 {
    let mut rc = 0i32;
    if ctl.set_timeout || ctl.set_pretimeout {
        let _guard = signals_block();
        match open_wdt(&wd.devpath) {
            Err(e) => {
                if e == libc::EBUSY {
                    warnx(&format!(
                        "{}: watchdog already in use, terminating.",
                        wd.devpath
                    ));
                }
                warn_errno(&format!("cannot open {}", wd.devpath), e);
                return -1;
            }
            Ok(fd) => {
                disarm_wdt(fd, &wd.devpath);
                if ctl.set_timeout {
                    let mut t = ctl.timeout;
                    if !wdt_ioctl(fd, WDIOC_SETTIMEOUT, &mut t as *mut _ as *mut libc::c_void) {
                        let e = errno_now();
                        rc += e;
                        warn_errno(&format!("cannot set timeout for {}", wd.devpath), e);
                    } else {
                        stdout_write(&format!(
                            "Timeout has been set to {} second{}\n",
                            ctl.timeout,
                            if ctl.timeout == 1 { "" } else { "s" }
                        ));
                    }
                }
                if ctl.set_pretimeout {
                    let mut pt = ctl.pretimeout;
                    if !wdt_ioctl(
                        fd,
                        WDIOC_SETPRETIMEOUT,
                        &mut pt as *mut _ as *mut libc::c_void,
                    ) {
                        let e = errno_now();
                        rc += e;
                        warn_errno(&format!("cannot set pretimeout for {}", wd.devpath), e);
                    } else {
                        stdout_write(&format!(
                            "Pre-timeout has been set to {} second{}\n",
                            ctl.pretimeout,
                            if ctl.pretimeout == 1 { "" } else { "s" }
                        ));
                    }
                }
                close_wdt(fd);
            }
        }
    }
    // sysfs_only: governor
    if let Some(gov) = &ctl.governor {
        let xrc = match get_sysfs(wd) {
            None => errno_now(),
            Some(dir) => match sysfs_write_string(&dir, "pretimeout_governor", gov) {
                Ok(()) => 0,
                Err(e) => e,
            },
        };
        if xrc != 0 {
            warn_errno("cannot set pre-timeout governor", xrc);
        }
        rc += xrc;
    }
    rc
}

/// `read_watchdog_from_device` — returns 0 on success (even when the
/// GETSUPPORT ioctl fails), negative errno on open failure.
pub fn read_watchdog_from_device(wd: &mut WdDevice) -> i32 {
    let _guard = signals_block();
    let fd = match open_wdt(&wd.devpath) {
        Err(e) => return -e,
        Ok(fd) => fd,
    };
    if !wdt_ioctl(
        fd,
        WDIOC_GETSUPPORT,
        &mut wd.ident as *mut _ as *mut libc::c_void,
    ) {
        warn_errno(
            &format!("{}: failed to get information about watchdog", wd.devpath),
            errno_now(),
        );
    } else {
        let mut st: u32 = 0;
        let mut bst: u32 = 0;
        let _ = wdt_ioctl(fd, WDIOC_GETSTATUS, &mut st as *mut _ as *mut libc::c_void);
        wd.status = st;
        let _ = wdt_ioctl(
            fd,
            WDIOC_GETBOOTSTATUS,
            &mut bst as *mut _ as *mut libc::c_void,
        );
        wd.bstatus = bst;
        wd.ident.options |= wd.status;
        wd.ident.options |= wd.bstatus;
        let mut t: i32 = 0;
        if wdt_ioctl(fd, WDIOC_GETTIMEOUT, &mut t as *mut _ as *mut libc::c_void) {
            wd.timeout = t;
            wd.has_timeout = true;
        }
        let mut pt: i32 = 0;
        if wdt_ioctl(
            fd,
            WDIOC_GETPRETIMEOUT,
            &mut pt as *mut _ as *mut libc::c_void,
        ) {
            wd.pretimeout = pt;
            wd.has_pretimeout = true;
        }
        let mut tl: i32 = 0;
        if wdt_ioctl(
            fd,
            WDIOC_GETTIMELEFT,
            &mut tl as *mut _ as *mut libc::c_void,
        ) {
            wd.timeleft = tl;
            wd.has_timeleft = true;
        }
    }
    disarm_wdt(fd, &wd.devpath);
    close_wdt(fd);
    0
}

/// `read_watchdog_from_sysfs` — 0 success, 1 no sysfs.
pub fn read_watchdog_from_sysfs(wd: &mut WdDevice) -> i32 {
    let Some(dir) = get_sysfs(wd) else {
        return 1;
    };
    if let Some(id) = sysfs_read_identity(&dir) {
        wd.ident.identity = id;
        wd.has_identity = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "fw_version") {
        wd.ident.firmware_version = v as u32;
        wd.has_fw_version = true;
    }
    if let Some(v) = sysfs_read_hex(&dir, "options") {
        wd.ident.options = v;
        wd.has_options = true;
    }
    if let Some(v) = sysfs_read_hex(&dir, "status") {
        wd.status = v;
        wd.has_status = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "bootstatus") {
        wd.bstatus = v as u32;
        wd.has_bootstatus = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "nowayout") {
        wd.nowayout = v as i32;
        wd.has_nowayout = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "timeout") {
        wd.timeout = v as i32;
        wd.has_timeout = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "pretimeout") {
        wd.pretimeout = v as i32;
        wd.has_pretimeout = true;
    }
    if let Some(v) = sysfs_read_int(&dir, "timeleft") {
        wd.timeleft = v as i32;
        wd.has_timeleft = true;
    }
    0
}

/// `read_governors`.
pub fn read_governors(wd: &mut WdDevice) {
    let Some(dir) = get_sysfs(wd) else {
        return;
    };
    wd.available_governors = sysfs_read_governors(&dir);
    wd.governor = sysfs_read_string(&dir, "pretimeout_governor");
}

/// `should_read_from_device`.
fn should_read_from_device(wd: &WdDevice) -> bool {
    if wd.no_sysfs {
        return true;
    }
    if !wd.has_nowayout {
        return false;
    }
    if wd.nowayout != 0 {
        return false;
    }
    !(wd.has_identity
        && wd.has_fw_version
        && wd.has_options
        && wd.has_status
        && wd.has_bootstatus
        && wd.has_timeout
        && wd.has_timeleft)
}

/// `read_watchdog` — 0 ok, -1 failure (warns inside).
pub fn read_watchdog(wd: &mut WdDevice) -> i32 {
    let mut rc = read_watchdog_from_sysfs(wd);
    if rc != 0 && should_read_from_device(wd) {
        rc = if read_watchdog_from_device(wd) == 0 {
            0
        } else {
            -1
        };
    }
    if rc != 0 {
        warn_errno(
            &format!("cannot read information about {}", wd.devpath),
            errno_now(),
        );
        return -1;
    }
    read_governors(wd);
    0
}

// ------------------------------------------------------------------
// output
// ------------------------------------------------------------------

fn cstr32(buf: &[u8; 32]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

/// `fputs_quoted` — "..." with \xNN escapes.
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for &b in s.as_bytes() {
        if b == b'"' || b == b'\\' || b == b'`' || b == b'$' || b < 0x20 || b == 0x7f {
            out.push_str(&format!("\\x{:02x}", b));
        } else {
            out.push(b as char);
        }
    }
    out.push('"');
    out
}

fn plural(n: i32) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// `show_timeouts`.
pub fn show_timeouts(wd: &WdDevice) {
    let mut out = String::new();
    if wd.has_timeout {
        out.push_str(&format!(
            "{:<14} {:2} second{}\n",
            "Timeout:",
            wd.timeout,
            plural(wd.timeout)
        ));
    }
    if wd.has_timeleft {
        out.push_str(&format!(
            "{:<14} {:2} second{}\n",
            "Timeleft:",
            wd.timeleft,
            plural(wd.timeleft)
        ));
    }
    if wd.has_pretimeout {
        out.push_str(&format!(
            "{:<14} {:2} second{}\n",
            "Pre-timeout:",
            wd.pretimeout,
            plural(wd.pretimeout)
        ));
    }
    stdout_write(&out);
}

/// `show_governors`.
pub fn show_governors(wd: &WdDevice) {
    let mut out = String::new();
    if let Some(g) = &wd.governor {
        out.push_str(&format!("{:<14} {}\n", "Pre-timeout governor:", g));
    }
    if !wd.available_governors.is_empty() {
        out.push_str(&format!(
            "{:<14} {}\n",
            "Available pre-timeout governors:",
            wd.available_governors.join(" ")
        ));
    }
    stdout_write(&out);
}

/// `print_oneline`.
pub fn print_oneline(ctl: &WdControl, wd: &WdDevice, wanted: u64) {
    let mut out = format!("{}:", wd.devpath);
    if !ctl.hide_ident {
        out.push_str(&format!(" VERSION=\"{:x}\"", wd.ident.firmware_version));
        out.push_str(&format!(
            " IDENTITY={}",
            quoted(&cstr32(&wd.ident.identity))
        ));
    }
    if !ctl.hide_timeouts {
        if wd.has_timeout {
            out.push_str(&format!(" TIMEOUT=\"{}\"", wd.timeout));
        }
        if wd.has_pretimeout {
            out.push_str(&format!(" PRETIMEOUT=\"{}\"", wd.pretimeout));
        }
        if wd.has_timeleft {
            out.push_str(&format!(" TIMELEFT=\"{}\"", wd.timeleft));
        }
    }
    if !ctl.hide_flags {
        for f in WDFLAGS {
            if (wanted != 0 && wanted & f.flag as u64 == 0) || wd.ident.options & f.flag == 0 {
                continue;
            }
            out.push_str(&format!(
                " {}=\"{}\"",
                f.name,
                if wd.status & f.flag != 0 { "1" } else { "0" }
            ));
            out.push_str(&format!(
                " {}_BOOT=\"{}\"",
                f.name,
                if wd.bstatus & f.flag != 0 { "1" } else { "0" }
            ));
        }
    }
    out.push('\n');
    stdout_write(&out);
}

// ------------------------------------------------------------------
// libsmartcols FFI
// ------------------------------------------------------------------

#[allow(non_camel_case_types)]
type ScTable = libc::c_void;
#[allow(non_camel_case_types)]
type ScLine = libc::c_void;
#[allow(non_camel_case_types)]
type ScColumn = libc::c_void;

struct ScFn {
    new_table: unsafe extern "C" fn() -> *mut ScTable,
    unref_table: unsafe extern "C" fn(*mut ScTable),
    enable_raw: unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int,
    enable_noheadings: unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int,
    new_column:
        unsafe extern "C" fn(*mut ScTable, *const libc::c_char, f64, libc::c_int) -> *mut ScColumn,
    new_line: unsafe extern "C" fn(*mut ScTable, *mut ScLine) -> *mut ScLine,
    set_data: unsafe extern "C" fn(*mut ScLine, usize, *const libc::c_char) -> libc::c_int,
    print_table: unsafe extern "C" fn(*mut ScTable) -> libc::c_int,
    init_debug: unsafe extern "C" fn(libc::c_int),
}

fn scols() -> Option<&'static ScFn> {
    static FNS: OnceLock<Option<ScFn>> = OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let lib = CString::new("libsmartcols.so.1").unwrap();
        let h = libc::dlopen(lib.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if h.is_null() {
            return None;
        }
        macro_rules! sym {
            ($n:literal, $t:ty) => {{
                let p = libc::dlsym(h, concat!($n, "\0").as_ptr() as *const libc::c_char);
                if p.is_null() {
                    return None;
                }
                std::mem::transmute::<*mut libc::c_void, $t>(p)
            }};
        }
        Some(ScFn {
            new_table: sym!("scols_new_table", unsafe extern "C" fn() -> *mut ScTable),
            unref_table: sym!("scols_unref_table", unsafe extern "C" fn(*mut ScTable)),
            enable_raw: sym!(
                "scols_table_enable_raw",
                unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int
            ),
            enable_noheadings: sym!(
                "scols_table_enable_noheadings",
                unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int
            ),
            new_column: sym!(
                "scols_table_new_column",
                unsafe extern "C" fn(
                    *mut ScTable,
                    *const libc::c_char,
                    f64,
                    libc::c_int,
                ) -> *mut ScColumn
            ),
            new_line: sym!(
                "scols_table_new_line",
                unsafe extern "C" fn(*mut ScTable, *mut ScLine) -> *mut ScLine
            ),
            set_data: sym!(
                "scols_line_set_data",
                unsafe extern "C" fn(*mut ScLine, usize, *const libc::c_char) -> libc::c_int
            ),
            print_table: sym!(
                "scols_print_table",
                unsafe extern "C" fn(*mut ScTable) -> libc::c_int
            ),
            init_debug: sym!("scols_init_debug", unsafe extern "C" fn(libc::c_int)),
        })
    })
    .as_ref()
}

/// `add_flag_line`.
fn add_flag_line(f: &ScFn, table: *mut ScTable, wd: &WdDevice, fl: &WdFlag, columns: &[usize]) {
    // SAFETY: scols calls mirror the C sequence.
    unsafe {
        let line = (f.new_line)(table, std::ptr::null_mut());
        if line.is_null() {
            warn("failed to allocate output line");
            return;
        }
        for (i, &col_id) in columns.iter().enumerate() {
            let s: Option<String> = match col_id {
                COL_FLAG => Some(fl.name.to_string()),
                COL_DESC => Some(fl.description.to_string()),
                COL_STATUS => Some(if wd.status & fl.flag != 0 { "1" } else { "0" }.to_string()),
                COL_BSTATUS => Some(if wd.bstatus & fl.flag != 0 { "1" } else { "0" }.to_string()),
                COL_DEVICE => Some(wd.devpath.clone()),
                _ => None,
            };
            if let Some(st) = s {
                let c = CString::new(st).unwrap_or_default();
                if (f.set_data)(line, i, c.as_ptr()) != 0 {
                    warn("failed to add output data");
                    break;
                }
            }
        }
    }
}

/// `show_flags` — 0 ok, -1 table failure.
pub fn show_flags(ctl: &WdControl, wd: &WdDevice, wanted: u64, columns: &[usize]) -> i32 {
    if wd.ident.options == 0 {
        return 0;
    }
    let Some(f) = scols() else {
        warn("failed to allocate output table");
        return -1;
    };
    // SAFETY: scols calls mirror the C sequence.
    unsafe {
        (f.init_debug)(0);
        let table = (f.new_table)();
        if table.is_null() {
            warn("failed to allocate output table");
            return -1;
        }
        (f.enable_raw)(table, ctl.show_raw as libc::c_int);
        (f.enable_noheadings)(table, ctl.hide_headings as libc::c_int);
        for (i, &col_id) in columns.iter().enumerate() {
            let (name, whint, flags) = COLS[col_id];
            let cname = CString::new(name).unwrap();
            if (f.new_column)(table, cname.as_ptr(), whint, flags).is_null() {
                warnx("failed to allocate output column");
                (f.unref_table)(table);
                return -1;
            }
            let _ = i;
        }
        let mut flags = wd.ident.options;
        for fl in WDFLAGS {
            if wanted != 0 && wanted & fl.flag as u64 == 0 {
                // ignore
            } else if flags & fl.flag != 0 {
                add_flag_line(f, table, wd, fl, columns);
            }
            flags &= !fl.flag;
        }
        if flags != 0 {
            warnx(&format!("{}: unknown flags 0x{:x}\n", wd.devpath, flags));
        }
        (f.print_table)(table);
        (f.unref_table)(table);
    }
    0
}

/// `print_device`.
pub fn print_device(ctl: &WdControl, wd: &WdDevice, wanted: u64, columns: &[usize]) {
    if ctl.show_oneline {
        print_oneline(ctl, wd, wanted);
        return;
    }
    let mut out = String::new();
    if !ctl.hide_ident {
        out.push_str(&format!("{:<15}{}\n", "Device:", wd.devpath));
        out.push_str(&format!(
            "{:<15}{} [{} {:x}]\n",
            "Identity:",
            cstr32(&wd.ident.identity),
            "version",
            wd.ident.firmware_version
        ));
    }
    stdout_write(&out);
    if !ctl.hide_timeouts {
        show_timeouts(wd);
    }
    show_governors(wd);
    if !ctl.hide_flags {
        let _ = show_flags(ctl, wd, wanted, columns);
    }
}

/// Test helper: default watchdog device probe.
pub fn default_device_for_test() -> Option<&'static str> {
    ["/dev/watchdog0", "/dev/watchdog"]
        .iter()
        .find(|d| std::path::Path::new(d).exists())
        .copied()
}
