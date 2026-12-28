// SPDX-License-Identifier: GPL-3.0-or-later
//! `wdctl` — show hardware watchdog status.
//!
//! Faithful port of util-linux 2.41.3 `sys-utils/wdctl.c`.

#![forbid(unsafe_code)]

use sigmaos_wdctl as wd;
use std::env;
use std::os::unix::ffi::OsStrExt;
use std::process::exit;
use std::sync::OnceLock;

static ARGV0: OnceLock<String> = OnceLock::new();
static PROG: OnceLock<String> = OnceLock::new();

fn argv0_raw() -> &'static str {
    ARGV0.get().map(String::as_str).unwrap_or("wdctl")
}
fn prog() -> &'static str {
    PROG.get().map(String::as_str).unwrap_or("wdctl")
}

/// `get_default_device` — /dev/watchdog0 then /dev/watchdog.
fn default_device() -> Option<&'static str> {
    ["/dev/watchdog0", "/dev/watchdog"]
        .into_iter()
        .find(|d| std::path::Path::new(d).exists())
}

fn usage() -> ! {
    let mut out = String::new();
    out.push('\n');
    out.push_str("Usage:\n");
    out.push_str(&format!(" {} [options] [<device> ...]\n", prog()));
    out.push_str("\nShow the status of the hardware watchdog.\n\n");
    out.push_str("Options:\n");
    out.push_str(" -f, --flags <list>     print selected flags only\n");
    out.push_str(" -F, --noflags          don't print information about flags\n");
    out.push_str(" -I, --noident          don't print watchdog identity information\n");
    out.push_str(" -n, --noheadings       don't print headings for flags table\n");
    out.push_str(" -O, --oneline          print all information on one line\n");
    out.push_str(" -o, --output <list>    output columns of the flags\n");
    out.push_str(" -p, --setpretimeout <sec> set watchdog pre-timeout\n");
    out.push_str(" -g, --setpregovernor <name> set pre-timeout governor\n");
    out.push_str(" -r, --raw              use raw output format for flags table\n");
    out.push_str(" -T, --notimeouts       don't print watchdog timeouts\n");
    out.push_str(" -s, --settimeout <sec> set watchdog timeout\n");
    out.push_str(" -x, --flags-only       print only flags table (same as -I -T)\n");
    out.push('\n');
    out.push_str(" -h, --help             display this help\n");
    out.push_str(" -V, --version          display version\n\n");
    match default_device() {
        Some(d) => out.push_str(&format!("The default device is {}.\n", d)),
        None => out.push_str("No default device is available.\n"),
    }
    out.push_str("\nAvailable output columns:\n");
    for (i, (name, _, _)) in wd::COLS.iter().enumerate() {
        out.push_str(&format!(" {:>13}  {}\n", name, wd::COL_HELP[i]));
    }
    out.push_str("\nFor more details see wdctl(8).\n");
    wd::stdout_write(&out);
    if wd::flush_stdout() != 0 {
        exit(1);
    }
    exit(0);
}

fn version() -> ! {
    wd::stdout_write("wdctl from util-linux 2.41.3\n");
    if wd::flush_stdout() != 0 {
        exit(1);
    }
    exit(0);
}

/// getopt diagnostic + Try-line, exit 1.
fn gopt_err(msg: &str) -> ! {
    wd::stderr_write(&format!("{}: {}\n", argv0_raw(), msg));
    wd::stderr_write(&format!("Try '{} --help' for more information.\n", prog()));
    exit(1);
}

/// Long option table in C declaration order: (name, val, has_arg).
const LONGOPTS: &[(&str, i32, bool)] = &[
    ("flags", b'f' as i32, true),
    ("flags-only", b'x' as i32, false),
    ("help", b'h' as i32, false),
    ("noflags", b'F' as i32, false),
    ("noheadings", b'n' as i32, false),
    ("noident", b'I' as i32, false),
    ("notimeouts", b'T' as i32, false),
    ("settimeout", b's' as i32, true),
    ("setpretimeout", b'p' as i32, true),
    ("setpregovernor", b'g' as i32, true),
    ("output", b'o' as i32, true),
    ("oneline", b'O' as i32, false),
    ("raw", b'r' as i32, false),
    ("version", b'V' as i32, false),
];

fn option_to_longopt(val: i32) -> Option<&'static str> {
    LONGOPTS
        .iter()
        .find(|(_, v, _)| *v == val)
        .map(|(n, _, _)| *n)
}

/// `err_exclusive_options` — single row {'F','f'} ASCII order.
fn excl_check(val: i32, status: &mut i32) {
    const ROW: [i32; 3] = [b'F' as i32, b'f' as i32, 0];
    if ROW[0] > val {
        return;
    }
    for &op in ROW.iter() {
        if op == 0 || op > val {
            break;
        }
        if op != val {
            continue;
        }
        if *status == 0 {
            *status = val;
        } else if *status != val {
            let mut msg = format!("{}: mutually exclusive arguments:", prog());
            for &m in ROW.iter() {
                if m == 0 {
                    break;
                }
                if let Some(n) = option_to_longopt(m) {
                    msg.push_str(&format!(" --{}", n));
                }
            }
            msg.push('\n');
            wd::stderr_write(&msg);
            exit(1);
        }
        break;
    }
}

struct Parsed {
    ctl: wd::WdControl,
    columns: [i32; wd::MAX_COLUMNS],
    ncolumns: usize,
    wanted: u64,
    devices: Vec<Vec<u8>>,
    dflt: bool,
}

/// Apply one resolved option (the C switch), including excl check.
fn apply(p: &mut Parsed, val: i32, arg: Option<&[u8]>, excl_st: &mut i32) {
    excl_check(val, excl_st);
    let argstr = || String::from_utf8_lossy(arg.unwrap_or(b"")).into_owned();
    match val {
        x if x == b'f' as i32 => {
            let a = arg.unwrap_or(b"");
            match wd::string_to_bitmask(a, wd::name2bit) {
                Ok(m) => p.wanted = m,
                Err(_) => exit(1),
            }
        }
        x if x == b'F' as i32 => p.ctl.hide_flags = true,
        x if x == b'I' as i32 => p.ctl.hide_ident = true,
        x if x == b'n' as i32 => p.ctl.hide_headings = true,
        x if x == b'O' as i32 => p.ctl.show_oneline = true,
        x if x == b'o' as i32 => {
            let a = arg.unwrap_or(b"");
            let mut cols = [0i32; wd::MAX_COLUMNS];
            match wd::string_to_idarray(a, &mut cols, wd::column2id) {
                Ok(n) => {
                    p.columns = cols;
                    p.ncolumns = n;
                }
                Err(_) => exit(1),
            }
        }
        x if x == b'p' as i32 => {
            p.ctl.pretimeout =
                wd::strtos32_or_err(arg.unwrap_or(b""), "invalid pretimeout argument");
            p.ctl.set_pretimeout = true;
        }
        x if x == b'g' as i32 => p.ctl.governor = Some(argstr()),
        x if x == b'r' as i32 => p.ctl.show_raw = true,
        x if x == b'T' as i32 => p.ctl.hide_timeouts = true,
        x if x == b's' as i32 => {
            p.ctl.timeout = wd::strtos32_or_err(arg.unwrap_or(b""), "invalid timeout argument");
            p.ctl.set_timeout = true;
        }
        x if x == b'x' as i32 => {
            p.ctl.hide_ident = true;
            p.ctl.hide_timeouts = true;
        }
        x if x == b'h' as i32 => usage(),
        x if x == b'V' as i32 => version(),
        _ => unreachable!(),
    }
}

/// getopt_long("f:g:hFnITp:o:s:OrVx") emulation — permuting.
fn getopt(args: &[Vec<u8>]) -> Parsed {
    let mut p = Parsed {
        ctl: wd::WdControl::default(),
        columns: [0; wd::MAX_COLUMNS],
        ncolumns: 0,
        wanted: 0,
        devices: Vec::new(),
        dflt: false,
    };
    let mut excl_st = 0i32;
    let posix = env::var_os("POSIXLY_CORRECT").is_some();
    let mut i = 0usize;
    let mut boundary = false;
    while i < args.len() {
        let a = &args[i];
        let b = a.as_slice();
        if boundary {
            p.devices.push(b.to_vec());
            i += 1;
            continue;
        }
        if b == b"--" {
            boundary = true;
            i += 1;
            continue;
        }
        if b.len() <= 1 || b[0] != b'-' {
            if posix {
                // stop option processing; remaining are operands
                p.devices.extend_from_slice(&args[i..]);
                break;
            }
            p.devices.push(b.to_vec());
            i += 1;
            continue;
        }
        if b[1] == b'-' {
            // long option
            let body = &b[2..];
            let eq = body.iter().position(|&c| c == b'=');
            let (name, attached) = match eq {
                Some(pp) => (&body[..pp], Some(&body[pp + 1..])),
                None => (body, None),
            };
            let mut cands: Vec<&'static str> = Vec::new();
            for (lname, _, _) in LONGOPTS {
                if lname.as_bytes().starts_with(name) {
                    cands.push(*lname);
                }
            }
            let elem_str = String::from_utf8_lossy(b);
            let chosen = if cands.len() == 1 {
                cands[0]
            } else if cands.iter().any(|l| l.as_bytes() == name) {
                *cands.iter().find(|l| l.as_bytes() == name).unwrap()
            } else if cands.is_empty() {
                gopt_err(&format!("unrecognized option '{elem_str}'"));
            } else {
                let list: String = cands.iter().map(|c| format!(" '--{c}'")).collect();
                gopt_err(&format!(
                    "option '{elem_str}' is ambiguous; possibilities:{list}"
                ));
            };
            let (_, val, req) = *LONGOPTS.iter().find(|(l, _, _)| *l == chosen).unwrap();
            let arg: Option<Vec<u8>> = if let Some(v) = attached {
                Some(v.to_vec())
            } else if req {
                i += 1;
                if i >= args.len() {
                    gopt_err(&format!("option '--{chosen}' requires an argument"));
                }
                Some(args[i].clone())
            } else {
                None
            };
            if !req && attached.is_some() {
                gopt_err(&format!("option '--{chosen}' doesn't allow an argument"));
            }
            apply(&mut p, val, arg.as_deref(), &mut excl_st);
            i += 1;
            continue;
        }
        // short cluster — getopt string "f:g:hFnITp:o:s:OrVx"
        let mut j = 1usize;
        while j < b.len() {
            let c = b[j];
            let val = match c {
                b'f' | b'g' | b'p' | b'o' | b's' => Some((c as i32, true)),
                b'h' | b'F' | b'n' | b'I' | b'T' | b'O' | b'r' | b'V' | b'x' => {
                    Some((c as i32, false))
                }
                _ => None,
            };
            match val {
                None => {
                    let mut bytes = format!("{}: invalid option -- '", argv0_raw()).into_bytes();
                    bytes.push(c);
                    bytes.extend_from_slice(b"'\n");
                    use std::io::Write;
                    let _ = std::io::stderr().write_all(&bytes);
                    eprintln!("Try '{} --help' for more information.", prog());
                    exit(1);
                }
                Some((v, req)) => {
                    let argb: Option<Vec<u8>> = if req {
                        if j + 1 < b.len() {
                            Some(b[j + 1..].to_vec())
                        } else {
                            i += 1;
                            if i >= args.len() {
                                gopt_err(&format!(
                                    "option requires an argument -- '{}'",
                                    c as char
                                ));
                            }
                            Some(args[i].clone())
                        }
                    } else {
                        None
                    };
                    if req {
                        j = b.len();
                    }
                    apply(&mut p, v, argb.as_deref(), &mut excl_st);
                }
            }
            j += 1;
        }
        i += 1;
    }
    p
}

fn main() {
    let raw0 = env::args_os()
        .next()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wdctl".to_string());
    let _ = ARGV0.set(raw0);
    let base = std::path::Path::new(argv0_raw())
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wdctl".to_string());
    let _ = PROG.set(base);
    wd::set_prog(prog());
    wd::init();

    let args: Vec<Vec<u8>> = env::args_os()
        .skip(1)
        .map(|a| a.as_bytes().to_vec())
        .collect();
    let mut p = getopt(&args);

    // default columns
    if p.ncolumns == 0 {
        p.columns[0] = wd::COL_FLAG as i32;
        p.columns[1] = wd::COL_DESC as i32;
        p.columns[2] = wd::COL_STATUS as i32;
        p.columns[3] = wd::COL_BSTATUS as i32;
        p.ncolumns = 4;
    }
    let columns: Vec<usize> = p.columns[..p.ncolumns]
        .iter()
        .map(|&c| c as usize)
        .collect();

    // Device not specified, use default.
    let dflt: Option<String>;
    if p.devices.is_empty() {
        match default_device() {
            Some(d) => {
                dflt = Some(d.to_string());
                p.dflt = true;
            }
            None => wd::err(1, "No default device is available."),
        }
    } else {
        dflt = None;
    }

    let mut res = 0i32;
    let mut count = 0i32;
    let mut idx = 0usize;
    loop {
        let devpath = if let Some(d) = &dflt {
            d.clone()
        } else {
            if idx >= p.devices.len() {
                break;
            }
            let d = String::from_utf8_lossy(&p.devices[idx]).into_owned();
            idx += 1;
            d
        };
        if count > 0 {
            wd::stdout_write("\n");
        }
        count += 1;

        let mut wdev = wd::WdDevice {
            devpath,
            ..Default::default()
        };

        if p.ctl.want_set() && wd::set_watchdog(&p.ctl, &mut wdev) != 0 {
            res = 1;
        }

        if wd::read_watchdog(&mut wdev) != 0 {
            res = 1;
            if dflt.is_some() || idx >= p.devices.len() {
                break;
            }
            continue;
        }

        wd::print_device(&p.ctl, &wdev, p.wanted, &columns);
        if dflt.is_some() || idx >= p.devices.len() {
            break;
        }
    }

    if wd::flush_stdout() != 0 {
        res = 1;
    }
    exit(res);
}
