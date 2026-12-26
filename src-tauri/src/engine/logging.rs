// logging.rs - the technical log: the tool's flight recorder.
// One rotating file per day, INFO for operations, WARN for degradations,
// ERROR always. 7-day retention. For US debugging user reports - never UI.
//
// Coverage contract (the "what happened at the user's machine" promise):
//   * boot timing      - app start → ready, per-step durations
//   * panics           - the hook fires even with panic=abort (last chance)
//   * sampler health   - every streaming source logs spawn + first sample
//   * session lifecycle - start gate, timings, stop reason, sample counts
//   * slow IPC         - commands slower than their threshold (2s default)
//                        log one WARN line; fast ones stay silent
//   * rig profile      - one line at boot: RAM/disks/GPU counters/PS state
//
// Volume contract (silence is normal, records are exceptions): routine
// fast operations write NOTHING, so a tab left open all day cannot bury
// the useful lines under tens of thousands of fast ones. A per-day size
// cap backs this up; WARN/ERROR/PANIC always get through.
//
// Writer rule: normal writes serialize under LOG_LOCK (a slow-path file
// append - fast callers never do I/O inline beyond the mutex handoff),
// and a logging failure is swallowed, never propagated (fail-soft, like
// the rest of the engine). Only the panic hook is truly lock-free: it
// bypasses LOG_LOCK with a direct write because the panic may originate
// while another thread holds the mutex (see init_panic_hook).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use super::sampler;

static LOG_LOCK: Mutex<()> = Mutex::new(());

fn logs_dir() -> PathBuf {
    super::storage::app_dir().join("logs")
}

fn log_path_for_date(dir: &Path, iso: &str) -> PathBuf {
    // one file per day: laghunter-2026-08-31.log
    // never slice blindly: a malformed clock must not panic the logger itself
    let date = iso.get(0..10).unwrap_or("unknown");
    dir.join(format!("laghunter-{date}.log"))
}

fn log_path_in(dir: &Path) -> PathBuf {
    log_path_for_date(dir, &sampler::iso_now())
}

fn log_path() -> PathBuf {
    log_path_in(&logs_dir())
}

/// Backstop against any chatty future source: one day's file never
/// grows past this. Routine lines stop at the cap; WARN/ERROR/PANIC
/// always get through (a cap that eats the panic line would defeat the
/// flight recorder).
const MAX_LOG_FILE_BYTES: u64 = 5 * 1024 * 1024;

fn write_line_to(dir: &Path, level: &str, msg: &str) {
    // The stamp is taken BEFORE the lock: it reads the OS time zone, and
    // that read can spawn PowerShell when its cache expired. Holding the
    // log lock across an external process would freeze every other writer
    // for the length of that spawn. The daily file path derives from THAT
    // same stamp, so nothing under the lock reads the clock again.
    let iso = sampler::iso_now();
    let clock = iso.get(11..23).unwrap_or(&iso).to_string();
    let path = log_path_for_date(dir, &iso);
    let msg = sanitize_line(msg);
    let _guard = LOG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _ = fs::create_dir_all(dir);
    if level != "WARN" && level != "ERROR" && file_too_big(&path) {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{clock} [{level}] {msg}");
    }
}

/// True when today's file already hit the size cap. Missing/unreadable
/// reads as room left (fail-open: logging must never silence itself on
/// a metadata error).
fn file_too_big(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.len() >= MAX_LOG_FILE_BYTES)
        .unwrap_or(false)
}

fn write_line(level: &str, msg: &str) {
    write_line_to(&logs_dir(), level, msg);
}

/// One log line, one message: every control character that could end or
/// reshape the line becomes a space. The frontend owns this text, so a
/// raw newline would let it FORGE a log line (the writer appends one
/// line per message). Applied at the writer choke point (no length cap,
/// so full detail survives) and inside `flatten` (with the caller's cap).
fn sanitize_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// One log line, one message: sanitize as `sanitize_line`, then cut to
/// `max` chars. The frontend owns this text, so a raw newline would
/// let it FORGE a log line (the writer appends one line per message).
pub fn flatten(text: &str, max: usize) -> String {
    sanitize_line(text).chars().take(max).collect()
}

pub fn info(msg: &str) {
    write_line("INFO", msg);
}

pub fn warn(msg: &str) {
    write_line("WARN", msg);
}

pub fn error(msg: &str) {
    write_line("ERROR", msg);
}

// ---------------------------------------------------------------------------
// Timed operations - "how long did X take" as a one-liner
// ---------------------------------------------------------------------------

/// Log an operation's duration in the classic "op: 123ms" shape.
/// For one-shot measurements where the caller already holds the elapsed time.
pub fn perf(op: &str, elapsed_ms: u128) {
    info(&format!("{op}: {elapsed_ms}ms"));
}

/// A guard that logs its operation's total duration when dropped.
/// Usage: `let _t = logging::timed("settings load");`
/// The guard is must_use so a forgotten binding is a compile error.
#[must_use = "the timing is logged on Drop - bind it to a variable"]
pub struct TimerGuard {
    op: &'static str,
    started: Instant,
    /// warn above this threshold instead of info - slow ops stand out
    warn_above_ms: u128,
}

impl TimerGuard {
    fn new(op: &'static str, warn_above_ms: u128) -> Self {
        Self {
            op,
            started: Instant::now(),
            warn_above_ms,
        }
    }
}

fn log_op_duration_to(dir: &Path, op: &str, elapsed_ms: u128, warn_above_ms: u128) {
    if elapsed_ms >= warn_above_ms {
        write_line_to(dir, "WARN", &format!("{op}: {elapsed_ms}ms (slow)"));
    }
    // fast operations stay silent by design (see the volume contract
    // above): a 2s poll beat would otherwise write ~43k lines a day.
}

impl Drop for TimerGuard {
    fn drop(&mut self) {
        let ms = self.started.elapsed().as_millis();
        log_op_duration_to(&logs_dir(), self.op, ms, self.warn_above_ms);
    }
}

/// Start a named timer; the duration is logged when the binding drops.
/// The default warn threshold is 2s - anything slower is a freeze suspect.
pub fn timed(op: &'static str) -> TimerGuard {
    TimerGuard::new(op, 2_000)
}

/// Same as [`timed`], with a custom warn threshold in milliseconds.
pub fn timed_with(op: &'static str, warn_above_ms: u128) -> TimerGuard {
    TimerGuard::new(op, warn_above_ms)
}

// ---------------------------------------------------------------------------
// Panic hook - the last words of a dying process
// ---------------------------------------------------------------------------

/// Install the panic hook. MUST run before any thread spawns: with
/// `panic = "abort"` there are no Drop handlers and no unwinding - the hook
/// is the single chance to record WHY the app died on the user's machine.
/// Note the writer here must be lock-free: the panic may originate while
/// another thread holds the log mutex (a poisoned lock would eat the record).
pub fn init_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!(
            "PANIC: {info} | location: {}",
            info.location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".into())
        );
        // direct write, no LOG_LOCK: see the doc comment above
        let msg = sanitize_line(&msg);
        let _ = fs::create_dir_all(logs_dir());
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
        {
            let iso = sampler::iso_now();
            let clock = iso.get(11..23).unwrap_or(&iso);
            let _ = writeln!(f, "{clock} [PANIC] {msg}");
        }
    }));
}

/// Delete log files older than 7 days - called once at app start.
pub fn cleanup_old_logs() {
    cleanup_old_logs_in(&logs_dir());
}

fn cleanup_old_logs_in(dir: &Path) {
    // a planted symlink as the logs dir would redirect the sweep into
    // another folder: refuse the whole run like the cleanup roots do
    if dir_is_link(dir) {
        return;
    }
    let _ = fs::create_dir_all(dir);
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 - 7 * 86_400)
        .unwrap_or(0);
    for entry in rd.flatten() {
        // only our own log files are ever removed: anything else in the
        // folder (and any symlink entry itself) is left alone
        let path = entry.path();
        let name = entry.file_name().to_str().unwrap_or("").to_string();
        if !is_managed_log_file(&name) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() || !meta.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(age) = modified.duration_since(std::time::UNIX_EPOCH) else {
            continue;
        };
        if (age.as_secs() as i64) < cutoff {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Our own log file shape only: laghunter-*.log. Pure.
fn is_managed_log_file(name: &str) -> bool {
    name.starts_with("laghunter-")
        && name.ends_with(".log")
        && !name.contains("..")
        && !name.contains(['\\', '/'])
}

/// True when a dir is itself a link (symlink or junction): sweeping
/// "inside" it would really sweep inside its target. Pure.
fn dir_is_link(dir: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if meta.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unit tests must never touch the production logs directory: the
    /// production helpers write into `%LOCALAPPDATA%\LagHunter\logs`, and
    /// the retention cleanup deletes files there. Every test below aims
    /// the same code at a throwaway temp dir instead.
    fn temp_logs_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("laghunter-log-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn only_log_file(dir: &Path) -> PathBuf {
        let mut logs: Vec<PathBuf> = fs::read_dir(dir)
            .expect("temp logs dir must be readable")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("log"))
            .collect();
        assert_eq!(logs.len(), 1, "expected exactly one test log file");
        logs.pop().expect("test log file must exist")
    }

    #[test]
    fn log_line_format() {
        let dir = temp_logs_dir("lines");
        write_line_to(&dir, "INFO", "test message");
        write_line_to(&dir, "ERROR", "test error");
        write_line_to(&dir, "WARN", "test warn");
        let body = fs::read_to_string(only_log_file(&dir)).expect("test log must be readable");
        assert!(body.contains("[INFO] test message"));
        assert!(body.contains("[ERROR] test error"));
        assert!(body.contains("[WARN] test warn"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_path_date_comes_from_the_supplied_stamp() {
        let p = log_path_for_date(Path::new("logs"), "2026-08-31T23:59:59.000Z");
        assert_eq!(p, Path::new("logs").join("laghunter-2026-08-31.log"));
        let bad = log_path_for_date(Path::new("logs"), "bad");
        assert_eq!(bad, Path::new("logs").join("laghunter-unknown.log"));
    }

    /// One message, one line: the frontend owns this text, and a raw
    /// newline would let it FORGE a log line.
    #[test]
    fn frontend_text_cannot_forge_a_log_line() {
        let flat = flatten("first\n[ERROR] forged line\r\nsecond", 500);
        assert!(
            !flat.contains('\n') && !flat.contains('\r'),
            "control characters must not survive: {flat:?}"
        );
        assert!(flat.contains("first"));
        assert!(flat.contains("forged line"));
        // the length is capped
        let long = "x".repeat(900);
        assert_eq!(flatten(&long, 500).chars().count(), 500);
    }

    #[test]
    fn log_cleanup_keeps_only_managed_files() {
        // the retention sweep must never touch foreign files, even when
        // they are old: only laghunter-*.log entries are managed
        assert!(is_managed_log_file("laghunter-2026-10-07.log"));
        assert!(!is_managed_log_file("notes.txt"));
        assert!(!is_managed_log_file("laghunter-2026-10-07.txt"));
        assert!(!is_managed_log_file("laghunter-../evil.log"));
        assert!(!is_managed_log_file("other.log"));
        // a plain dir is no link (negative control for the predicate)
        let dir = temp_logs_dir("linkcheck");
        assert!(!dir_is_link(&dir));
        assert!(!dir_is_link(&dir.join("no-such-entry")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn timed_guard_logs_on_drop() {
        let dir = temp_logs_dir("timed");
        // fast operations stay silent (the volume contract)
        log_op_duration_to(&dir, "unit test op", 1, 2_000);
        // slow ones warn
        log_op_duration_to(&dir, "unit slow op", 2_500, 100);
        let body = fs::read_to_string(only_log_file(&dir)).expect("test log must be readable");
        assert!(!body.contains("unit test op"));
        assert!(body.contains("unit slow op: 2500ms (slow)"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn size_cap_silences_routine_but_never_warns() {
        let dir = temp_logs_dir("cap");
        // fill today's file past the cap with routine lines
        let filler = "x".repeat(1024);
        for _ in 0..(6 * 1024) {
            write_line_to(&dir, "INFO", &filler);
        }
        assert!(
            file_too_big(&only_log_file(&dir)),
            "test must actually fill past the cap"
        );
        write_line_to(&dir, "INFO", "routine after cap");
        write_line_to(&dir, "WARN", "warning after cap");
        let body = fs::read_to_string(only_log_file(&dir)).expect("test log must be readable");
        assert!(!body.contains("routine after cap"));
        assert!(body.contains("warning after cap"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn timed_guard_is_must_use() {
        // Compiling proves the guard type is usable from a binding. Forget
        // (rather than drop) so this test never writes to production logs.
        let _t = timed_with("unit custom op", 100);
        std::mem::forget(_t);
    }

    #[test]
    fn cleanup_never_panics() {
        let dir = temp_logs_dir("cleanup");
        fs::write(dir.join("laghunter-2099-01-01.log"), "recent")
            .expect("temp log must be writable");
        cleanup_old_logs_in(&dir);
        assert!(dir.join("laghunter-2099-01-01.log").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
