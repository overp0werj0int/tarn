//! Rotated crash logs and startup panic hook for offline symbolication (`P-ENG-05`).
//!
//! Writes panic reports (message, source location, forced backtrace, build metadata) into
//! `<data_dir>/logs/crash-YYYYMMDD-HHMMSS.log`, respecting `XDG_DATA_HOME` / `HOME` (or an
//! explicit `TARN_LOG_DIR`) and rotating old crash logs beyond [`MAX_CRASH_LOGS`].

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of rotated `crash-*.log` files kept on disk.
pub const MAX_CRASH_LOGS: usize = 5;

/// Upper bound on a single crash report in bytes so runaway backtraces never fill disk.
pub const MAX_CRASH_BYTES: usize = 256 * 1024;

/// Directory where crash logs are written. Evaluated dynamically so tests that override
/// `XDG_DATA_HOME`, `HOME`, or `TARN_LOG_DIR` never touch the user's real log folder.
pub fn logs_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("TARN_LOG_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    crate::store::data_dir().map(|d| d.join("logs"))
}

/// Converts UNIX epoch seconds into `(year, month, day, hour, minute, second)` in UTC
/// using Howard Hinnant's civil-from-days algorithm.
fn utc_parts(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = (rem / 3_600) as u32;
    let min = ((rem % 3_600) / 60) as u32;
    let sec = (rem % 60) as u32;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32, hour, min, sec)
}

/// Formats UNIX epoch seconds as compact UTC `YYYYMMDD-HHMMSS` for log filenames.
pub fn format_timestamp_utc(secs: u64) -> String {
    let (y, m, d, h, min, s) = utc_parts(secs);
    format!("{y:04}{m:02}{d:02}-{h:02}{min:02}{s:02}")
}

/// Formats UNIX epoch seconds as ISO-8601 UTC `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_iso_utc(secs: u64) -> String {
    let (y, m, d, h, min, s) = utc_parts(secs);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

/// Formats a structured crash report suitable for offline symbolication, capped at `max_bytes`
/// on a valid UTF-8 character boundary.
pub fn format_crash_report(
    version: &str,
    thread: &str,
    message: &str,
    location: Option<(&str, u32, u32)>,
    backtrace: &str,
    epoch_secs: u64,
    max_bytes: usize,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Tarn {version} crash report");
    let _ = writeln!(out, "Timestamp: {}", format_iso_utc(epoch_secs));
    let _ = writeln!(out, "Platform: {}/{}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(out, "Thread: {thread}");
    match location {
        Some((file, line, col)) => {
            let _ = writeln!(out, "Location: {file}:{line}:{col}");
        }
        None => {
            let _ = writeln!(out, "Location: unknown");
        }
    }
    let _ = writeln!(out, "Message: {message}");
    let _ = writeln!(out, "\nBacktrace:\n{backtrace}");

    const SUFFIX: &str = "\n[truncated]\n";
    if out.len() > max_bytes {
        let keep = max_bytes.saturating_sub(SUFFIX.len());
        let mut end = keep.min(out.len());
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        if max_bytes >= SUFFIX.len() {
            out.push_str(SUFFIX);
        }
    }
    out
}

fn is_crash_log_name(name: &str) -> bool {
    name.starts_with("crash-") && name.ends_with(".log")
}

/// Removes the oldest `crash-*.log` files in `dir` so at most `max_files` remain.
/// Leaves unrelated files in `dir` untouched and returns how many crash logs were removed.
pub fn rotate_crash_logs(dir: &Path, max_files: usize) -> std::io::Result<usize> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut logs: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_crash_log_name(n))
        .collect();
    if logs.len() <= max_files {
        return Ok(0);
    }
    logs.sort();
    let drop_count = logs.len() - max_files;
    let mut removed = 0usize;
    for name in logs.into_iter().take(drop_count) {
        if std::fs::remove_file(dir.join(name)).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Writes `report` to a unique `crash-YYYYMMDD-HHMMSS[-NNN].log` file inside `dir` and rotates
/// old crash logs so at most `max_files` remain.
pub fn write_crash_log(
    dir: &Path,
    report: &str,
    epoch_secs: u64,
    max_files: usize,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let ts = format_timestamp_utc(epoch_secs);
    let mut path = dir.join(format!("crash-{ts}.log"));
    let mut seq = 1u32;
    while path.exists() {
        path = dir.join(format!("crash-{ts}-{seq:03}.log"));
        seq += 1;
    }
    std::fs::write(&path, report.as_bytes())?;
    let _ = rotate_crash_logs(dir, max_files);
    Ok(path)
}

fn payload_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any>".to_string()
    }
}

/// Installs Tarn's startup panic hook once, chaining the default hook after persisting a
/// rotated crash report under [`logs_dir`]. Never panics on I/O errors.
pub fn install_panic_hook() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let thread = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            let message = payload_message(info);
            let loc = info.location().map(|l| (l.file(), l.line(), l.column()));
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let report = format_crash_report(
                env!("CARGO_PKG_VERSION"),
                &thread,
                &message,
                loc,
                &bt,
                now_secs,
                MAX_CRASH_BYTES,
            );
            if let Some(dir) = logs_dir()
                && let Ok(path) = write_crash_log(&dir, &report, now_secs, MAX_CRASH_LOGS)
            {
                eprintln!("tarn: crash log written to {}", path.display());
            }
            prev(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamps_format_epoch_leap_day_and_regular_dates() {
        assert_eq!(format_timestamp_utc(0), "19700101-000000");
        assert_eq!(format_iso_utc(0), "1970-01-01T00:00:00Z");
        // 2023-11-14 22:13:20 UTC
        assert_eq!(format_timestamp_utc(1_700_000_000), "20231114-221320");
        assert_eq!(format_iso_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        // 2024-02-29 12:34:56 UTC (leap day)
        assert_eq!(format_timestamp_utc(1_709_210_096), "20240229-123456");
    }

    #[test]
    fn crash_report_includes_metadata_and_truncates_on_utf8_boundary() {
        let rep = format_crash_report(
            "0.5.2",
            "main",
            "boom 💥",
            Some(("src/app.rs", 42, 7)),
            "0: tarn::main\n1: std::rt::lang_start",
            1_700_000_000,
            MAX_CRASH_BYTES,
        );
        assert!(rep.contains("Tarn 0.5.2 crash report"));
        assert!(rep.contains("Timestamp: 2023-11-14T22:13:20Z"));
        assert!(rep.contains("Thread: main"));
        assert!(rep.contains("Location: src/app.rs:42:7"));
        assert!(rep.contains("Message: boom 💥"));
        assert!(rep.contains("0: tarn::main"));

        // Truncating inside multi-byte UTF-8 must stay valid UTF-8 and fit within max_bytes.
        let huge_bt = "é".repeat(500);
        let capped = format_crash_report("0.5.2", "worker", "overflow", None, &huge_bt, 0, 200);
        assert!(capped.len() <= 200, "capped len {} > 200", capped.len());
        assert!(capped.ends_with("\n[truncated]\n"), "capped report ends with marker: {capped:?}");
    }

    #[test]
    fn crash_logs_rotate_keeping_newest_and_preserving_other_files() {
        let dir = std::env::temp_dir().join(format!("tarn-crash-rot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), "keep me").unwrap();

        let mut written = Vec::new();
        for i in 0..8u64 {
            let p = write_crash_log(&dir, &format!("crash #{i}\n"), 1_700_000_000 + i * 10, 5).unwrap();
            written.push(p);
        }

        let mut remaining: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        remaining.sort();

        assert!(remaining.contains(&"notes.txt".to_string()), "unrelated file must not be touched");
        let crash_files: Vec<&String> = remaining.iter().filter(|n| is_crash_log_name(n)).collect();
        assert_eq!(crash_files.len(), 5, "rotation caps crash logs to 5: {crash_files:?}");
        // Oldest 3 removed, newest 5 kept.
        for old in &written[..3] {
            assert!(!old.exists(), "old crash log should be rotated out: {}", old.display());
        }
        for fresh in &written[3..] {
            assert!(fresh.exists(), "recent crash log should stay: {}", fresh.display());
        }

        // Same-second collisions allocate unique zero-padded suffixes and still respect rotation.
        let p1 = write_crash_log(&dir, "dup-1", 1_700_000_500, 3).unwrap();
        let p2 = write_crash_log(&dir, "dup-2", 1_700_000_500, 3).unwrap();
        assert_ne!(p1, p2);
        assert!(p2.file_name().unwrap().to_string_lossy().ends_with("-001.log"));
        let after: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| is_crash_log_name(n))
            .collect();
        assert_eq!(after.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn logs_dir_respects_xdg_data_home() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-logs-env-{}", std::process::id()));
        let prev_xdg = std::env::var_os("XDG_DATA_HOME");
        let prev_log = std::env::var_os("TARN_LOG_DIR");
        // SAFETY: guarded by ENV lock.
        unsafe {
            std::env::remove_var("TARN_LOG_DIR");
            std::env::set_var("XDG_DATA_HOME", &dir);
        }
        let resolved = logs_dir().expect("logs_dir");
        assert_eq!(resolved, dir.join("tarn").join("logs"));
        unsafe {
            match prev_xdg {
                Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                None => std::env::remove_var("XDG_DATA_HOME"),
            }
            if let Some(v) = prev_log {
                std::env::set_var("TARN_LOG_DIR", v);
            }
        }
    }
}
