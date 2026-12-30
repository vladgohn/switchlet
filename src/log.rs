//! switchlet.log next to the program. Actions, failures and changes, no contents of messages.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::System::SystemInformation::GetLocalTime;

const LIMIT: u64 = 200_000;
static FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn open(file: PathBuf) {
    if fs::metadata(&file).is_ok_and(|m| m.len() > LIMIT) {
        let _ = fs::remove_file(&file);
    }
    let _ = FILE.set(file);
}

pub fn write(text: &str) {
    let Some(file) = FILE.get() else { return };
    let t = unsafe { GetLocalTime() };
    if let Ok(mut out) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(
            out,
            "{}-{:02}-{:02} {:02}:{:02}:{:02} {text}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
    }
}
