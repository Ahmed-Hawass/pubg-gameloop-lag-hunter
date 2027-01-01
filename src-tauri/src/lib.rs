// lib.rs - Tauri app shell: commands (UI → engine) and events (engine → UI).
// The UI is a dumb display: it sends commands and receives pushes. No logic.

pub mod backdrop;
pub mod engine;
pub mod snap_overlay;
pub mod tray;

#[cfg(test)]
mod contract;

use std::time::Duration;

use engine::error::AppError;
use engine::session::{self, Engine};
use engine::types::{SessionStatus, StopReason, UiState};

#[derive(serde::Serialize, Clone)]
struct StatusPayload {
    status: SessionStatus,
    ui: Option<UiState>,
    /// why the last session ended - the UI explains instead of staying silent
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_reason: Option<StopReason>,
}

/// Hard cap on auto-stop duration: no session may run forever (forgotten scans
/// would keep typeperf + dmon running and writing to disk indefinitely).
const MAX_SESSION_SECS: u64 = 60 * 60; // 1 hour (the longest UI choice)

/// Is PowerShell usable? (UI shows the limited-mode banner when false.)
#[tauri::command]
fn ps_available() -> bool {
    engine::system::powershell_available()
}

/// Idle watcher: polls for GameLoop so the UI's Start button reflects reality.
/// NEVER exits on its own - after a session stops it keeps watching, so the
/// button state can never go stale (the old version died after the first
/// session and left the gate stuck). Spawned ONCE per process: a second
/// invocation (StrictMode double-mount, any re-call) would stack a second
/// never-exiting thread next to the first.
#[tauri::command]
fn watch_gameloop(app: tauri::AppHandle) {
    static SPAWNED: std::sync::Once = std::sync::Once::new();
    SPAWNED.call_once(|| {
        std::thread::spawn(move || {
            use tauri::Emitter;
            let mut last: Option<bool> = None;
            loop {
                let Some(eng) = session::global() else {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };
                // while a session runs, its own probe is the source of truth -
                // skip here, but remember "up" so the next idle check diffs cleanly
                if eng.status() == SessionStatus::Running {
                    last = Some(true);
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
                let up = engine::sampler::detect_emulator().is_some();
                // emit on CHANGE only (and on the very first check)
                if last.is_none() || last != Some(up) {
                    let _ = app.emit("engine://gameloop", up);
                    last = Some(up);
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
    });
}

// ---- system tabs (read-only queries) --------------------------------------
// Every command that can take longer than a few milliseconds is ASYNC: Tauri
// runs sync commands on the IPC dispatcher thread - one slow command froze
// the whole window ("Not Responding") on HDD machines. Async commands run on
// the async runtime; the UI stays alive no matter how slow the query.

#[tauri::command]
async fn system_info() -> Result<engine::system::SystemInfo, AppError> {
    let _t = engine::logging::timed("ipc: system_info");
    engine::system::system_info_async("system-page").await
}

#[tauri::command]
async fn system_disks() -> Result<Vec<engine::system::DiskInfo>, AppError> {
    let _t = engine::logging::timed("ipc: system_disks");
    engine::system::system_disks_async("system-page").await
}

#[tauri::command]
async fn game_loop_installation_status() -> Result<engine::emulator::InstallationStatus, AppError> {
    let _t = engine::logging::timed("ipc: game_loop_installation_status");
    let res = tauri::async_runtime::spawn_blocking(engine::sampler::probe_installation_status)
        .await
        .map_err(|e| {
            AppError::with_detail(
                "GAMELOOP_INSTALL_STATUS_UNKNOWN",
                format!("GameLoop installation task failed: {e}"),
            )
        })
        .and_then(|r| r);
    log_err("game_loop_installation_status", &res);
    res
}

#[tauri::command]
async fn top_processes(force: bool) -> Result<engine::system::TopProcesses, AppError> {
    let _t = engine::logging::timed("ipc: top_processes");
    // first call on a run pays a PowerShell spawn - blocking pool, never the
    // async runtime. force=true (manual refresh button) pays it every time
    // and warms the cache; the silent poll keeps using the cached path.
    if force {
        tauri::async_runtime::spawn_blocking(engine::system::top_processes_fresh)
            .await
            .map_err(|e| AppError::legacy(format!("top processes task failed: {e}")))?
    } else {
        tauri::async_runtime::spawn_blocking(engine::system::top_processes_cached)
            .await
            .map_err(|e| AppError::legacy(format!("top processes task failed: {e}")))?
    }
}

#[tauri::command]
async fn system_checks(force: bool) -> Result<engine::system::SystemChecks, AppError> {
    let _t = engine::logging::timed("ipc: system_checks");
    // same contract as top_processes: force=true (manual refresh button)
    // pays a fresh PowerShell spawn and warms the cache; the silent poll
    // keeps using the cached path.
    if force {
        tauri::async_runtime::spawn_blocking(engine::system::system_checks_fresh)
            .await
            .map_err(|e| AppError::legacy(format!("system checks task failed: {e}")))?
    } else {
        tauri::async_runtime::spawn_blocking(engine::system::system_checks_cached)
            .await
            .map_err(|e| AppError::legacy(format!("system checks task failed: {e}")))?
    }
}

/// End one app group by PIDs (Processes tab action): instant
/// TerminateProcess per member plus a 2s re-read verify each - blocking
/// pool like every other slow path. A denied member refuses honestly
/// (no silent elevation); only real failures after attempts are logged
/// like every command failure.
#[tauri::command]
async fn end_processes(pids: Vec<u32>) -> Result<(), AppError> {
    let _t = engine::logging::timed("ipc: end_processes");
    let res = tauri::async_runtime::spawn_blocking(move || engine::prockill::end_processes(&pids))
        .await
        .map_err(|e| {
            AppError::with_detail(
                "PROCESS_KILL_FAILED",
                format!("end process task failed: {e}"),
            )
        })
        .and_then(|r| r);
    // "cancelled" has no meaning here (no UAC in this path): every Err
    // is a real outcome worth one log line for user reports.
    log_err("end_processes", &res);
    res
}

/// Real program icons for PIDs (Processes tab artwork): one native
/// extraction per unique exe path, cached by path - the poll never
/// extracts, the UI asks only for new PIDs. Misses stay absent (the UI
/// keeps the glyph); small, fast, blocking pool like every probe.
#[tauri::command]
async fn process_icons(pids: Vec<u32>) -> Vec<engine::icons::ProcessIcon> {
    let _t = engine::logging::timed("ipc: process_icons");
    match tauri::async_runtime::spawn_blocking(move || engine::icons::process_icons(&pids)).await {
        Ok(icons) => icons,
        Err(e) => {
            engine::logging::warn(&format!("process_icons task failed: {e}"));
            Vec::new()
        }
    }
}

/// Startup programs, live from the registry + both Startup folders
/// (in-process reads, milliseconds - no PowerShell spawn). Icons ride
/// along resolved so exe paths never cross bare; the UI paints rows
/// straight from this answer. Icon extraction is part of the blocking
/// task (one pool item, never blocking the async runtime thread).
#[tauri::command]
async fn startup_entries() -> Vec<engine::startup::StartupEntry> {
    let _t = engine::logging::timed("ipc: startup_entries");
    match tauri::async_runtime::spawn_blocking(|| {
        with_startup_icons(engine::startup::startup_list())
    })
    .await
    {
        Ok(entries) => entries,
        Err(e) => {
            engine::logging::warn(&format!("startup_entries task failed: {e}"));
            Vec::new()
        }
    }
}

/// Flip one startup entry by id (enable/disable via the StartupApproved
/// overlay only - values are never deleted, so every change reverses).
/// The id must match a freshly enumerated entry; anything else refuses
/// before touching the registry. Returns the re-read list: the UI paints
/// the verified truth, never its own guess.
#[tauri::command]
async fn set_startup_enabled(
    id: String,
    enabled: bool,
) -> Result<Vec<engine::startup::StartupEntry>, AppError> {
    let _t = engine::logging::timed("ipc: set_startup_enabled");
    let res = tauri::async_runtime::spawn_blocking(move || {
        Ok(with_startup_icons(engine::startup::set_startup_enabled(
            &id, enabled,
        )?))
    })
    .await
    .map_err(|e| {
        AppError::with_detail(
            "STARTUP_WRITE_FAILED",
            format!("startup flip task failed: {e}"),
        )
    })?;
    log_err("set_startup_enabled", &res);
    res
}

/// Flip a locked (machine-stamped) startup entry: one UAC prompt clears
/// the machine overlay stamp through the same-binary elevated child
/// (like the tweaks), then the normal unprivileged flip runs. Returns
/// the re-read list: the UI paints the verified truth, never its guess.
/// An unlocked id takes the normal path (same outcome, no prompt); a
/// denied prompt travels back as exact "cancelled" so the UI rolls back
/// silently, and only failures after consent surface as errors.
#[tauri::command]
async fn set_startup_enabled_admin(
    id: String,
    enabled: bool,
) -> Result<Vec<engine::startup::StartupEntry>, AppError> {
    let _t = engine::logging::timed("ipc: set_startup_enabled_admin");
    let res = tauri::async_runtime::spawn_blocking(move || {
        let (source, name) = engine::startup::parse_entry_id(&id)
            .ok_or_else(|| AppError::new("STARTUP_UNKNOWN_ID"))?;
        let fresh = engine::startup::startup_list();
        let entry = fresh
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| AppError::new("STARTUP_UNKNOWN_ID"))?;
        if entry.locked {
            let code = engine::elevate::elevate_startup_unlock(source.as_str(), &name)?;
            engine::elevate::map_exit_code(code)?;
        }
        Ok(with_startup_icons(engine::startup::set_startup_enabled(
            &id, enabled,
        )?))
    })
    .await
    .map_err(|e| {
        AppError::with_detail(
            "STARTUP_WRITE_FAILED",
            format!("startup admin flip task failed: {e}"),
        )
    })?;
    log_err("set_startup_enabled_admin", &res);
    res
}

/// Attach resolved icons to a startup list (shared by all startup
/// commands above: one helper, never one loop per command). The attach
/// itself plus its miss log live in the engine (tested there); this
/// only fetches the URLs.
fn with_startup_icons(
    entries: Vec<engine::startup::StartupEntry>,
) -> Vec<engine::startup::StartupEntry> {
    let paths: Vec<String> = entries.iter().filter_map(|e| e.exe_path.clone()).collect();
    let icons = engine::icons::icons_for_paths(&paths);
    engine::startup::attach_icons(entries, &icons)
}

/// The Tools tab's switches, live from the registry + three native powercfg
/// reads (tens of ms each, up to 5s timeouts on hung boxes). ASYNC on the
/// blocking pool by the codebase's own rule: anything slower than a few
/// milliseconds stays off the IPC thread. The full system_checks batch
/// costs 0.5–2s and the Tools page displays none of its rows; this command
/// reads only what the switches mirror.
#[tauri::command]
async fn tweak_states() -> engine::system::TweakStates {
    match tauri::async_runtime::spawn_blocking(engine::system::query_tweak_states).await {
        Ok(states) => states,
        Err(e) => {
            engine::logging::warn(&format!("tweak_states task failed: {e}"));
            engine::system::TweakStates::fallback()
        }
    }
}

#[tauri::command]
async fn set_tweak(id: String, value: u32) -> Result<engine::tweaks::TweakResult, AppError> {
    let _t = engine::logging::timed("ipc: set_tweak");
    // a registry write must never stall the UI: blocking pool like the rest
    let res = tauri::async_runtime::spawn_blocking(move || engine::tweaks::set_tweak(&id, value))
        .await
        .map_err(|e| {
            AppError::with_detail("TWEAK_WRITE_FAILED", format!("set tweak task failed: {e}"))
        })
        .and_then(|r| r);
    log_err("set_tweak", &res);
    res
}

/// The Virtual Memory-style editor's single read: the global automatic
/// flag plus one live state per fixed drive. SYNC like tweak_states
/// (registry + two native calls, microseconds, in-process).
#[tauri::command]
fn pagefile_settings() -> Result<engine::system::PagefileSettings, AppError> {
    engine::system::pagefile_settings()
}

/// Validate-only entry for the editor's confirm step: the same keys as
/// the write path, plus the pre-write warning ("off" | "small" | null).
/// SYNC (two fresh reads at most, no spawn, no writes).
#[tauri::command]
fn validate_pagefile_settings(
    automatic: bool,
    drive: String,
    mode: String,
    min_mb: String,
    max_mb: String,
) -> Result<Option<String>, AppError> {
    engine::tweaks::validate_pagefile_settings(automatic, &drive, &mode, &min_mb, &max_mb)
}

/// Apply the editor's request (dedicated command: a mode is data, never
/// a 0/1 tweak). Same blocking-pool + error-log discipline as set_tweak.
#[tauri::command]
async fn apply_pagefile_settings(
    automatic: bool,
    drive: String,
    mode: String,
    min_mb: String,
    max_mb: String,
) -> Result<engine::tweaks::TweakResult, AppError> {
    let _t = engine::logging::timed("ipc: apply_pagefile_settings");
    let res = tauri::async_runtime::spawn_blocking(move || {
        engine::tweaks::set_pagefile_settings_parent(automatic, &drive, &mode, &min_mb, &max_mb)
    })
    .await
    .map_err(|e| AppError::with_detail("PF_WRITE_FAILED", format!("set pagefile task failed: {e}")))
    .and_then(|r| r);
    log_err("apply_pagefile_settings", &res);
    res
}

/// Storage sweep scan: measures the three quick places (user temp, system
/// temp, delivery cache) plus the sweep memory. Recycle Bin is deep-only
/// because cleaning it is permanent. Read-only.
/// Async: dir walks can take seconds on bloated temp folders - never the
/// IPC thread. Progress rides the channel (one event per category step);
/// the final answer is the command's own return.
#[tauri::command]
async fn storage_scan(
    on_event: tauri::ipc::Channel<engine::cleanup::CleanupProgress>,
) -> engine::cleanup::CleanupScan {
    let _t = engine::logging::timed("ipc: storage_scan");
    match tauri::async_runtime::spawn_blocking(move || {
        engine::cleanup::scan_with(|index, total, id| {
            let _ = on_event.send(engine::cleanup::CleanupProgress::Category {
                id: id.to_string(),
                index,
                total,
            });
        })
    })
    .await
    {
        Ok(scan) => {
            // success line for user reports: measured bytes per place
            // (numbers only, never names or paths)
            let sizes: Vec<String> = scan
                .categories
                .iter()
                .map(|c| {
                    format!(
                        "{}={}",
                        c.id,
                        c.bytes.map(|b| b.to_string()).unwrap_or_else(|| "-".into())
                    )
                })
                .collect();
            engine::logging::info(&format!("storage scan: {}", sizes.join(" ")));
            scan
        }
        Err(e) => {
            engine::logging::warn(&format!("storage_scan task failed: {e}"));
            // fallback stays on the blocking pool too: a direct scan() call
            // here would run the dir walks on the async runtime thread.
            tauri::async_runtime::spawn_blocking(engine::cleanup::scan)
                .await
                .unwrap_or_else(|_| engine::cleanup::CleanupScan {
                    categories: Vec::new(),
                    history: Default::default(),
                })
        }
    }
}

/// Storage deep scan: the three opt-in places (thumbnail previews,
/// finished error reports, stale crash dumps) plus the shared sweep
/// memory. Same shape and contract as storage_scan: read-only, blocking
/// pool, per-category progress over the channel.
#[tauri::command]
async fn storage_deep_scan(
    on_event: tauri::ipc::Channel<engine::cleanup::CleanupProgress>,
) -> engine::cleanup::CleanupScan {
    let _t = engine::logging::timed("ipc: storage_deep_scan");
    match tauri::async_runtime::spawn_blocking(move || {
        engine::cleanup::deep_scan_with(|index, total, id| {
            let _ = on_event.send(engine::cleanup::CleanupProgress::Category {
                id: id.to_string(),
                index,
                total,
            });
        })
    })
    .await
    {
        Ok(scan) => {
            let sizes: Vec<String> = scan
                .categories
                .iter()
                .map(|c| {
                    format!(
                        "{}={}",
                        c.id,
                        c.bytes.map(|b| b.to_string()).unwrap_or_else(|| "-".into())
                    )
                })
                .collect();
            engine::logging::info(&format!("storage deep scan: {}", sizes.join(" ")));
            scan
        }
        Err(e) => {
            engine::logging::warn(&format!("storage_deep_scan task failed: {e}"));
            // the fallback walks directories too: keep it on the blocking
            // pool instead of running the dir walks on the async runtime
            tauri::async_runtime::spawn_blocking(|| engine::cleanup::deep_scan_with(|_, _, _| {}))
                .await
                .unwrap_or_else(|_| engine::cleanup::CleanupScan {
                    categories: Vec::new(),
                    history: Default::default(),
                })
        }
    }
}

/// Storage sweep clean: deletes only the ticked categories and reports
/// measured freed bytes per category. A denied UAC is "cancelled"
/// (quiet, like every other refusal); anything else is logged before it
/// reaches the UI. Progress rides the channel like the scan.
#[tauri::command]
async fn storage_clean(
    categories: Vec<String>,
    on_event: tauri::ipc::Channel<engine::cleanup::CleanupProgress>,
) -> Result<Vec<engine::cleanup::CleanupResult>, AppError> {
    let _t = engine::logging::timed("ipc: storage_clean");
    let res = tauri::async_runtime::spawn_blocking(move || {
        engine::cleanup::clean_selected_with(&categories, |index, total, id| {
            let _ = on_event.send(engine::cleanup::CleanupProgress::Category {
                id: id.to_string(),
                index,
                total,
            });
        })
    })
    .await
    .map_err(|e| AppError::legacy(format!("clean task failed: {e}")))
    .and_then(|r| r);
    match &res {
        // success line for user reports: what ran and what it measured
        // (ids + bytes only, never names or paths)
        Ok(results) => {
            // unknown verdicts log as "-" (a 0 here would rewrite history:
            // "freed nothing" is a different fact from "could not measure")
            let freed: Vec<String> = results
                .iter()
                .map(|r| {
                    format!(
                        "{}={}",
                        r.id,
                        r.freed_bytes
                            .map(|b| b.to_string())
                            .unwrap_or_else(|| "-".into())
                    )
                })
                .collect();
            engine::logging::info(&format!("storage clean: {}", freed.join(" ")));
        }
        Err(e) => {
            if !e.is_cancelled() {
                engine::logging::warn(&format!("ipc storage_clean failed: {e}"));
            } else {
                // the UI stays silent by agreement (a refusal is a choice),
                // but the log keeps one quiet line: a tester declining UAC
                // and reporting "nothing happens" is otherwise invisible.
                engine::logging::info("ipc storage_clean cancelled by user");
            }
        }
    }
    res
}

/// Sweep memory read, no scan: the persisted last-run + last-30-days
/// totals for the Tools landing card and the sweep page. A small jsonl
/// read, never a disk walk, so it stays free to call (scanning itself
/// stays user-triggered, like every other measuring read).
#[tauri::command]
fn cleanup_history() -> engine::cleanup::CleanupHistory {
    let _t = engine::logging::timed("ipc: cleanup_history");
    engine::cleanup::history_totals()
}

/// Clock convention read, no scan: whether this machine's clock runs
/// 12-hour (from the OS time format itself, never the app language).
/// A registry read, so the UI calls it once and caches it per launch.
#[tauri::command]
fn clock_hour12() -> bool {
    engine::system::clock_uses_12h()
}

/// Immediate reboot for applying page file changes (the confirm dialog
/// in Tools is the only caller; a refused UAC stays quiet like every
/// other cancellation).
#[tauri::command]
async fn schedule_reboot() -> Result<(), AppError> {
    let _t = engine::logging::timed("ipc: schedule_reboot");
    let res = tauri::async_runtime::spawn_blocking(engine::elevate::request_reboot)
        .await
        .map_err(|e| AppError::legacy(format!("reboot task failed: {e}")));
    log_err("schedule_reboot", &res);
    res?
}

#[tauri::command]
async fn session_start(
    app: tauri::AppHandle,
    auto_stop_secs: Option<u64>,
) -> Result<StatusPayload, AppError> {
    let _t = engine::logging::timed("ipc: session_start");
    // start() runs PowerShell probes (RAM/disks on cache miss, visibility,
    // gpu clocks) + creates the session files - all blocking, all parked on
    // the blocking pool so the async runtime (and the UI) never stall
    // No explicit duration (headless callers) falls back to the USER's own
    // default from settings - never a second hardcoded number that can
    // drift from the 5-minute default the UI offers.
    let user_default =
        (engine::settings::load().auto_stop_minutes as u64 * 60).clamp(60, MAX_SESSION_SECS);
    let bounded = auto_stop_secs
        .unwrap_or(user_default)
        .clamp(60, MAX_SESSION_SECS);
    let eng = session::init_global();
    let gen = tauri::async_runtime::spawn_blocking(move || {
        // probe BEFORE starting: if the game is already open, the first
        // sample knows it
        eng.probe_emulator();
        eng.start(Some(bounded))
    })
    .await
    .map_err(|e| AppError::legacy(format!("session start task failed: {e}")))??;
    // emulator probe + liveness guard + window-visibility probe: every ~5s
    // while running. If GameLoop dies mid-session, 3 consecutive misses
    // (~15s) stop the scan. The visibility probe (a transient PowerShell call)
    // runs every OTHER cycle (~10s staleness) - GPU attribution never gets
    // stale enough to misread desktop activity as in-game.
    // Generation-gated: a quick restart spawns a new guard; THIS one notices
    // it's superseded and exits instead of running in parallel with it.
    // Shared starter (engine::session): the headless bins run the same
    // guards instead of a private copy that would rot.
    let app_guard = app.clone();
    session::spawn_session_guards(gen, move || {
        let _ = push_state(&app_guard);
    });
    Ok(current_status(eng))
}

#[tauri::command]
async fn session_stop(app: tauri::AppHandle) -> Result<StatusPayload, AppError> {
    let _t = engine::logging::timed_with("ipc: session_stop", 3_000);
    // the stop path sleeps 600ms + reads the whole samples file back from
    // disk - genuinely blocking work, parked on the blocking pool so the
    // async runtime never stalls (the UI keeps breathing meanwhile).
    // Idempotent: a second Stop when already Finished returns the current
    // state (Ok), never SESSION_SAVE_FAILED - only a real finalize error fails.
    let eng = session::init_global();
    let _report = tauri::async_runtime::spawn_blocking(move || eng.stop())
        .await
        .map_err(|e| AppError::legacy(format!("stop task failed: {e}")))??;
    // the report path is intentionally unread here: the UI loads the
    // finished session's report via load_report when the user opens it
    let _ = push_state(&app);
    Ok(current_status(session::init_global()))
}

#[tauri::command]
fn get_state() -> StatusPayload {
    let eng = session::init_global();
    current_status(eng)
}

#[tauri::command]
async fn session_entries() -> Vec<engine::storage::SessionEntry> {
    let _t = engine::logging::timed("ipc: session_entries");
    // hide the live session by the ENGINE's own id - it is the writer,
    // it knows what is being written right now (belt and suspenders over
    // the old file-age heuristic that broke at the first autosave)
    let live = session::init_global().live_session_id();
    // a JoinError here means the blocking task itself panicked - THAT must
    // never surface as a silent "no sessions" list; log it loudly and only
    // then fall back to empty
    match tauri::async_runtime::spawn_blocking(move || {
        engine::storage::session_entries(live.as_deref())
    })
    .await
    {
        Ok(entries) => entries,
        Err(e) => {
            engine::logging::warn(&format!("session_entries task failed: {e}"));
            Vec::new()
        }
    }
}

#[tauri::command]
async fn load_report(id: String) -> Result<engine::storage::FriendlyReport, AppError> {
    let _t = engine::logging::timed("ipc: load_report");
    let res = tauri::async_runtime::spawn_blocking(move || engine::storage::friendly_report(&id))
        .await
        .map_err(|e| AppError::legacy(format!("load report task failed: {e}")));
    log_err("load_report", &res);
    res?
}

#[tauri::command]
async fn delete_session(id: String) -> Result<(), AppError> {
    let _t = engine::logging::timed("ipc: delete_session");
    let res = tauri::async_runtime::spawn_blocking(move || {
        session::init_global().delete_session_guarded(&id)
    })
    .await
    .map_err(|e| AppError::legacy(format!("delete task failed: {e}")));
    log_err("delete_session", &res);
    res?
}

/// Delete every saved session except the live writer's directory (bulk
/// cleanup). The ENGINE excludes the live session itself - the UI's
/// exclude_id is honored as an EXTRA, but the running session can never be
/// deleted even if the frontend passes nothing or the wrong id (a second
/// lock the frontend can't lose). The engine serializes this against
/// session start, so a session born mid-delete cannot slip into the walk.
#[tauri::command]
async fn delete_all_sessions(exclude_id: Option<String>) -> Result<Vec<String>, AppError> {
    let _t = engine::logging::timed("ipc: delete_all_sessions");
    let res = tauri::async_runtime::spawn_blocking(move || {
        session::init_global().delete_all_sessions_guarded(exclude_id.as_deref())
    })
    .await
    .map_err(|e| AppError::legacy(format!("delete-all task failed: {e}")));
    log_err("delete_all_sessions", &res);
    res?
}

/// Log every command failure before it travels back to the UI: a failure
/// the user SAW but the log never recorded is a failure we cannot debug
/// from a user-sent log file (the open_path os-error-2 case shipped for
/// weeks before anyone noticed it was invisible in the log).
fn log_err<T, E: std::fmt::Display>(cmd: &str, res: &Result<T, E>) {
    if let Err(e) = res {
        engine::logging::warn(&format!("ipc {cmd} failed: {e}"));
    }
}

/// The sessions root itself (the Reports tab's "Open sessions folder").
/// The ENGINE owns the path - the UI never derives it by string surgery
/// on a session path (which assumed a flat layout and would silently
/// open the wrong folder the day the layout nests).
#[tauri::command]
fn sessions_root() -> String {
    engine::storage::sessions_root()
        .to_string_lossy()
        .to_string()
}

#[tauri::command]
async fn open_windows_panel(panel: String) -> Result<(), AppError> {
    let _t = engine::logging::timed("ipc: open_windows_panel");
    let res =
        tauri::async_runtime::spawn_blocking(move || engine::system::open_windows_panel(&panel))
            .await
            .map_err(|e| AppError::legacy(format!("open panel task failed: {e}")));
    log_err("open_windows_panel", &res);
    res?
}

#[tauri::command]
fn get_settings() -> engine::settings::Settings {
    let mut s = engine::settings::load();
    // always hand back the bounded value
    s.auto_stop_minutes = engine::settings::clamp_auto_stop(s.auto_stop_minutes);
    s.ui_zoom_pct = engine::settings::clamp_ui_zoom(s.ui_zoom_pct);
    s
}

#[tauri::command]
fn set_language(lang: String) -> Result<String, AppError> {
    // update() serializes the read-modify-write: concurrent set_* commands
    // used to race on load→mutate→save and lose each other's changes
    engine::settings::update(|s| {
        s.language = engine::settings::normalize_language(&lang);
        s.language.clone()
    })
}

#[tauri::command]
fn set_theme(theme: String) -> Result<String, AppError> {
    engine::settings::update(|s| {
        s.theme = engine::settings::normalize_theme(&theme);
        s.theme.clone()
    })
}

#[tauri::command]
fn set_accent(accent: String) -> Result<String, AppError> {
    engine::settings::update(|s| {
        s.accent = engine::settings::normalize_accent(&accent);
        s.accent.clone()
    })
}

/// Windows system accent as #rrggbb (DWM AccentColor), None when unreadable.
#[tauri::command]
fn system_accent_color() -> Option<String> {
    backdrop::accent_color_hex()
}

/// Apply the OS window material (Mica on Win11 22H2+, Acrylic on Win10
/// 1809+) for the resolved theme and report whether it is live. Anything
/// less than a proven material clears the effect and keeps the solid UI.
#[tauri::command]
fn set_window_backdrop(win: tauri::WebviewWindow, theme: String) -> bool {
    apply_window_backdrop(&win, theme == "light")
}

fn apply_window_backdrop(win: &tauri::WebviewWindow, light: bool) -> bool {
    use tauri::window::{Color, Effect, EffectsBuilder};
    let effects = match backdrop::current_plan(light) {
        backdrop::Backdrop::None => {
            let _ = win.set_effects(None::<tauri::utils::config::WindowEffectsConfig>);
            return false;
        }
        backdrop::Backdrop::MicaDark => EffectsBuilder::new().effect(Effect::MicaDark).build(),
        backdrop::Backdrop::MicaLight => EffectsBuilder::new().effect(Effect::MicaLight).build(),
        // Acrylic takes a tint instead of Mica's theme-derived material:
        // the color keeps the Win10 fallback in the right theme family while
        // the shell stays transparent over it.
        backdrop::Backdrop::AcrylicDark => EffectsBuilder::new()
            .effect(Effect::Acrylic)
            .color(Color(32, 32, 32, 180))
            .build(),
        backdrop::Backdrop::AcrylicLight => EffectsBuilder::new()
            .effect(Effect::Acrylic)
            .color(Color(243, 243, 243, 180))
            .build(),
    };
    match win.set_effects(effects) {
        Ok(()) => true,
        Err(e) => {
            engine::logging::warn(&format!("set window backdrop failed: {e}"));
            let _ = win.set_effects(None::<tauri::utils::config::WindowEffectsConfig>);
            false
        }
    }
}

#[tauri::command]
fn finish_onboarding() -> Result<(), AppError> {
    engine::settings::update(|s| {
        s.onboarding_done = true;
    })
}

/// Mark the pre-scan advice ("close background apps") as seen - it shows once
/// EVER, the first time the app confirms the game is running. The dismissal
/// itself is the user's click; this only records it.
#[tauri::command]
fn finish_game_advice() -> Result<(), AppError> {
    engine::settings::update(|s| {
        s.game_advice_done = true;
    })
}

/// Mark the stay-in-game advice as seen - it shows once EVER, the first time
/// a running session measures the game window in the background.
#[tauri::command]
fn finish_background_advice() -> Result<(), AppError> {
    engine::settings::update(|s| {
        s.background_advice_done = true;
    })
}

/// Mark a one-shot page card dismissed - it never shows again on this
/// machine. Recorded at dismiss time (the X click itself), never at show
/// time: unlike the advice modals (any click dismisses), a card must
/// survive until the user explicitly closes it. A repeated id is a
/// no-op, never a duplicate row.
#[tauri::command]
fn dismiss_intro_card(id: String) -> Result<(), AppError> {
    engine::settings::update(|s| {
        engine::settings::note_dismissed_cards(&mut s.dismissed_cards, &id);
    })
}

/// Empty the dismissed intro cards list: every one-shot page card shows
/// again on its next visit. The reset itself is the user's click; this
/// only records it, through the same serialized update as every write.
#[tauri::command]
fn reset_intro_cards() -> Result<(), AppError> {
    engine::settings::update(|s| {
        s.dismissed_cards.clear();
    })
}

#[tauri::command]
fn set_auto_stop(minutes: u32) -> Result<u32, AppError> {
    engine::settings::update(|s| {
        s.auto_stop_minutes = engine::settings::clamp_auto_stop(minutes);
        s.auto_stop_minutes
    })
}

/// Persist the UI zoom level in percent. The UI snaps to its own fixed
/// levels before sending; the engine only guards the range and hands
/// the stored value back, like every other set_* command.
#[tauri::command]
fn set_ui_zoom(pct: u32) -> Result<u32, AppError> {
    engine::settings::update(|s| {
        s.ui_zoom_pct = engine::settings::clamp_ui_zoom(pct);
        s.ui_zoom_pct
    })
}

/// Persist the show-unsupported-rows preference (Tools reveals rows the
/// machine cannot run, greyed with their translated reason).
#[tauri::command]
fn set_show_unsupported(show: bool) -> Result<bool, AppError> {
    engine::settings::update(|s| {
        s.show_unsupported = show;
        s.show_unsupported
    })
}

// ---- update flow (see engine/update.rs for the scope contract) ----------
// check at boot + manual check from About; download only ever starts from
// an explicit user click; verification against SHA256SUMS is mandatory.

/// Ask GitHub whether a newer release exists. Ok(None) = nothing newer.
/// The IPC thread never blocks - the HTTP call is parked on the blocking
/// pool (GitHub latency, offline machines, proxy timeouts).
#[tauri::command]
async fn check_update() -> Result<Option<engine::update::UpdateInfo>, AppError> {
    let _t = engine::logging::timed("ipc: check_update");
    let local = engine::VERSION.to_string();
    tauri::async_runtime::spawn_blocking(move || engine::update::check_latest(&local))
        .await
        .map_err(|e| AppError::legacy(format!("check failed: {e}")))
}

/// Was this version's modal already announced once? (once-per-version rule)
#[tauri::command]
fn update_already_announced(version: String) -> bool {
    // the SAME normalization as announce_update: both sides must compare
    // the same shape, or "v2.0.2" and "2.0.2" would never match
    let wanted = match engine::update::clean_version(&version) {
        Some(v) => v,
        None => return false,
    };
    engine::settings::load()
        .announced_update_version
        .as_deref()
        .map(|v| v.eq_ignore_ascii_case(&wanted))
        .unwrap_or(false)
}

/// Mark a version as announced (called when the modal is SHOWN).
#[tauri::command]
fn announce_update(version: String) -> Result<(), AppError> {
    // the value is clamped HERE, not only on the next load: the settings
    // writer sanitizes BEFORE the mutation, so an unbounded string would
    // have grown the file for as long as the app ran
    let clean = engine::update::clean_version(&version).ok_or_else(|| {
        AppError::with_detail("UPDATE_VERSION_INVALID", "update version is not valid")
    })?;
    engine::settings::update(|s| {
        s.announced_update_version = Some(clean);
    })
}

/// Download the update to `dest`, streaming progress over `on_event`.
/// The channel carries Progress events; the final result arrives as the
/// command's own return (Ok(path) / Err(reason)) - the UI updates its
/// modal from both.
///
/// `version` is a REQUEST, not a source of truth: the engine resolves the
/// release itself and takes the asset URLs and the expected file name from
/// GitHub. The frontend's copy of those URLs is never used, so a buggy or
/// compromised UI cannot point the download at its own file.
#[tauri::command]
async fn download_update(
    version: String,
    dest: String,
    on_event: tauri::ipc::Channel<engine::update::DownloadEvent>,
) -> Result<String, AppError> {
    let _t = engine::logging::timed_with("ipc: download_update", 10_000);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // register the global cancel handle so app-exit / user-cancel can kill
    // it - refused while another download is live (engine-side single-flight)
    engine::update::register_cancel(cancel.clone())?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        // the ENGINE resolves the release itself (inside its own
        // single-flight guard, so the cancel slot is released on every
        // exit path): the frontend says WHICH version, never WHERE the
        // file comes from
        engine::update::download_and_verify(&version, std::path::PathBuf::from(dest), &cancel, {
            let on_event = on_event.clone();
            move |ev| {
                let _ = on_event.send(ev);
            }
        })
    })
    .await
    .map_err(|e| AppError::legacy(format!("download task failed: {e}")))
    .and_then(|r| r);
    // a non-"cancelled" failure is LOGGED (a cancel is a user choice, not
    // a failure worth a warn line) - but one quiet info line stays, or a
    // declined prompt plus "nothing happens" is invisible in hindsight.
    if let Err(e) = &res {
        if !e.is_cancelled() {
            engine::logging::warn(&format!("ipc download_update failed: {e}"));
        } else {
            engine::logging::info("ipc download_update cancelled by user");
        }
    }
    if res.is_err() {
        // cancelled or failed - make sure no partial file survives
        engine::update::cleanup_active_download();
    }
    res
}

/// Cancel the running download (the modal's cancel button / app exit).
#[tauri::command]
fn cancel_update_download() {
    engine::update::cancel_active();
}

/// Open Explorer with the downloaded file selected (the success state).
#[tauri::command]
async fn open_download_folder(path: String) -> Result<(), AppError> {
    let _t = engine::logging::timed("ipc: open_download_folder");
    let res =
        tauri::async_runtime::spawn_blocking(move || engine::update::open_folder_selected(&path))
            .await
            .map_err(|e| AppError::legacy(format!("open folder task failed: {e}")));
    log_err("open_download_folder", &res);
    res?
}

#[tauri::command]
fn open_path(path: &str, app: tauri::AppHandle) -> Result<(), AppError> {
    // open files/folders with the shell default handler - via the official plugin.
    // NEVER build shell strings ourselves: no cmd /C, no injection surface.
    // Scope: only paths inside our own app-data sessions folder ever reach here
    // (session dirs + report.md files). Everything else is refused.
    // Every refusal/error is LOGGED: the user saw a dialog, the log must show
    // why (a failure that only lives in the UI is a failure we cannot debug
    // from a user-sent log file).
    let res = open_path_inner(path, &app);
    if let Err(e) = &res {
        engine::logging::warn(&format!("open_path '{path}' refused: {e}"));
    }
    res
}

fn open_path_inner(path: &str, app: &tauri::AppHandle) -> Result<(), AppError> {
    let allowed_root = engine::storage::sessions_root();
    let target = std::path::Path::new(path);
    let canonical = target
        .canonicalize()
        .map_err(|e| AppError::legacy(format!("path not found: {e}")))?;
    let canonical_root = allowed_root
        .canonicalize()
        .map_err(|e| AppError::legacy(format!("app data unavailable: {e}")))?;
    if !canonical.starts_with(&canonical_root) {
        return Err(AppError::legacy("path is outside the app data folder"));
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(canonical.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| AppError::legacy(format!("cannot open: {e}")))
}

/// App version from the single source of truth (tauri.conf.json → Cargo.toml
/// stays in sync with it via tauri-build). The UI asks us - never hardcodes.
#[tauri::command]
fn get_version() -> String {
    engine::VERSION.to_string()
}

// ---- tray (the notification-area icon, see module tray) ---------------------
// The native surface lives in Rust, the COPY lives in the frontend locales:
// these commands are the only place the two meet.

// Re-label the tray menu. Sent on mount and on every language switch, so the
// menu never shows a language of its own.
#[tauri::command]
fn tray_set_labels(open: String, scan: String, exit: String, app: tauri::AppHandle) {
    if let Err(e) = tray::set_labels(&app, &open, &scan, &exit) {
        engine::logging::warn(&format!("ipc tray_set_labels failed: {e}"));
    }
}

// The live tooltip (scan percent while running, the exit rule otherwise).
// Throttled by the frontend - a tooltip per state tick would be an IPC flood.
#[tauri::command]
fn tray_set_tooltip(text: String, app: tauri::AppHandle) {
    if let Err(e) = tray::set_tooltip(&app, &text) {
        engine::logging::warn(&format!("ipc tray_set_tooltip failed: {e}"));
    }
}

/// Bring the main window back (un-minimize, show, focus). The frontend
/// calls this only when it needs eyes: an exit confirm over in-flight
/// work, a quick-scan failure, or a state already waiting to be read.
/// Silent paths (a quiet quit, a clean quick-scan start) never call it.
#[tauri::command]
fn tray_reveal(app: tauri::AppHandle) {
    engine::logging::info("tray reveal requested by frontend");
    tray::reveal(&app);
}

/// Swap the tray icon between idle gray and busy green. Pushed on scan
/// transitions only (a push per state tick would be pointless: the icon
/// has no percent, the tooltip already carries it).
#[tauri::command]
fn tray_set_active(active: bool, app: tauri::AppHandle) {
    if let Err(e) = tray::set_busy(&app, active) {
        engine::logging::warn(&format!("ipc tray_set_active failed: {e}"));
    } else {
        engine::logging::info(if active {
            "tray icon busy (green)"
        } else {
            "tray icon idle (gray)"
        });
    }
}

/// Geometry saves ride window events (every pixel of a drag fires one):
/// at most one settings write per interval, plus one forced write on
/// quit - a crash between ticks loses seconds of geometry, never prefs.
static LAST_GEOM_SAVE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const GEOM_SAVE_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// Record the main window's live geometry into settings: maximized keeps
/// the stored rect and raises the flag, anything else stores the rect. A
/// minimized window stores nothing. `force` bypasses the drag throttle
/// (quit path). Failures are ignored: geometry is a nicety, never worth
/// an error surface.
fn record_window_geometry(window: &tauri::Window, force: bool) {
    if !force {
        let mut last = LAST_GEOM_SAVE.lock().unwrap_or_else(|p| p.into_inner());
        let now = std::time::Instant::now();
        if let Some(prev) = *last {
            if now.duration_since(prev) < GEOM_SAVE_EVERY {
                return;
            }
        }
        *last = Some(now);
    }
    let maximized = window.is_maximized().unwrap_or(false);
    // a minimized window reports the iconic rect (-32000, -32000 and a
    // few dozen pixels), which is not a place the user ever put it
    let minimized = window.is_minimized().unwrap_or(true);
    let live = (|| {
        let size = window.outer_size().ok()?;
        let pos = window.outer_position().ok()?;
        Some(engine::window_state::WinRect {
            x: pos.x,
            y: pos.y,
            w: size.width,
            h: size.height,
        })
    })();
    let Some(live) = live.and_then(|r| engine::window_state::storable_rect(minimized, r)) else {
        return;
    };
    let _ = engine::settings::update(|s| {
        let next = engine::window_state::next_stored(
            engine::window_state::StoredGeom {
                rect: s.win_rect,
                maximized: s.win_maximized,
            },
            maximized,
            live,
        );
        s.win_rect = next.rect;
        s.win_maximized = next.maximized;
    });
}

/// Reapply the remembered geometry before first show: size + position
/// when the saved rect still fits a live monitor, maximized when the
/// window closed that way. True when anything was applied (the caller
/// centers the config default otherwise). A fallback for every failure:
/// geometry must never strand the window off-screen or crash boot.
///
/// The fit is against each monitor's work area, not its full rect, so a
/// window can never reopen under the taskbar; when the fit moved or
/// shrank the rect, that fitted rect is written back, which is what stops
/// a taskbar-covering rect from replaying on every later launch.
fn restore_window_geometry(app: &tauri::App, win: &tauri::WebviewWindow) -> bool {
    let s = engine::settings::load();
    if !s.win_maximized && s.win_rect.is_none() {
        return false;
    }
    let screens: Vec<engine::window_state::Screen> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| engine::window_state::Screen {
            full: engine::window_state::WinRect {
                x: m.position().x,
                y: m.position().y,
                w: m.size().width,
                h: m.size().height,
            },
            work: engine::window_state::WinRect {
                x: m.work_area().position.x,
                y: m.work_area().position.y,
                w: m.work_area().size.width,
                h: m.work_area().size.height,
            },
        })
        .collect();
    let mut applied = false;
    if let Some(rect) = s
        .win_rect
        .and_then(|r| engine::window_state::fit_rect(r, &screens))
    {
        let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
            width: rect.w,
            height: rect.h,
        }));
        let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
            x: rect.x,
            y: rect.y,
        }));
        applied = true;
        if let Some(rect) = engine::window_state::resave_after_fit(s.win_rect, rect) {
            let _ = engine::settings::update(|st| st.win_rect = Some(rect));
        }
    }
    if s.win_maximized {
        let _ = win.maximize();
        applied = true;
    }
    applied
}

/// The real exit: arm the quit flag, then ask for the close. The close
/// handler lets it through ONLY with that flag set, so the backend safety net
/// (cancel download, stop + save the session) runs. Reached from the tray
/// Exit item only: the X button hides and never quits.
#[tauri::command]
fn quit_app(app: tauri::AppHandle) -> Result<(), AppError> {
    use tauri::Manager;
    engine::logging::info("app quitting (close requested)");
    tray::begin_quit();
    let win = app
        .get_webview_window(tray::MAIN_WINDOW)
        .ok_or_else(|| AppError::legacy("main window is gone"))?;
    win.close()
        .map_err(|e| AppError::legacy(format!("close failed: {e}")))
}

/// Frontend crash reports (window.onerror / unhandled rejections):
/// diagnostic only, never user-facing. Without this, a React render
/// failure on a user machine leaves zero traces (the window just stays
/// hidden). Truncated: a render loop must not log-bomb. ERROR level so
/// it always gets through the size cap.
///
/// The text is flattened first: a raw newline would let the frontend
/// FORGE a log line (the writer appends one line per message).
#[tauri::command]
fn log_frontend_error(message: String) -> Result<(), AppError> {
    let short: String = engine::logging::flatten(&message, 500);
    engine::logging::error(&format!("frontend: {short}"));
    Ok(())
}

/// Frontend info lines (tray menu decisions and their outcome): diagnostic
/// only, never user-facing. Same truncation as the error path. Callers must
/// keep this rare (user clicks and failures only): anything per-tick would
/// log-bomb just like a render loop would.
#[tauri::command]
fn log_frontend_info(message: String) -> Result<(), AppError> {
    let short: String = engine::logging::flatten(&message, 500);
    engine::logging::info(&format!("frontend: {short}"));
    Ok(())
}

/// Hosts we ever open in the system browser. This is the REAL enforcement
/// (checked here in Rust, before anything reaches the opener plugin) -
/// plugin capabilities only guard the JS-side command path, while this
/// command is invoked from our own frontend anyway. Anything outside
/// these hosts is refused, end of story.
///
/// NOTE (4 vs 4): this list has 4 hosts on purpose: the 2 GitHub hosts,
/// the support link, and the project site (the update window's full-notes
/// link opens the site's changelog there). The updater's ALLOWED_HOSTS in
/// engine/update.rs is a different 4: the same 2 GitHub hosts plus the 2
/// release-asset CDN hosts objects.githubusercontent.com and
/// release-assets.githubusercontent.com, because downloads redirect onto
/// the CDN. The browser-open path never targets the CDN directly. Keep
/// both lists https-only.
const OPEN_URL_ALLOWED_HOSTS: [&str; 4] = [
    "github.com",
    "api.github.com",
    "paypal.me",
    "laghunter.vercel.app",
];

#[tauri::command]
fn open_url(url: &str, app: tauri::AppHandle) -> Result<(), AppError> {
    // open external links (repo, support, releases) in the system browser.
    // Enforced allowlist: same hosts the capability file lists, verified on
    // OUR side (Rust) because plugin capabilities only scope the JS command
    // path - a Rust-side opener call is NOT constrained by them.
    // Refusals are logged like every other command failure.
    let res = open_url_inner(url, &app);
    if let Err(e) = &res {
        engine::logging::warn(&format!("open_url '{url}' refused: {e}"));
    }
    res
}

fn open_url_inner(url: &str, app: &tauri::AppHandle) -> Result<(), AppError> {
    let parsed = url
        .parse::<tauri::Url>()
        .map_err(|_| AppError::legacy(format!("invalid url: {url}")))?;
    let scheme = parsed.scheme();
    if scheme != "https" || !OPEN_URL_ALLOWED_HOSTS.contains(&parsed.host_str().unwrap_or("")) {
        return Err(AppError::legacy(format!("url not allowed: {url}")));
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url.to_string(), None::<&str>)
        .map_err(|e| AppError::legacy(format!("cannot open url: {e}")))
}

fn current_status(eng: &Engine) -> StatusPayload {
    StatusPayload {
        status: eng.status(),
        ui: eng.last_ui(),
        stop_reason: eng.stop_reason(),
    }
}

fn push_state(app: &tauri::AppHandle) -> Result<(), tauri::Error> {
    let eng = session::init_global();
    let payload = current_status(eng);
    use tauri::Emitter;
    app.emit("engine://state", payload)
}

/// Background pusher: while running, emit state ~1/sec (event = UI update beat).
/// Never exits: global engine may not exist yet at startup (created on first command).
fn spawn_state_pusher(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        let Some(eng) = session::global() else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let status = eng.status();
        if status == SessionStatus::Running {
            let _ = push_state(&app);
            std::thread::sleep(Duration::from_secs(1));
        } else {
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // the panic hook runs FIRST: with panic="abort" this is the one chance
    // to record why the app died on a user's machine. Installed before any
    // thread exists so nothing can panic before it's armed.
    engine::logging::init_panic_hook();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        // native save dialog for the update download (official plugin -
        // never hand-rolled Win32 FFI, per the user32 lesson in sampler.rs)
        .plugin(tauri_plugin_dialog::init())
        // ONE instance only: a second launch focuses the existing window and exits.
        // Two instances would race over the same sessions folder (same-second ids collide).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // the same reveal the tray uses: a second launch means "show me
            // the app I already have", hidden to the icon or not
            tray::reveal(app);
        }))
        .invoke_handler(tauri::generate_handler![
            session_start,
            session_stop,
            get_state,
            session_entries,
            load_report,
            delete_session,
            delete_all_sessions,
            sessions_root,
            get_settings,
            set_language,
            set_theme,
            set_accent,
            system_accent_color,
            set_window_backdrop,
            finish_onboarding,
            finish_game_advice,
            finish_background_advice,
            dismiss_intro_card,
            reset_intro_cards,
            ps_available,
            watch_gameloop,
            system_info,
            system_disks,
            game_loop_installation_status,
            top_processes,
            end_processes,
            process_icons,
            startup_entries,
            set_startup_enabled,
            set_startup_enabled_admin,
            system_checks,
            tweak_states,
            set_tweak,
            pagefile_settings,
            validate_pagefile_settings,
            apply_pagefile_settings,
            storage_scan,
            storage_deep_scan,
            storage_clean,
            cleanup_history,
            clock_hour12,
            schedule_reboot,
            open_windows_panel,
            set_auto_stop,
            set_ui_zoom,
            set_show_unsupported,
            open_path,
            open_url,
            get_version,
            log_frontend_error,
            log_frontend_info,
            tray_set_labels,
            tray_set_tooltip,
            tray_reveal,
            tray_set_active,
            quit_app,
            snap_overlay::sync_snap_overlay,
            check_update,
            update_already_announced,
            announce_update,
            download_update,
            cancel_update_download,
            open_download_folder,
        ])
        .on_window_event(|window, event| {
            // geometry memory: every move/resize records (throttled) - the
            // snap overlay child window parks and hides constantly, so only
            // the main window's events count.
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Moved(_)
            ) {
                if window.label() == tray::MAIN_WINDOW {
                    record_window_geometry(window, false);
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // the snap overlay is a child window we park and hide; it
                // must never react to the main window's close contract
                if window.label() != tray::MAIN_WINDOW {
                    return;
                }
                if !tray::is_quitting() {
                    // Every plain close that reaches here (the X button hides
                    // directly; Alt+F4 is intercepted by the frontend gate)
                    // is a HIDE: the app lives in the notification area, and
                    // a half-hour scan must survive the user dismissing the
                    // window. Nothing destructive runs on this path - the
                    // safety net below belongs to a real quit only.
                    api.prevent_close();
                    let _ = window.hide();
                    engine::logging::info("window hidden to tray");
                    return;
                }
                // graceful exit: a running session finalizes its files before the app dies
                // an in-flight update download is cancelled and its partial
                // file removed - nothing half-written outlives the app
                // last geometry wins: the throttled event saves may lag a
                // fresh drag by up to GEOM_SAVE_EVERY, so quit writes once,
                // unconditionally - the window still exists here.
                record_window_geometry(window, true);
                engine::update::cancel_active();
                if let Some(eng) = session::global() {
                    eng.request_shutdown();
                    if eng.status() == engine::types::SessionStatus::Running {
                        let _ = eng.stop();
                    }
                }
            }
        })
        .setup(|_app| {
            use tauri::Manager;
            // boot timing: the whole freeze investigation starts here -
            // "app ready in Xms" tells us at a glance whether a machine
            // had a slow launch, before reading anything else
            let boot = std::time::Instant::now();

            // rotate the technical log once per launch (7-day retention)
            engine::logging::cleanup_old_logs();
            engine::logging::info("app starting");
            engine::logging::info(&format!("app version: {}", engine::VERSION));
            // boot environment snapshot (one line per launch): the rig line
            // below covers OS/RAM/disks, but TEMP resolvability and the
            // pagefile read never appear anywhere - and both have failed
            // silently on real machines. Cheap sync reads only.
            {
                let temp_ok = std::env::var_os("TEMP")
                    .or_else(|| std::env::var_os("TMP"))
                    .map(std::path::PathBuf::from)
                    .is_some_and(|p| p.is_dir());
                let drives = engine::system::fixed_drives().len();
                match engine::system::pagefile_settings() {
                    Ok(pf) => engine::logging::info(&format!(
                        "boot env: temp={} drives={} pagefile=ok automatic={}",
                        if temp_ok { "ok" } else { "missing" },
                        drives,
                        pf.automatic,
                    )),
                    // the stage-naming WARN inside already fired: this line
                    // only keeps the outcome word in the boot block.
                    Err(_) => engine::logging::info(&format!(
                        "boot env: temp={} drives={} pagefile=unreadable",
                        if temp_ok { "ok" } else { "missing" },
                        drives,
                    )),
                }
            }
            // the sessions root is born with the first session otherwise;
            // make sure it exists from boot (cheap mkdir, idempotent)
            engine::storage::ensure_sessions_root();

            // remembered geometry wins over the config default: restore
            // size/position/maximized when the user customized before,
            // center the default window otherwise - but do NOT show it yet.
            // The frontend reveals the window itself on first paint (see
            // main.tsx). Showing here would put a dark empty window on
            // screen while the bundle parses and the IPC gates resolve.
            if let Some(win) = _app.get_webview_window("main") {
                let zoom = engine::settings::load().ui_zoom_pct;
                if let Err(e) = win.set_zoom(engine::settings::ui_zoom_factor(zoom)) {
                    engine::logging::warn(&format!("initial window zoom failed: {e}"));
                }
                if !restore_window_geometry(_app, &win) {
                    let _ = win.center();
                }
                let _ = win.set_focus();
            }
            engine::logging::perf(
                "window centered (show is frontend-driven)",
                boot.elapsed().as_millis(),
            );

            // Safety net for the frontend-driven show: if the UI never
            // reports first paint (a crash before React mounts), the window
            // would stay invisible forever - worse than the old dark void.
            // show() is idempotent, so a late safety net never harms a
            // window the frontend already revealed.
            let guard = _app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(8));
                use tauri::Manager;
                if let Some(win) = guard.get_webview_window("main") {
                    let _ = win.show();
                }
            });

            let handle = _app.handle().clone();
            spawn_state_pusher(handle);

            // the notification-area icon: the app's second face. Built here
            // (before the window is even shown) with empty labels - the
            // frontend pushes the localized text the moment it mounts.
            tray::build(_app.handle());

            // Warm the system caches ASYNC (never on the setup thread):
            // rig info on a first machine run pays the PowerShell hardware
            // inventory (Get-PhysicalDisk: 20+s on HDD machines - the original
            // "Not Responding" bug). The async runtime keeps the UI alive
            // while it happens; afterwards the result lives in the disk
            // cache and every later launch reads it in microseconds.
            tauri::async_runtime::spawn(async move {
                engine::system::warm_system_caches().await;
                engine::logging::info(&format!("app ready in {}ms", boot.elapsed().as_millis()));
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
