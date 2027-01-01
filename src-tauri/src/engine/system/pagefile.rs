// pagefile.rs - Virtual Memory editor data and live health: registry flag and
// entries, fixed-drive discovery, free space and RAM reads, and the pure
// size recommendation. Read-only; writes live in tweaks.rs.

use super::super::error::AppError;
use super::{boot_uptime_ms, restart_pending_visible};

pub(super) fn pagefile_ok(mode: &str, mb: u64) -> bool {
    match mode {
        // Windows manages it - fine
        "auto" => true,
        // a fixed file below 8GB is the classic stutter cause we diagnosed
        "manual" => mb >= 8192,
        _ => false,
    }
}

/// One fixed drive's page file state, the way the Virtual Memory dialog
/// shows it: system-managed, custom sizes, none, or an entry in a shape
/// this app never writes (shown honestly as unknown, never guessed into
/// another mode). The backend ships these machine keys; the UI translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PagefileMode {
    System,
    Custom,
    Off,
    Unknown,
}

/// One row of the drive list: letter, free space, and current mode.
/// Sizes ride along only for custom; free None means that drive's bound
/// is unreadable (a custom write there refuses blind).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PagefileDriveState {
    pub drive: String,
    pub free_mb: Option<u64>,
    pub mode: PagefileMode,
    pub min_mb: Option<u32>,
    pub max_mb: Option<u32>,
}

/// Everything the Virtual Memory-style editor needs in one read:
/// the global automatic flag plus one state per fixed drive, and whether
/// a page file write is still waiting for a reboot (self-clearing: the
/// uptime clock zeroes on reboot, no writes involved).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PagefileSettings {
    pub automatic: bool,
    pub drives: Vec<PagefileDriveState>,
    pub pending: bool,
    /// installed RAM in MB (None = unreadable): feeds the "N GB
    /// installed" strip and the recommendation below, never a gate
    pub ram_total_mb: Option<u64>,
    /// recommended custom sizes for the installed RAM (None when RAM is
    /// unreadable): a starting point next to the inputs, not a gate -
    /// the 8 GB warn floor still guards the write
    pub recommended_min_mb: Option<u32>,
    pub recommended_max_mb: Option<u32>,
}

/// The raw desired state Windows stores: the AutomaticManagedPagefile
/// flag plus the PagingFiles multi-string. HKLM reads need no elevation.
/// None = unreadable: the editor refuses rather than mirrors a guess.
struct PagefileRaw {
    automatic: bool,
    entries: Vec<String>,
}

fn read_pagefile_raw() -> Option<PagefileRaw> {
    // health stays silent on unreadable (it polls): the editor path
    // below logs the stage instead, so one of the two always explains.
    let (automatic, entries) = read_pagefile_flag_and_entries().ok()?;
    Some(PagefileRaw { automatic, entries })
}

/// Health verdict from the SAME registry flag+entries the editor reads
/// (single source): the old WMI flag disagreed transiently across
/// reboots and reported running sizes instead of configured ones.
/// Returns (mode, configured MB): automatic flag = auto; explicit
/// custom sizes summed for the 8GB floor; system-managed entries read
/// as auto (Windows chose the sizes); unparseable entries read as
/// manual with unknown sizes (a broken config warns, never ok).
/// None = unreadable (the caller keeps its own fallback, never a guess).
pub(super) fn pagefile_health_from_registry() -> Option<(String, u64)> {
    let raw = read_pagefile_raw()?;
    if raw.automatic {
        return Some(("auto".into(), 0));
    }
    let drives = fixed_drives();
    if drives.is_empty() {
        return None;
    }
    let parsed: Vec<(PagefileMode, Option<u32>)> = drives
        .iter()
        .map(|d| {
            let (mode, _, max) = parse_drive_mode(&raw.entries, d);
            (mode, max)
        })
        .collect();
    Some(pagefile_health_from_parts(&parsed))
}

/// Pure verdict over one parsed mode per fixed drive (testable without
/// touching the registry): explicit custom sizes summed for the 8GB
/// floor; system-managed entries read as auto (Windows chose the sizes);
/// unparseable entries read as manual with unknown sizes (a broken
/// config warns, never ok); no entries at all reads off.
pub(super) fn pagefile_health_from_parts(parsed: &[(PagefileMode, Option<u32>)]) -> (String, u64) {
    let mut custom_mb: u64 = 0;
    let mut any_entries = false;
    let mut any_broken = false;
    for (mode, max) in parsed {
        match mode {
            PagefileMode::Custom => {
                custom_mb += max.unwrap_or(0) as u64;
                any_entries = true;
            }
            PagefileMode::System => {
                any_entries = true;
            }
            PagefileMode::Unknown => {
                any_broken = true;
            }
            PagefileMode::Off => {}
        }
    }
    if custom_mb > 0 {
        ("manual".into(), custom_mb)
    } else if any_broken {
        ("manual".into(), 0)
    } else if any_entries {
        ("auto".into(), 0)
    } else {
        ("off".into(), 0)
    }
}

/// Pending-reboot marker for the health card: the same settings-store
/// marker the editor shows (single source; self-clears on reboot).
pub(crate) fn pagefile_pending() -> bool {
    super::super::settings::load()
        .pending_restart
        .as_ref()
        .is_some_and(|p| {
            p.tweak == super::super::tweaks::PAGEFILE_SETTINGS_ID
                && restart_pending_visible(p.at_uptime_ms, boot_uptime_ms())
        })
}

/// Which registry step refused the pagefile read (for the diagnostic
/// log only: the UI still sees one PF_READ_FAILED, but the log names
/// the stage so a failure on a user machine is diagnosable post-hoc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PagefileReadStage {
    RegistryOpen,
    FlagValue,
    Entries,
}

/// The flag plus the raw entries for the write side's verifier (tweaks):
/// same read, no second opinion about where the state lives.
pub(crate) fn read_pagefile_flag_and_entries() -> Result<(bool, Vec<String>), PagefileReadStage> {
    use PagefileReadStage::*;
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let mem = hklm
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management")
        .map_err(|_| RegistryOpen)?;
    // A missing flag is not corruption: Windows itself defaults to
    // automatic management when the value is absent (the dialog shows
    // checked), so the read follows the OS instead of refusing. Any
    // other read error still refuses - an unreadable flag is not an
    // answer. Logged at info (a legitimate state), never warn.
    let auto: bool = match mem.get_value::<u32, _>("AutomaticManagedPagefile") {
        Ok(v) => v == 1,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            super::super::logging::info(
                "pagefile flag missing, assuming automatic (Windows default)",
            );
            true
        }
        Err(_) => return Err(FlagValue),
    };
    let entries: Vec<String> = match mem.get_value("PagingFiles") {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Err(Entries),
    };
    Ok((auto, entries))
}

/// Pure half of the per-drive read: first entry addressed to this drive
/// wins (bare or 0 0 = system-managed, min/max = custom, anything else =
/// unknown); a bare legacy `?:\pagefile.sys` marker with no drive of its
/// own reads as system-managed; no entry at all = off. Other drives'
/// entries are never interpreted here, only preserved on write.
/// Strict like Windows on one point: an empty line ENDS the list (that is
/// what "" means in a REG_MULTI_SZ), it is never skipped - a poisoned
/// list reads as off, which is exactly what Windows activates.
pub(crate) fn parse_drive_mode(
    raw: &[String],
    drive: &str,
) -> (PagefileMode, Option<u32>, Option<u32>) {
    let prefix = format!("{drive}\\").to_uppercase();
    let mut marker = false;
    for entry in raw {
        if entry.trim().is_empty() {
            return (PagefileMode::Off, None, None);
        }
        let mut parts = entry.split_whitespace();
        let path = parts.next().unwrap_or("");
        if path == r"?:\pagefile.sys" && parts.next().is_none() {
            marker = true;
            continue;
        }
        if !path.to_uppercase().starts_with(&prefix) {
            continue;
        }
        let rest: Vec<&str> = parts.collect();
        match rest.as_slice() {
            [] => return (PagefileMode::System, None, None),
            [a, b] => match (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                (Ok(0), Ok(0)) => return (PagefileMode::System, None, None),
                (Ok(mn), Ok(mx)) => return (PagefileMode::Custom, Some(mn), Some(mx)),
                _ => return (PagefileMode::Unknown, None, None),
            },
            _ => return (PagefileMode::Unknown, None, None),
        }
    }
    if marker {
        return (PagefileMode::System, None, None);
    }
    (PagefileMode::Off, None, None)
}

/// Fixed local drives only (the dialog never offers removable, optical,
/// or network volumes): GetLogicalDrives bitmask filtered by
/// GetDriveTypeW == DRIVE_FIXED. Read-only, no spawn.
#[cfg(windows)]
pub fn fixed_drives() -> Vec<String> {
    use std::os::windows::ffi::OsStrExt;
    let mut drives = Vec::new();
    // SAFETY: no preconditions.
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = std::ffi::OsStr::new(&root)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: pointer to a live nul-terminated buffer.
        if unsafe { GetDriveTypeW(wide.as_ptr()) } == DRIVE_FIXED {
            drives.push(format!("{letter}:"));
        }
    }
    drives
}

#[cfg(not(windows))]
pub fn fixed_drives() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
const DRIVE_FIXED: u32 = 3;

/// The editor's single read: global flag plus one live state per fixed
/// drive. Unreadable registry or zero fixed drives refuses with a machine
/// key (the UI translates); per-drive free space may still be None, which
/// only gates custom writes on that drive.
pub fn pagefile_settings() -> Result<PagefileSettings, AppError> {
    let raw = match read_pagefile_flag_and_entries() {
        Ok((automatic, entries)) => PagefileRaw { automatic, entries },
        // diagnostic detail only (the UI keeps one PF_READ_FAILED): without
        // the stage, a failure on a user machine is indistinguishable noise.
        Err(stage) => {
            super::super::logging::warn(&format!("pagefile read failed at {stage:?}"));
            return Err(AppError::with_detail(
                "PF_READ_FAILED",
                format!("registry read failed at {stage:?}"),
            ));
        }
    };
    let drives = fixed_drives();
    if drives.is_empty() {
        super::super::logging::warn("pagefile read: no fixed drives listed");
        return Err(AppError::with_detail(
            "PF_READ_FAILED",
            "no fixed drives listed",
        ));
    }
    let states = drives
        .iter()
        .map(|drive| {
            let (mode, min_mb, max_mb) = parse_drive_mode(&raw.entries, drive);
            PagefileDriveState {
                drive: drive.clone(),
                free_mb: drive_free_mb_for(drive),
                mode,
                min_mb,
                max_mb,
            }
        })
        .collect();
    let pending = pagefile_pending();
    let ram_mb = ram_total_mb();
    let (rec_min, rec_max) = ram_mb.and_then(recommended_pagefile_mb).unzip();
    Ok(PagefileSettings {
        automatic: raw.automatic,
        drives: states,
        pending,
        ram_total_mb: ram_mb,
        recommended_min_mb: rec_min,
        recommended_max_mb: rec_max,
    })
}

/// Free megabytes on one drive (GetDiskFreeSpaceExW, read-only,
/// no spawn): the dialog's own upper bound ("Space available" is the
/// TOTAL free number, quota-independent: Raymond Chen's documented
/// gotcha is that the caller-available figure subtracts quotas, so we
/// read the third out-param like the dialog does). None = unreadable (a
/// custom write on that drive refuses blind). A malformed drive id reads
/// unreadable, never as another drive's space.
#[cfg(windows)]
pub fn drive_free_mb_for(drive: &str) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let drive = drive.to_uppercase();
    let letter = drive.as_bytes().first()?;
    if drive.len() != 2 || !letter.is_ascii_alphabetic() || !drive.ends_with(':') {
        return None;
    }
    let path: Vec<u16> = std::ffi::OsStr::new(&format!("{drive}\\"))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut total_free: u64 = 0;
    // SAFETY: pointer to a stack u64, written once on success.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut total_free,
        )
    };
    if ok == 0 {
        return None;
    }
    Some(total_free / 1_048_576)
}

#[cfg(not(windows))]
pub fn drive_free_mb_for(_drive: &str) -> Option<u64> {
    None
}

/// Installed RAM in MB (GlobalMemoryStatusExW, read-only, no spawn):
/// feeds the recommendation below. None = unreadable, never zero
/// masquerading as a 0 MB machine.
#[cfg(windows)]
pub fn ram_total_mb() -> Option<u64> {
    // SAFETY: dwLength set, stack struct, written once on success.
    unsafe {
        let mut mem = MemoryStatusEx {
            dw_length: 64,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if GlobalMemoryStatusExW(&mut mem) == 0 {
            return None;
        }
        if mem.ull_total_phys == 0 {
            return None;
        }
        Some(mem.ull_total_phys / 1_048_576)
    }
}

#[cfg(not(windows))]
pub fn ram_total_mb() -> Option<u64> {
    None
}

/// Recommended custom page file sizes for installed RAM: half of RAM
/// initial, one-and-a-half maximum (32 GB installs read 16,384–49,152).
/// Pure starting point for the inputs, never a gate. None on unknown
/// RAM instead of recommending for a machine that reported nothing.
pub fn recommended_pagefile_mb(ram_mb: u64) -> Option<(u32, u32)> {
    if ram_mb == 0 {
        return None;
    }
    let min = ram_mb / 2;
    let max = ram_mb.saturating_mul(3) / 2;
    Some((
        min.min(u32::MAX as u64) as u32,
        max.min(u32::MAX as u64) as u32,
    ))
}

#[cfg(windows)]
#[repr(C)]
/// Mirrors the Win32 MEMORYSTATUSEX layout (renamed for Rust naming rules).
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetDiskFreeSpaceExW(
        dir: *const u16,
        free_to_caller: *mut u64,
        total: *mut u64,
        total_free: *mut u64,
    ) -> i32;
    // kernel32 exports this one undecorated (no W suffix in the SDK
    // import lib or the DLL itself), so the Rust name keeps the W
    // convention while the link name matches the real export.
    #[link_name = "GlobalMemoryStatusEx"]
    fn GlobalMemoryStatusExW(mem: *mut MemoryStatusEx) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}
