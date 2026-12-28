// SPDX-License-Identifier: GPL-3.0-or-later
use sigmaos_wdctl as wd;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-wdctl"))
}

#[test]
fn no_default_device() {
    // No /dev/watchdog* on this system -> error.
    let out = bin().output().unwrap();
    if wd::default_device_for_test().is_none() {
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("No default device is available."));
    }
}

#[test]
fn dev_null_enotty() {
    let out = bin().arg("/dev/null").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Device:        /dev/null\nIdentity:       [version 0]\n"
    );
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("failed to get information about watchdog: Inappropriate ioctl for device"));
}

#[test]
fn oneline_dev_null() {
    let out = bin().args(["-O", "/dev/null"]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "/dev/null: VERSION=\"0\" IDENTITY=\"\"\n"
    );
}

#[test]
fn missing_device() {
    let out = bin().arg("nonexistent-wdctl-test").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("cannot read information about nonexistent-wdctl-test"));
}

#[test]
fn set_timeout_enotty() {
    let out = bin().args(["-s", "30", "/dev/null"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let e = String::from_utf8_lossy(&out.stderr);
    assert!(e.contains("cannot set timeout for /dev/null"), "{}", e);
    assert!(
        e.contains("failed to get information about watchdog"),
        "{}",
        e
    );
}

#[test]
fn governor_no_sysfs() {
    let out = bin().args(["-g", "foo", "/dev/null"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot set pre-timeout governor"));
}

#[test]
fn exclusive_f_f() {
    let out = bin()
        .args(["-f", "CARDRESET", "-F", "/dev/null"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "sigmaos-wdctl: mutually exclusive arguments: --noflags --flags\n"
    );
}

#[test]
fn unknown_flag_and_column() {
    let out = bin().args(["-f", "BOGUS", "/dev/null"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown flag: BOGUS"));
    let out = bin().args(["-o", "BOGUS", "/dev/null"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown column: BOGUS"));
}

#[test]
fn invalid_timeout() {
    let out = bin().args(["-s", "x", "/dev/null"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid timeout argument: 'x'"));
    let out = bin()
        .args(["-s", "99999999999999999999", "/dev/null"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("Numerical result out of range"));
}

#[test]
fn flags_mask_all_known() {
    let out = bin()
        .args(["-f", "CARDRESET,EXTERN1,EXTERN2,FANFAULT,KEEPALIVEPING,MAGICCLOSE,OVERHEAT,POWEROVER,POWERUNDER,PRETIMEOUT,SETTIMEOUT,ALARMONLY", "/dev/null"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn help_and_version() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Available output columns:"));
    let out = bin().arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "wdctl from util-linux 2.41.3\n"
    );
}

#[test]
fn name2bit_case_and_tail() {
    assert_eq!(wd::name2bit(b"CARDRESET", 9), wd::WDIOF_CARDRESET as i64);
    assert_eq!(wd::name2bit(b"cardreset", 9), wd::WDIOF_CARDRESET as i64);
    assert_eq!(wd::name2bit(b"BOGUS,TAIL", 5), -1);
    assert_eq!(wd::column2id(b"FLAG,STATUS", 4), Some(wd::COL_FLAG as i32));
    assert_eq!(
        wd::column2id(b"boot-status", 11),
        Some(wd::COL_BSTATUS as i32)
    );
    assert_eq!(wd::column2id(b"NOPE,X", 4), None);
}

#[test]
fn string_to_bitmask_empty_ok() {
    // empty -f arg parses to empty mask (C returns 0)
    let r = wd::string_to_bitmask(b"", |_, _| panic!("callback must not run"));
    assert_eq!(r, Ok(0));
}

#[test]
fn string_to_idarray_tail_semantics() {
    let mut cols = [0i32; wd::MAX_COLUMNS];
    let r = wd::string_to_idarray(b"FLAG,STATUS", &mut cols, |tail, tlen| {
        // tail runs to end of list; token_len bounds compare
        assert!(tail.len() >= tlen);
        wd::column2id(tail, tlen)
    });
    assert_eq!(r, Ok(2));
    assert_eq!(cols[0], wd::COL_FLAG as i32);
    assert_eq!(cols[1], wd::COL_STATUS as i32);
}
