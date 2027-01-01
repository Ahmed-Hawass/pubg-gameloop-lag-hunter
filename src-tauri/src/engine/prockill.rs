// prockill.rs - end one user app group by PIDs (Top Processes action).
//
// Read-only system.rs stays read-only: this module owns the single write
// the Processes tab performs. Scope is deliberately narrow:
// - whole app groups (every member PID resolves, guards, and terminates
//   alone: killing one worker never ends the app)
// - same-user processes need no elevation prompt; a process owned by
//   admin/system refuses honestly with PROCESS_ACCESS_DENIED and the UI
//   explains instead of elevating silently (no new elevated id).
//
// Safety: every PID re-resolves to its live process name before any
// handle opens (a reused PID must never kill a stranger), and GameLoop +
// our own binaries are refused even if the UI passes them.

use super::error::AppError;

/// Machine keys surfaced to the UI (keys, not sentences: the locales own
/// every human word; unknown failures stay technical lines).
pub const PROCESS_NOT_FOUND: &str = "PROCESS_NOT_FOUND";
pub const PROCESS_ACCESS_DENIED: &str = "PROCESS_ACCESS_DENIED";
pub const PROCESS_KILL_FAILED: &str = "PROCESS_KILL_FAILED";
pub const PROCESS_REFUSED: &str = "PROCESS_REFUSED";

/// End a whole app group: every PID resolves, guards, and terminates
/// alone (a reused PID still kills nobody's stranger). Best-effort with
/// one honest answer: a protected member anywhere reads refused, otherwise
/// a denial anywhere reads access-denied (the group needs admin), any
/// other failure reads kill-failed, vanished members count as done (the
/// goal is them gone, however they left).
/// Bounded to the first 200 PIDs: each member pays open-handle + verify
/// re-reads, so an unbounded IPC list could stall the blocking pool
/// (bounded everything).
pub fn end_processes(pids: &[u32]) -> Result<(), AppError> {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut refused_detail: Option<String> = None;
    let mut denied_detail: Option<String> = None;
    let mut failed_detail: Option<String> = None;
    let mut attempted = false;
    for &pid in pids.iter().take(200) {
        if pid == 0 || !seen.insert(pid) {
            continue;
        }
        attempted = true;
        match end_process(pid) {
            Ok(()) => {}
            Err(e) if e.code == PROCESS_NOT_FOUND => {}
            Err(e) if e.code == PROCESS_ACCESS_DENIED => {
                denied_detail.get_or_insert_with(|| e.to_string());
            }
            Err(e) if e.code == PROCESS_REFUSED => {
                refused_detail.get_or_insert_with(|| e.to_string());
            }
            Err(e) => {
                failed_detail.get_or_insert_with(|| e.to_string());
            }
        }
    }
    if !attempted {
        return Err(AppError::new(PROCESS_REFUSED));
    }
    if let Some(detail) = refused_detail {
        return Err(AppError::with_detail(PROCESS_REFUSED, detail));
    }
    if let Some(detail) = denied_detail {
        return Err(AppError::with_detail(PROCESS_ACCESS_DENIED, detail));
    }
    if let Some(detail) = failed_detail {
        return Err(AppError::with_detail(PROCESS_KILL_FAILED, detail));
    }
    Ok(())
}

/// End one process by PID: resolve-then-guard-then-terminate. Returns Ok
/// on a confirmed exit, Err(machine key) otherwise. Every outcome is
/// logged by the caller (lib.rs logs all command failures); the audit
/// line here names name/pid/result with no user paths.
pub fn end_process(pid: u32) -> Result<(), AppError> {
    if pid == 0 {
        return Err(AppError::new(PROCESS_REFUSED));
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        return Err(AppError::with_detail(
            PROCESS_KILL_FAILED,
            "ending processes is Windows-only",
        ));
    }
    #[cfg(windows)]
    {
        end_process_windows(pid)
    }
}

/// The kill policy as a pure function of what the handle says: the name,
/// the image path, and the session the process lives in.
///
/// The session id is part of the decision: session 0 hosts services, and
/// a service running from a program folder is still a service. It used to
/// be passed as "unknown", so a service classified as an ordinary app and
/// was terminated.
fn refuse_by_identity(session: Option<u32>, name: Option<&str>, path: Option<&str>) -> bool {
    let kind_ok = path
        .map(|p| {
            // an UNKNOWN session reads as session 0 HERE: the kill path
            // fails safe toward "system" (the display path has the
            // opposite rule, and must not be changed by this one)
            super::system::classify_process(
                Some(session.unwrap_or(0)),
                Some(p),
                &super::system::windows_dir().to_string_lossy(),
            )
        })
        .unwrap_or("system")
        == "app";
    let stem = name
        .map(super::sampler::strip_exe_suffix)
        .unwrap_or_default();
    name.is_some_and(|n| {
        n.trim().is_empty()
            || super::sampler::is_gameloop_process(n)
            || super::sampler::is_self_process(n)
    }) || stem.eq_ignore_ascii_case("msedgewebview2")
        || !kind_ok
}

#[cfg(windows)]
fn end_process_windows(pid: u32) -> Result<(), AppError> {
    // Open first, ask questions after: the handle pins the process
    // object, so a PID recycled between listing and acting is harmless
    // (every check below reads the opened object itself, never a
    // re-resolved number).
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED, 0, pid);
        if handle.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                super::logging::info(&format!("end process denied: pid={pid}"));
                return Err(AppError::with_detail(
                    PROCESS_ACCESS_DENIED,
                    format!("open denied: pid={pid} os={err}"),
                ));
            }
            return Err(AppError::with_detail(
                PROCESS_NOT_FOUND,
                format!("open failed: pid={pid} os={err}"),
            ));
        }
        // identity AND kind from the handle itself: GameLoop, ourselves,
        // non-app kinds, and the shared runtime refuse here no matter
        // what the UI passed (the UI gate is convenience, this is policy).
        let (name, path) = handle_name_and_path(handle);
        let session = super::system::process_session_id(pid);
        if refuse_by_identity(session, name.as_deref(), path.as_deref()) {
            let detail = format!(
                "protected process refused: {} pid={pid}",
                name.as_deref().unwrap_or("?")
            );
            super::logging::warn(&format!("end process refused ({detail})"));
            CloseHandle(handle);
            return Err(AppError::with_detail(PROCESS_REFUSED, detail));
        }
        let ok = TerminateProcess(handle, 1);
        CloseHandle(handle);
        if ok == 0 {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                super::logging::info(&format!("end process denied: pid={pid}"));
                return Err(AppError::with_detail(
                    PROCESS_ACCESS_DENIED,
                    format!("terminate denied: pid={pid} os={err}"),
                ));
            }
            super::logging::warn(&format!("end process failed: pid={pid} os={err}"));
            return Err(AppError::with_detail(
                PROCESS_KILL_FAILED,
                format!("terminate failed: pid={pid} os={err}"),
            ));
        }
        let wanted = name.unwrap_or_default();
        // verify by re-read: the PID must be gone (or recycled under
        // another name, which also ends this attempt). A lingering
        // same-name PID is a real failure, never ok. Observing only:
        // identity was already pinned by the handle above.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            match process_status_of(pid) {
                ProcStatus::Gone => {
                    super::logging::info(&format!("end process ok: {wanted} pid={pid}"));
                    return Ok(());
                }
                ProcStatus::Alive(Some(now)) => {
                    if !now.eq_ignore_ascii_case(&wanted) {
                        super::logging::info(&format!(
                            "end process ok (pid recycled): {wanted} pid={pid}"
                        ));
                        return Ok(());
                    }
                    if std::time::Instant::now() >= deadline {
                        let detail = format!("still alive after termination: {wanted} pid={pid}");
                        super::logging::warn(&format!("end process {detail}"));
                        return Err(AppError::with_detail(PROCESS_KILL_FAILED, detail));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                ProcStatus::Alive(None) | ProcStatus::Unknown => {
                    // no usable identity (snapshot failed): never
                    // claim success without positive evidence that the
                    // pid disappeared; keep waiting, then report failure
                    if std::time::Instant::now() >= deadline {
                        let detail =
                            format!("exit unverified after termination: {wanted} pid={pid}");
                        super::logging::warn(&format!("end process {detail}"));
                        return Err(AppError::with_detail(PROCESS_KILL_FAILED, detail));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        }
    }
}

/// File name + full path of an opened process object (never by PID:
/// the handle is the identity here).
#[cfg(windows)]
fn handle_name_and_path(handle: *mut core::ffi::c_void) -> (Option<String>, Option<String>) {
    unsafe {
        let mut size = 1024u32;
        let mut buf = vec![0u16; size as usize];
        if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) == 0 {
            return (None, None);
        }
        let Ok(path) = String::from_utf16(&buf[..size as usize]) else {
            return (None, None);
        };
        let name = path.rsplit(['\\', '/']).next().map(str::to_string);
        (name, Some(path))
    }
}

/// Live status of a PID: a Toolhelp snapshot read (no spawn, no
/// PowerShell: an instant action must not pay a process spawn), or a
/// direct open probe when the snapshot itself fails. `Unknown` means
/// no evidence either way and callers must not treat it as gone.
#[cfg(windows)]
enum ProcStatus {
    Gone,
    Alive(Option<String>),
    Unknown,
}

#[cfg(windows)]
fn process_status_of(pid: u32) -> ProcStatus {
    match snapshot_entries_checked() {
        Some(entries) => match entries.into_iter().find(|e| e.pid == pid) {
            Some(e) => ProcStatus::Alive(Some(e.name)),
            None => ProcStatus::Gone,
        },
        None => match pid_alive_probe(pid) {
            Some(true) => ProcStatus::Alive(None),
            Some(false) => ProcStatus::Gone,
            None => ProcStatus::Unknown,
        },
    }
}

/// Direct existence check via OpenProcess: no snapshot involved.
/// NULL + ACCESS_DENIED = process exists but we may not query it;
/// NULL + INVALID_PARAMETER = no such pid; anything else = unknown.
#[cfg(windows)]
fn pid_alive_probe(pid: u32) -> Option<bool> {
    const ERROR_INVALID_PARAMETER: u32 = 87;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED, 0, pid);
        if !h.is_null() {
            CloseHandle(h);
            return Some(true);
        }
        match GetLastError() {
            ERROR_ACCESS_DENIED => Some(true),
            ERROR_INVALID_PARAMETER => Some(false),
            _ => None,
        }
    }
}

#[cfg(windows)]
const PROCESS_TERMINATE: u32 = 0x0001;
#[cfg(windows)]
const PROCESS_QUERY_LIMITED: u32 = 0x1000;
#[cfg(windows)]
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
#[cfg(windows)]
const ERROR_ACCESS_DENIED: u32 = 5;

/// One Toolhelp pass: every live process with its parent and stem.
/// The single native enumeration other readers share (top processes use
/// it directly; guards use the views below). No spawn, ever.
pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

#[cfg(windows)]
pub fn snapshot_entries() -> Vec<ProcEntry> {
    snapshot_entries_checked().unwrap_or_default()
}

/// The fallible core of `snapshot_entries`: `None` when the snapshot
/// itself could not be taken (so callers can tell "empty world" from
/// "no data"), `Some` with every live process otherwise.
#[cfg(windows)]
fn snapshot_entries_checked() -> Option<Vec<ProcEntry>> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dw_size: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..std::mem::zeroed()
        };
        if Process32FirstW(snap, &mut entry) == 0 {
            CloseHandle(snap);
            return None;
        }
        loop {
            let len = entry
                .sz_exe_file
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.sz_exe_file.len());
            out.push(ProcEntry {
                pid: entry.th32_process_id,
                ppid: entry.th32_parent_process_id,
                name: String::from_utf16_lossy(&entry.sz_exe_file[..len]),
            });
            if Process32NextW(snap, &mut entry) == 0 {
                break;
            }
        }
        CloseHandle(snap);
    }
    Some(out)
}

#[cfg(not(windows))]
pub fn snapshot_entries() -> Vec<ProcEntry> {
    Vec::new()
}

#[cfg(windows)]
#[repr(C)]
struct PROCESSENTRY32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired: u32, inherit: i32, pid: u32) -> *mut core::ffi::c_void;
    fn TerminateProcess(handle: *mut core::ffi::c_void, code: u32) -> i32;
    fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
    fn GetLastError() -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut core::ffi::c_void;
    fn Process32FirstW(snap: *mut core::ffi::c_void, entry: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(snap: *mut core::ffi::c_void, entry: *mut PROCESSENTRY32W) -> i32;
    fn QueryFullProcessImageNameW(
        handle: *mut core::ffi::c_void,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_keys_are_exact_for_the_locale_table() {
        assert_eq!(PROCESS_NOT_FOUND, "PROCESS_NOT_FOUND");
        assert_eq!(PROCESS_ACCESS_DENIED, "PROCESS_ACCESS_DENIED");
        assert_eq!(PROCESS_KILL_FAILED, "PROCESS_KILL_FAILED");
        assert_eq!(PROCESS_REFUSED, "PROCESS_REFUSED");
    }

    #[test]
    fn zero_pid_refuses_without_touching_the_os() {
        assert_eq!(end_process(0).unwrap_err().code, PROCESS_REFUSED);
    }

    /// A process in session 0 is a SERVICE, whatever folder it runs from.
    /// It used to classify as an ordinary app (the session was passed as
    /// "unknown") and was terminated.
    #[test]
    fn a_service_is_never_a_close_suggestion() {
        let app_path = r"C:\Program Files\Some Vendor\service.exe";
        // the same path in the user's own session is an ordinary app
        assert!(
            !refuse_by_identity(Some(1), Some("service.exe"), Some(app_path)),
            "a program in the user's session is an ordinary app"
        );
        // the same path in session 0 is a service: never killed
        assert!(
            refuse_by_identity(Some(0), Some("service.exe"), Some(app_path)),
            "a session-0 process must be refused whatever its folder"
        );
        // an unknown session stays conservative
        assert!(
            refuse_by_identity(None, Some("service.exe"), Some(app_path)),
            "an unknown session reads as system, never as a target"
        );
    }

    /// GameLoop and our own binary stay protected whatever the session.
    #[test]
    fn protected_names_stay_protected() {
        assert!(refuse_by_identity(
            Some(1),
            Some("aow_exe.exe"),
            Some(r"C:\Program Files\GameLoop\aow_exe.exe")
        ));
        assert!(refuse_by_identity(
            Some(1),
            Some("pubg-gameloop-lag-hunter.exe"),
            Some(r"C:\Tools\pubg-gameloop-lag-hunter.exe")
        ));
        assert!(refuse_by_identity(
            Some(1),
            Some("msedgewebview2.exe"),
            Some(r"C:\Program Files\Microsoft\Edge\msedgewebview2.exe")
        ));
        assert!(refuse_by_identity(
            Some(1),
            Some("MSEDGEWEBVIEW2.EXE"),
            Some(r"C:\Program Files\Microsoft\Edge\MSEDGEWEBVIEW2.EXE")
        ));
    }

    #[cfg(windows)]
    #[test]
    fn own_pid_refuses_through_the_handle_path() {
        // the test runner itself: openable, but our own binary is never
        // a target (exercises the handle-first guard with zero risk)
        let err = end_process(std::process::id()).unwrap_err();
        assert_eq!(err.code, PROCESS_REFUSED);
        assert!(err
            .detail
            .as_deref()
            .is_some_and(|d| d.contains("protected")));
    }

    #[test]
    fn group_kill_refuses_empty_and_zero_only_lists() {
        assert_eq!(end_processes(&[]).unwrap_err().code, PROCESS_REFUSED);
        assert_eq!(end_processes(&[0, 0]).unwrap_err().code, PROCESS_REFUSED);
    }

    #[cfg(windows)]
    #[test]
    fn group_kill_preserves_refused_key_for_a_protected_member() {
        // the test runner itself is protected: the group result must stay
        // PROCESS_REFUSED instead of collapsing into PROCESS_KILL_FAILED
        // and keep the member's technical detail for logs
        let err = end_processes(&[std::process::id()]).unwrap_err();
        assert_eq!(err.code, PROCESS_REFUSED);
    }
}
