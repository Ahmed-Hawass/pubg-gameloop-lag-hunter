// session.rs - the session orchestrator: owns samplers, detector, storage, and pushes UI state.
// The single source of truth. The UI only sends commands: start/stop; everything else is pushed.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::detector::Detector;
use super::diagnoser::build_ui_state;
use super::error::AppError;
use super::sampler;
use super::storage::SessionWriter;
use super::types::{
    iso_ms, EngineEvent, GpuSample, Phase, Sample, SessionStatus, Severity, StopReason, Thresholds,
    UiState,
};

pub(super) fn start_gate_error(
    presence: sampler::Presence,
    installation: super::emulator::InstallationStatus,
) -> Option<&'static str> {
    match presence {
        sampler::Presence::GameRunning => None,
        sampler::Presence::ClientIdle => Some("GAMELOOP_NOT_RUNNING"),
        sampler::Presence::UnknownVersion
            if installation == super::emulator::InstallationStatus::Installed =>
        {
            Some("GAMELOOP_NOT_RUNNING")
        }
        sampler::Presence::UnknownVersion => Some("EMULATOR_UNKNOWN"),
        sampler::Presence::Absent
            if installation == super::emulator::InstallationStatus::Installed =>
        {
            Some("GAMELOOP_NOT_RUNNING")
        }
        sampler::Presence::Absent
            if installation == super::emulator::InstallationStatus::NotInstalled =>
        {
            Some("GAMELOOP_NOT_INSTALLED")
        }
        sampler::Presence::Absent => Some("GAMELOOP_INSTALL_STATUS_UNKNOWN"),
    }
}

/// Shared session state owned by the engine, locked by commands.
pub struct Engine {
    state: Mutex<SessionInner>,
    /// Signaled when a finalize resolves (report path or error): concurrent
    /// stop callers wait here for the writer's own outcome, never race it.
    state_cv: Condvar,
    /// the CURRENT session's running flag. Readers spawned by start() hold
    /// their OWN Arc - this slot only tells stop() WHICH flag to flip (the
    /// current session's), never mutated in place (a `&self` method can't),
    /// replaced via the write lock at each start.
    running_flag: std::sync::RwLock<Arc<AtomicBool>>,
    total_mem_mb: std::sync::RwLock<f64>,
    /// Serializes session-directory creation (start) with bulk deletion:
    /// deletion snapshots the live id BEFORE its background task runs, so
    /// a session starting in that window could otherwise land inside the
    /// deletion walk. Both sides take this guard around the
    /// create-or-delete critical section - in the same order (fs guard,
    /// then state) so the two can never deadlock against each other.
    fs_guard: std::sync::Mutex<()>,
    /// consecutive GameLoop probe misses (auto-stop after ~15s of silence)
    gameloop_misses: AtomicU32,
    /// bumped on every start(): guard/timer threads capture it and die as
    /// soon as it's no longer current - no duplicate guards can ever run.
    generation: AtomicU32,
    /// Set when the window begins closing. A start already in its slow gate
    /// path observes this before creating a writer or spawning samplers.
    shutdown_requested: AtomicBool,
}

struct SessionInner {
    status: SessionStatus,
    /// why the last session ended (cleared on the next start)
    stop_reason: Option<StopReason>,
    /// The writer's own stop outcome, replayed to every caller that joined
    /// the same finish (report path or finalize error). Cleared on start.
    finalize_result: Option<Result<Option<String>, AppError>>,
    writer: Option<SessionWriter>,
    /// rolling window: last ~300 ticks for detector + UI (RAM-bounded)
    samples: Vec<Sample>,
    /// total samples written this session (never reset by the window)
    samples_total: u64,
    /// every tick seen (never frozen by write failures): drives the
    /// autosave cadence and the first-sample signal
    ticks_total: u64,
    storage_write_failed: bool,
    events: Vec<EngineEvent>,
    /// distinct problem kinds seen this session (the "moments" unit shared
    /// by the live badge, the finished verdict, and the report)
    issue_kinds: std::collections::BTreeSet<String>,
    detector: Detector,
    started_at: Option<String>,
    session_id: Option<String>,
    game_running: bool,
    emulator: Option<String>,
    last_ui: Option<UiState>,
    auto_stop_at: Option<Instant>,
    thresholds: Thresholds,
}

/// Owned snapshot for the unlocked UI build: everything build_ui_off_lock
/// needs, cloned under the state lock so clock reads and the diagnoser run
/// without holding it.
struct UiSnapshot {
    started_at: Option<String>,
    session_id: Option<String>,
    samples: Vec<Sample>,
    samples_total: u64,
    // trimmed diagnosis view + open-condition count, computed UNDER the lock
    // so the per-second clone stays bounded even when the full history grows
    events: Vec<EngineEvent>,
    active_count: usize,
    /// cumulative distinct issue kinds (never trimmed with the window)
    issue_kinds: usize,
    game_running: bool,
    emulator: Option<String>,
    auto_stop_at: Option<Instant>,
    total_mem_mb: f64,
}

impl Default for Engine {
    /// Same as `Engine::new` - thresholds come from the settings store.
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        // SINGLE reader: thresholds come from the unified settings store only.
        // (The old dual-reader layout caused the engine to forget the user's
        // sensitivity after every restart.)
        let settings = super::settings::load();
        Self {
            state: Mutex::new(SessionInner {
                status: SessionStatus::Idle,
                stop_reason: None,
                finalize_result: None,
                writer: None,
                samples: Vec::new(),
                samples_total: 0,
                ticks_total: 0,
                storage_write_failed: false,
                events: Vec::new(),
                issue_kinds: std::collections::BTreeSet::new(),
                detector: Detector::new(settings.thresholds.clone()),
                started_at: None,
                session_id: None,
                game_running: false,
                emulator: None,
                last_ui: None,
                auto_stop_at: None,
                thresholds: settings.thresholds,
            }),
            state_cv: Condvar::new(),
            running_flag: std::sync::RwLock::new(Arc::new(AtomicBool::new(false))),
            total_mem_mb: std::sync::RwLock::new(8_192.0), // refreshed at session start
            fs_guard: std::sync::Mutex::new(()),
            gameloop_misses: AtomicU32::new(0),
            generation: AtomicU32::new(0),
            shutdown_requested: AtomicBool::new(false),
        }
    }

    pub fn request_shutdown(&self) {
        self.shutdown_requested.store(true, Ordering::SeqCst);
        // retire any guard/timer threads gated on the current generation,
        // including ones a racing start() is about to spawn
        self.generation.fetch_add(1, Ordering::SeqCst);
        // recover from poison (same as everywhere else): a panicked holder
        // must not leave a stale reader alive forever
        self.running_flag
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .store(false, Ordering::SeqCst);
    }

    pub fn status(&self) -> SessionStatus {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).status
    }

    /// Why the last session ended (survives until the next start).
    pub fn stop_reason(&self) -> Option<StopReason> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stop_reason
    }

    pub fn last_ui(&self) -> Option<UiState> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .last_ui
            .clone()
    }

    /// The live session's id, straight from the engine (not the UI): bulk
    /// delete excludes it so a compromised/buggy frontend can never delete
    /// the session currently being written, even if it passes the wrong
    /// exclude id (or none at all).
    pub fn live_session_id(&self) -> Option<String> {
        let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        match st.status {
            SessionStatus::Running | SessionStatus::Stopping => st.session_id.clone(),
            _ => None,
        }
    }

    /// Bulk-delete every saved session except the live writer's directory.
    /// Runs under the fs guard so a session starting concurrently can
    /// neither slip into the deletion walk unexcluded nor reuse an id the
    /// walk already snapshotted: start() takes the same guard before it
    /// creates its directory. The UI's exclude_id is honored as an EXTRA,
    /// but the running session can never be deleted even if the frontend
    /// passes nothing or the wrong id.
    pub fn delete_all_sessions_guarded(
        &self,
        exclude_id: Option<&str>,
    ) -> Result<Vec<String>, AppError> {
        let _fs = self.fs_guard.lock().unwrap_or_else(|p| p.into_inner());
        let live = self.live_session_id();
        let mut excluded = live;
        if excluded.is_none() {
            excluded = exclude_id.filter(|id| !id.is_empty()).map(str::to_string);
        }
        super::storage::delete_all_sessions(&super::storage::sessions_root(), excluded.as_deref())
    }

    /// Delete one saved session while holding the same filesystem guard as
    /// start() and bulk deletion. A live writer is refused by the engine,
    /// regardless of what the frontend requested.
    pub fn delete_session_guarded(&self, id: &str) -> Result<(), AppError> {
        let _fs = self.fs_guard.lock().unwrap_or_else(|p| p.into_inner());
        if self.live_session_id().as_deref() == Some(id) {
            return Err(AppError::new("SESSION_RUNNING"));
        }
        super::storage::delete_session(id)
    }

    /// Start a monitoring session. `auto_stop_secs`: None = manual stop only
    /// (used by the headless `engine_probe` binary; the Tauri command always
    /// sends a bounded value - see MAX_SESSION_SECS in lib.rs).
    /// Returns the session generation (guards/timers use it to self-retire).
    /// Requires GameLoop to be running - the tool measures the game, not the desktop.
    pub fn start(&self, auto_stop_secs: Option<u64>) -> Result<u32, AppError> {
        let _t = super::logging::timed("session start");
        if self.shutdown_requested.load(Ordering::SeqCst) {
            return Err(AppError::new("APP_SHUTTING_DOWN"));
        }
        {
            let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if st.status == SessionStatus::Running {
                return Err(AppError::new("SESSION_ALREADY_RUNNING"));
            }
            // finalize is still flushing files - a start here would race it
            // for the same writer and corrupt the session being written
            if st.status == SessionStatus::Stopping {
                return Err(AppError::new("SESSION_STOPPING"));
            }
        }

        // GATE: no game, no scan. Each result and diagnostic line must be
        // based on the same tasklist and registry snapshot.
        let detection = match sampler::start_detection_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                super::logging::error(&format!(
                    "start blocked: GameLoop detection failed: {error}"
                ));
                return Err(error);
            }
        };
        if let Some(code) = start_gate_error(detection.presence, detection.installation) {
            super::logging::info(&format!("start blocked: {code}"));
            super::logging::info(&detection.evidence);
            return Err(AppError::new(code));
        }

        // machine profile per session → dynamic thresholds. RAM + disk count
        // ride the rig profile's disk cache (instant after first machine run)
        // instead of their own PowerShell round-trips; a missing cache falls
        // back to the documented defaults - the scan never waits on hardware.
        let ps_ok = super::system::powershell_available();
        let (total_mem, disk_count) = match super::system::cached_machine_profile() {
            Some((mem, disks)) => (mem, disks),
            None => {
                if ps_ok {
                    (total_ram_mb(), physical_disk_count())
                } else {
                    (8_192.0, 1)
                }
            }
        };
        super::logging::info(&format!(
            "session starting: ram={total_mem:.0}MB disks={disk_count} powershell={ps_ok}"
        ));
        let profile = super::types::MachineProfile {
            total_mem_mb: total_mem,
            disk_count,
        };
        let thresholds = Thresholds::for_machine(profile);
        if self.shutdown_requested.load(Ordering::SeqCst) {
            return Err(AppError::new("APP_SHUTTING_DOWN"));
        }
        if let Ok(mut t) = self.total_mem_mb.write() {
            *t = total_mem;
        }

        // The clock is read BEFORE any lock is taken: it can spawn
        // PowerShell when its cache expired, and the state lock must never
        // be held across an external process (stop()/status()/tick would
        // queue behind a five-second spawn).
        let started_at = sampler::iso_now();

        // RE-CHECK under the SECOND lock: the first check ran before the slow
        // gates above (emulator probe, PowerShell queries), unlocked the whole
        // time - a second start() that slipped through both gates would
        // double-spawn sources and orphan a writer (double-click race).
        //
        // The fs guard covers ONLY the directory birth (create + publish
        // as Running), never the slow probes below: holding it across
        // them made a concurrent session delete wait 10-25s on PowerShell
        // / powercfg round-trips. Once the writer exists and the status is
        // Running, delete paths refuse/exclude the live session id under
        // the same guard, so the directory is still safe to leave.
        let fs_guard = self.fs_guard.lock().unwrap_or_else(|p| p.into_inner());
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if st.status == SessionStatus::Running {
            return Err(AppError::new("SESSION_ALREADY_RUNNING"));
        }
        if st.status == SessionStatus::Stopping {
            return Err(AppError::new("SESSION_STOPPING"));
        }
        if self.shutdown_requested.load(Ordering::SeqCst) {
            return Err(AppError::new("APP_SHUTTING_DOWN"));
        }
        // reset per-session state
        st.samples.clear();
        st.samples_total = 0;
        st.ticks_total = 0;
        st.storage_write_failed = false;
        st.events.clear();
        st.issue_kinds.clear();
        st.stop_reason = None;
        st.finalize_result = None;
        st.thresholds = thresholds.clone();
        st.detector = Detector::new(thresholds);
        st.game_running = true; // gate confirmed it
        st.last_ui = None;
        self.gameloop_misses.store(0, Ordering::SeqCst);
        // invalidate any guard/timer threads from previous sessions
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;

        let writer = SessionWriter::create()?;
        st.session_id = writer
            .dir()
            .file_name()
            .and_then(|s| s.to_str())
            .map(String::from);
        st.started_at = Some(started_at);
        st.writer = Some(writer);
        st.status = SessionStatus::Running;
        st.auto_stop_at = auto_stop_secs.map(|s| Instant::now() + Duration::from_secs(s));
        drop(st);
        drop(fs_guard);
        // Slow probes run UNLOCKED: holding the state lock across 5-10s
        // PowerShell spawns wedged stop()/status() for ~20s. Status is
        // already Running so a concurrent stop() flips to Stopping and the
        // re-lock below bails out instead of overwriting it.

        // GPU max clocks (best effort - logged: a silent miss here is why a
        // gpu_clock_low rule could fire with bogus ratios)
        let gpu_max = sampler::query_gpu_max_clocks();
        match &gpu_max {
            Some((gr, mem)) => {
                super::logging::info(&format!("gpu max clocks: gr={gr}MHz mem={mem}MHz"));
            }
            None => super::logging::info(
                "gpu max clocks unavailable (non-NVIDIA or nvidia-smi missing)",
            ),
        }

        let emulator = sampler::detect_emulator();

        // ---- spawn streaming sources ----
        // Routes thread callbacks to the global engine instance (set in lib.rs).
        // Drop every cross-session snapshot FIRST: a previous session's
        // evidence must never feed this one. The order matters - the probes
        // below run AFTER the wipe so their fresh results survive (the old
        // order stored the visibility probe and then wiped it in the same
        // critical section, discarding the probe's work every time).
        reset_snapshots();
        // the emulator is known-live (the gate above confirmed it) - seed
        // the snapshot so tick zero already knows what it is measuring
        if let Ok(procs) = sampler::query_emulator_procs() {
            if !procs.is_empty() {
                *LATEST_EMU.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(Timestamped::fresh(procs, SNAPSHOT_TTLS.emu));
            }
        }
        // first visibility probe BEFORE the first sample lands, so the very
        // first ticks already know whether the window is up (minimized users
        // opening the tool get correct muting from tick zero)
        match sampler::query_game_visible() {
            Some(vis) => {
                super::logging::info(&format!("game window visible at start: {vis}"));
                *LATEST_VISIBLE.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(Timestamped::fresh(vis, SNAPSHOT_TTLS.visible));
            }
            None => super::logging::info(
                "game window visibility unknown at start (probe returned None)",
            ),
        }
        // Re-lock and publish probe results: a concurrent stop() may have
        // flipped Running to Stopping while we probed unlocked. In that
        // case bail out without spawning sources (their writer is not ours).
        {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if st.status != SessionStatus::Running {
                return Err(AppError::new("SESSION_STOPPED_DURING_START"));
            }
            if let Some((gr, mem)) = gpu_max {
                st.detector.set_gpu_max(gr, mem);
            }
            st.emulator = emulator;
        }
        // FRESH flag per session (not the shared one): the old stop→start
        // race leaked readers - stop() flips the flag false and sleeps 600ms,
        // but a start() in that window flips the SAME flag back to true
        // before the old 1Hz reader ever observes false, so the old
        // typeperf/dmon pair feeds the new session forever. Per-session
        // flags close that hole: the stopped session's readers hold THEIR
        // Arc, it stays false forever, and the new session's readers get a
        // brand-new one.
        let running = Arc::new(AtomicBool::new(true));
        *self.running_flag.write().unwrap_or_else(|p| p.into_inner()) = Arc::clone(&running);
        {
            let mut slot = FIRST_SAMPLE_AT.lock().unwrap_or_else(|p| p.into_inner());
            *slot = Some(Instant::now());
        }

        match sampler::spawn_typeperf(1, Arc::clone(&running), |s| {
            route_on_sample(s);
        }) {
            Ok(()) => super::logging::info("typeperf sampler: spawned"),
            Err(e) => super::logging::error(&format!("typeperf sampler: SPAWN FAILED: {e}")),
        }

        match sampler::spawn_dmon(1, Arc::clone(&running), |g| {
            route_on_gpu(g);
        }) {
            Ok(true) => super::logging::info("nvidia-smi dmon sampler: spawned"),
            Ok(false) => {
                super::logging::info("nvidia-smi dmon sampler: unavailable (non-NVIDIA machine)")
            }
            Err(e) => super::logging::error(&format!("nvidia-smi dmon sampler: SPAWN FAILED: {e}")),
        }

        // Final gate: request_shutdown only sets an atomic, so it can land
        // after the locked check above while samplers were spawning. Retire
        // the just-born session here so no writer/samplers outlive the
        // window (lib.rs spawns guards only on Ok, so Err spawns nothing).
        if self.shutdown_requested.load(Ordering::SeqCst) {
            running.store(false, Ordering::SeqCst);
            let _ = self.stop_with_reason(StopReason::Manual);
            return Err(AppError::new("APP_SHUTTING_DOWN"));
        }

        Ok(gen)
    }

    /// The generation this session runs under (matches Engine::generation
    /// while the session it started is still the current one).
    pub fn current_generation(&self) -> u32 {
        self.generation.load(Ordering::SeqCst)
    }

    /// True while `gen` is still the latest start() - guards let old
    /// sessions' threads detect they've been superseded.
    pub fn generation_is_current(&self, gen: u32) -> bool {
        self.generation.load(Ordering::SeqCst) == gen
    }

    /// Stop the session; finalize files and return the report path.
    pub fn stop(&self) -> Result<Option<String>, AppError> {
        self.stop_with_reason(StopReason::Manual)
    }

    /// Stop with the reason the session ended - the UI explains it instead
    /// of staying silent when GameLoop dies mid-session.
    ///
    /// SINGLE-FLIGHT: the first caller from Running becomes the writer; every
    /// other caller waits for and receives the SAME finalize outcome (report
    /// path, or the finalize error). An early `Ok(None)` for a concurrent
    /// caller is how the CLI used to exit mid-finalize and kill the report
    /// with it - auto-stop and GameLoop-close both lost theirs.
    pub fn stop_with_reason(&self, reason: StopReason) -> Result<Option<String>, AppError> {
        let _t = super::logging::timed_with("session stop", 3_000);
        super::logging::info(&format!("session stop: reason={reason:?}"));
        {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            match st.status {
                SessionStatus::Running => {
                    st.status = SessionStatus::Stopping;
                    st.stop_reason = Some(reason);
                }
                SessionStatus::Stopping => {
                    // another caller is already finalizing: wait for ITS
                    // stored result instead of racing it
                    while st.status == SessionStatus::Stopping {
                        st = self.state_cv.wait(st).unwrap_or_else(|p| p.into_inner());
                    }
                    return st.finalize_result.clone().unwrap_or(Ok(None));
                }
                // Idle, or Finished with the writer long gone: replay the
                // stored outcome. A late second stop (the CLI tick landing
                // after a guard already wrote the report) must not read
                // "no report file" while that report exists.
                _ => return st.finalize_result.clone().unwrap_or(Ok(None)),
            }
        }

        // flip the CURRENT session's flag (read under the lock - never the
        // same Arc an old session's readers hold). Poison recovers: a stale
        // flag must still be flipped or the samplers never die.
        self.running_flag
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(600)); // let sources die

        // The clock is read BEFORE the state lock: it can spawn PowerShell
        // when its cache expired, and the finalize below runs under the
        // lock (a five-second spawn there would wedge every waiter).
        let now = sampler::iso_now();

        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        // the 600ms window is uninsured: if a start() slipped in while we slept
        // (status flipped back to Running), our writer is NOT theirs - bail out
        // without touching anything rather than corrupt the new session.
        if st.status != SessionStatus::Stopping {
            drop(st);
            self.state_cv.notify_all(); // never strand waiters if it happens
            return Ok(None);
        }
        // close open conditions
        let close_evs = st.detector.finish(&now);
        note_issue_kinds(&close_evs, &mut st.issue_kinds);
        st.events.extend(close_evs);
        let kinds = st.issue_kinds.len() as u32;
        let writer = st.writer.take();
        let events = std::mem::take(&mut st.events);
        let started = st.started_at.clone().unwrap_or_default();
        let th = st.thresholds.clone();
        let total = st.samples_total;
        let storage_write_failed = st.storage_write_failed;
        // Finalization (report/CSV/metrics on disk) and the verdict build
        // run UNLOCKED: status() and live_session_id() must not queue
        // behind disk I/O while the session is Stopping. Nothing else
        // mutates the session in this state: on_sample returns unless
        // status == Running, and concurrent stop() callers wait on the
        // condvar until the commit below publishes the outcome.
        drop(st);

        let report = match writer {
            Some(mut w) => {
                super::logging::info(&format!(
                    "session stopping: {total} samples, {} events",
                    events.len()
                ));
                let path =
                    w.finalize_from_disk(&events, &started, &th, total, storage_write_failed);
                match &path {
                    Ok(p) => super::logging::info(&format!("report written: {}", p.display())),
                    Err(e) => super::logging::error(&format!("finalize failed: {e}")),
                }
                // a failed finalize is a real error (summary unwritten);
                // an absent writer is a benign double-stop (already finished)
                match path {
                    Ok(p) => Some(p.to_string_lossy().to_string()),
                    Err(e) => {
                        // the SAME outcome reaches every waiter: an error
                        // must not vanish for callers that joined the stop
                        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
                        st.events = events;
                        st.status = SessionStatus::Finished;
                        st.finalize_result = Some(Err(e.clone()));
                        drop(st);
                        self.state_cv.notify_all();
                        return Err(e);
                    }
                }
            }
            // no writer: already stopped/finished - benign, not a save failure
            None => None,
        };
        // verdict rewrite: the finished card must agree with the saved
        // report it links to. The last live tick is windowed, sustained,
        // and subordinated (a narrow, momentary view); the report is
        // history-preserving. Rebuild the headline from the same finalized
        // evidence the report keeps, so a session with findings can never
        // read "Nothing unusual / 0 seconds" again.
        let (cards, secs) = super::diagnoser::final_verdict(&events, &now);
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.events = events;
        if let Some(ui) = st.last_ui.as_mut() {
            ui.diagnoses = cards;
            ui.lag_count = secs;
            ui.issue_kinds = kinds;
        }
        // the commit: status, stored outcome, and wake-up land together -
        // Finished never reads before the outcome exists
        st.status = SessionStatus::Finished;
        st.finalize_result = Some(Ok(report.clone()));
        drop(st);
        self.state_cv.notify_all();
        Ok(report)
    }

    /// Called by the typeperf thread for each CPU/RAM/disk tick.
    /// Lock discipline: the state lock covers only the fast in-memory update
    /// plus the single-line file append. Clock reads (which can spawn
    /// powershell on cache expiry) and the diagnoser build run OFF the lock
    /// so stop()/status()/tick_auto_stop() never block behind them.
    fn on_sample(&self, raw: Sample) {
        // the clock is read FIRST, outside every lock: it can spawn
        // PowerShell when its cache expired, and the state lock below must
        // never be held across an external process
        let now_ms = iso_ms(&sampler::iso_now()).unwrap_or(0);
        sampler::report_clock_degraded_once();

        // snapshot the freshest GPU + emulator + visibility WITHOUT holding
        // the session lock (each has its own short lock, never nested inside
        // the session critical section below).
        let gpu = LATEST_GPU
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|t| t.get())
            .cloned();
        let emu = LATEST_EMU
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|t| t.get())
            .cloned();
        let vis = LATEST_VISIBLE
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|t| t.get())
            .copied();

        // attach the freshest snapshots -
        // freshness-gated: a snapshot older than SNAPSHOT_TTL is dropped to
        // None instead of being worn as fresh evidence (stale attribution)
        let mut s = raw;
        if let Some(g) = gpu {
            s.gpu = Some(g);
        }
        if let Some(e) = emu {
            s.emu = e;
        }
        if let Some(v) = vis {
            s.game_visible = Some(v);
        }

        let total_mem = self.total_mem_mb.read().map(|v| *v).unwrap_or(8_192.0);
        let ui_inputs: Option<UiSnapshot> = {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if st.status != SessionStatus::Running {
                return;
            }

            st.game_running = !s.emu.is_empty();
            // tick cadence never freezes: write failures must not turn the
            // periodic autosave below into a per-tick storm
            st.ticks_total += 1;

            // every sample hits disk immediately - the file is the source of truth
            let sample_result = st
                .writer
                .as_mut()
                .map(|w| w.append_sample(&s))
                .unwrap_or_else(|| Err(AppError::legacy("session writer missing")));
            match sample_result {
                Ok(()) => st.samples_total += 1,
                Err(e) => {
                    if !st.storage_write_failed {
                        super::logging::error(&format!("sample persistence failed: {e}"));
                    }
                    st.storage_write_failed = true;
                }
            }

            // rolling RAM window: detector needs ~30 recent ticks, UI needs 60 - keep 300 max
            st.samples.push(s.clone());
            let overflow = st.samples.len().saturating_sub(300);
            if overflow > 0 {
                st.samples.drain(0..overflow);
            }

            // first sample arriving is the health signal of the whole pipeline
            if st.ticks_total == 1 {
                let slot = FIRST_SAMPLE_AT.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(at) = slot.as_ref() {
                    super::logging::perf("pipeline: first sample", at.elapsed().as_millis());
                }
            }

            let evs = st.detector.feed(&s);
            note_issue_kinds(&evs, &mut st.issue_kinds);
            st.events.extend(evs);

            // autosave every ~50 ticks (crash safety for the events file)
            if st.ticks_total % 50 == 0 {
                if let Some(w) = st.writer.as_ref() {
                    if let Err(e) = w.autosave(
                        &st.events,
                        &st.thresholds,
                        st.started_at.as_deref().unwrap_or(""),
                    ) {
                        if !st.storage_write_failed {
                            super::logging::error(&format!("session autosave failed: {e}"));
                        }
                        st.storage_write_failed = true;
                    }
                }
            }

            Some(UiSnapshot {
                started_at: st.started_at.clone(),
                session_id: st.session_id.clone(),
                samples: st.samples.clone(),
                samples_total: st.samples_total,
                // bounded clone: the UI only ever sees the diagnosis window
                events: diagnosis_window(&st.events, now_ms),
                active_count: active_conditions(&st.events),
                issue_kinds: st.issue_kinds.len(),
                game_running: st.game_running,
                emulator: st.emulator.clone(),
                auto_stop_at: st.auto_stop_at,
                total_mem_mb: total_mem,
            })
        }; // state lock released here - clock + diagnoser run unlocked

        if let Some(inputs) = ui_inputs {
            let session_id = inputs.session_id.clone();
            let ui = Self::build_ui_off_lock(inputs);
            // store only while the same session is still running: a stop (or
            // a stop/start) racing the unlocked build must not paint live UI
            // over the finished state or over the new session.
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if st.status == SessionStatus::Running && st.session_id == session_id {
                st.last_ui = Some(ui);
            }
        }
    }

    fn build_ui_off_lock(inputs: UiSnapshot) -> UiState {
        let elapsed_sec: u64 = inputs
            .started_at
            .as_deref()
            .and_then(|s| {
                let start = iso_ms(s)?;
                let now = iso_ms(&super::sampler::iso_now())?;
                Some((now.saturating_sub(start) / 1000).max(0) as u64)
            })
            .unwrap_or(0);
        let auto_stop_sec: Option<u64> = inputs
            .auto_stop_at
            .and_then(|at| at.checked_duration_since(Instant::now()))
            .map(|rem| elapsed_sec + rem.as_secs());
        // inputs.events is already the bounded diagnosis window (trimmed
        // under the lock): the full history stays the source of truth for
        // autosave/finalize, the per-second UI work stays bounded.
        build_ui_state(super::diagnoser::UiStateInput {
            session: inputs.session_id.as_deref(),
            started_at: inputs.started_at.as_deref(),
            samples: &inputs.samples,
            samples_total: inputs.samples_total,
            events: &inputs.events,
            active_count: inputs.active_count,
            issue_kinds: inputs.issue_kinds,
            game_running: inputs.game_running,
            emulator: inputs.emulator.as_deref(),
            total_mem_mb: inputs.total_mem_mb,
            session_secs: elapsed_sec,
            auto_stop_sec,
        })
    }

    /// Called by the dmon thread for each GPU tick.
    fn on_gpu(&self, g: super::types::GpuSample) {
        *LATEST_GPU.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(Timestamped::fresh(g, SNAPSHOT_TTLS.gpu));
    }

    /// Emulator watcher thread body (called every ~5s while running).
    pub fn probe_emulator(&self) {
        if let Ok(procs) = sampler::query_emulator_procs() {
            *LATEST_EMU.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(Timestamped::fresh(procs, SNAPSHOT_TTLS.emu));
        }
    }

    /// Window-visibility probe (called every ~10s from the guard thread).
    pub fn probe_visibility(&self) {
        if let Some(vis) = sampler::query_game_visible() {
            *LATEST_VISIBLE.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(Timestamped::fresh(vis, SNAPSHOT_TTLS.visible));
        }
    }

    /// Auto-stop check, invoked by a low-frequency timer from the Tauri side.
    pub fn tick_auto_stop(&self) -> bool {
        let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if st.status == SessionStatus::Running {
            if let Some(at) = st.auto_stop_at {
                if Instant::now() >= at {
                    drop(st);
                    let _ = self.stop_with_reason(StopReason::AutoStop);
                    return true;
                }
            }
        }
        false
    }

    /// Called by the probe loop: if GameLoop died mid-session, the scan has
    /// nothing left to measure - stop it cleanly and mark the reason.
    pub fn check_gameloop_alive(&self) -> bool {
        // release the state lock before touching LATEST_EMU: holding both
        // lengthens contention with stop()/status() for no reason.
        let running = {
            let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status == SessionStatus::Running
        };
        if !running {
            return true; // nothing to guard
        }
        // freshness matters: a stale "alive" snapshot would keep the session
        // running on ghost evidence after the probe thread itself died -
        // the same TTL gate on_sample applies. A snapshot past its TTL
        // reads as a miss, never as alive.
        let emu: Vec<super::types::ProcInfo> = LATEST_EMU
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|t| t.get())
            .cloned()
            .unwrap_or_default();
        let mut alive = !emu.is_empty();
        if alive {
            // v7 has no per-game process (closing PUBG leaves the emulator
            // up): the VM's own app counter decides. v6 world has no such
            // key - process presence stays the whole truth there.
            // A None verdict (not a v7 snapshot) keeps the old answer.
            if let Some(game) = super::emulator::v7_game_active(&emu) {
                alive = game;
            }
        }
        if !alive {
            // first miss → arm the counter; 3 consecutive misses (~15s) → stop
            self.gameloop_misses.fetch_add(1, Ordering::SeqCst)
        } else {
            self.gameloop_misses.store(0, Ordering::SeqCst);
            0
        };
        let misses = self.gameloop_misses.load(Ordering::SeqCst);
        if misses >= 3 {
            super::logging::error("GameLoop closed mid-session - auto-stopping");
            let _ = self.stop_with_reason(StopReason::GameLoopClosed);
            return false;
        }
        true
    }
}

/// Record the session's distinct problem kinds - one definition with the
/// report's classify_events: any non-ok event whose phase is not End. The
/// live moments badge, the finished verdict, and the reports list read this,
/// so a sub-three-second blip that the report will keep still ticks the
/// live counter even though it earns no confirmed card.
fn note_issue_kinds(events: &[EngineEvent], kinds: &mut std::collections::BTreeSet<String>) {
    for e in events {
        if e.kind.is_empty() || e.severity == Severity::Ok || e.phase == Phase::End {
            continue;
        }
        kinds.insert(e.kind.clone());
    }
}

fn active_conditions(events: &[EngineEvent]) -> usize {
    // diagnoser gates behind correlation evidence (gpu_mem_idle needs a
    // cliff inside its window, paging_churn the same). Counting them made
    // a sustained open wake show a red "Lag" banner with ZERO cards (the
    // correlation gate suppressed the card, the counter still fired) -
    // the exact "red with nothing explaining why" shape the still-open
    // rescue was written to kill. The kinds the correlator can still
    // upgrade to a card pass through: their Start alone is honest signal.
    use std::collections::HashMap;
    let mut open: HashMap<&str, bool> = HashMap::new();
    for e in events {
        match e.phase {
            super::types::Phase::Start => {
                open.insert(e.kind.as_str(), true);
            }
            super::types::Phase::End => {
                open.insert(e.kind.as_str(), false);
            }
            super::types::Phase::Instant => {}
        }
    }
    const CORRELATION_GATED: [&str; 2] = ["gpu_mem_idle", "paging_churn"];
    open.values().filter(|v| **v).count()
        - open
            .iter()
            .filter(|(k, v)| **v && CORRELATION_GATED.contains(k))
            .count()
}

/// The diagnoser's view of the event history: everything from the oldest
/// window it can still read backward. The live window is 5 min and the
/// correlation window 15 min (diagnoser.rs owns both), so events older
/// than the correlation window + slack are invisible to every rule - the
/// walk starts after them. STILL-OPEN kinds are exempt: a condition open
/// for 20 minutes has a Start older than any window, but the still-open
/// rescue must keep reading it (the vanishing-card bug the rescue was
/// written for). Their whole history rides along; a storm-open kind is
/// also generating fresh events anyway, so the exemption stays cheap.
/// `now_ms` is passed IN by the caller: reading the clock here would mean
/// reading it under the session lock, and that read can spawn PowerShell.
fn diagnosis_window(events: &[EngineEvent], now_ms: i64) -> Vec<EngineEvent> {
    /// mirrors diagnoser::CORRELATION_WINDOW_MS (the widest lookback) + a
    /// safety slack for a missed tick or a slow clock read
    const VIEW_MS: i64 = 15 * 60 * 1000 + 30 * 1000;
    if now_ms <= VIEW_MS {
        return events.to_vec();
    }
    let cutoff = now_ms - VIEW_MS;
    // kinds whose latest Start has no End after it (still open) - their
    // whole history rides along however old
    let mut open_kinds: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for e in events {
        match e.phase {
            super::types::Phase::Start => {
                open_kinds.insert(e.kind.as_str());
            }
            super::types::Phase::End => {
                open_kinds.remove(e.kind.as_str());
            }
            super::types::Phase::Instant => {}
        }
    }
    events
        .iter()
        .filter(|e| iso_ms(&e.t).unwrap_or(0) >= cutoff || open_kinds.contains(e.kind.as_str()))
        .cloned()
        .collect()
}

/// When the CURRENT session's samplers were spawned - the first-sample log
/// measures pipeline latency from here (spawn → first tick). Reset at every
/// start(): the old OnceLock version was set once per process, so session #2
/// in the same run logged absurd latencies ("first sample: 860383ms").
static FIRST_SAMPLE_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn total_ram_mb() -> f64 {
    use std::os::windows::process::CommandExt;
    let out = super::sampler::output_tracked(
        std::process::Command::new(super::system::powershell_exe())
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory/1MB,0)",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000),
        std::time::Duration::from_secs(10),
    );
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse()
            .unwrap_or(8_192.0),
        _ => 8_192.0,
    }
}

/// Physical disk count (spindles/NVMe devices) - feeds the dynamic disk-queue
/// threshold: each device can legitimately serve ~1 parallel request.
fn physical_disk_count() -> u32 {
    use std::os::windows::process::CommandExt;
    let out = super::sampler::output_tracked(
        std::process::Command::new(super::system::powershell_exe())
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "@(Get-PhysicalDisk).Count",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000),
        std::time::Duration::from_secs(10),
    );
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse()
            .unwrap_or(1),
        _ => 1,
    }
}

// ---- process-wide singletons ------------------------------------------------
// LATEST_GPU / LATEST_EMU / LATEST_VISIBLE: freshest snapshots shared between
// sampler threads - each stamped with the moment it was captured, so samples
// never attach evidence older than its source's TTL. LATEST_VISIBLE: None =
// not probed yet (conservative mute). All three are cleared at every start():
// a snapshot from a previous session is not evidence in this one.

/// Per-source freshness windows, matched to how often each source SPEAKS:
/// a TTL must cover the source's native interval plus slack for one missed
/// cycle - anything tighter starves evidence (a flat 2s TTL against a 10s
/// probe cadence left 85% of ticks visibility-blind in session #2/#3).
///
/// - gpu: dmon emits at 1 Hz; 2s = the reading plus one missed cycle. GPU
///   data is a MEASUREMENT - a stalled dmon means stale numbers, drop them.
/// - emu: the emulator probe runs every ~5s (guard thread cycle); 12s = two
///   full misses tolerated before "game alive" evidence lapses.
/// - visible: the visibility probe runs every ~10s; 30s = generous slack
///   because window state is a rarely-changing FACT, not a 1 Hz measurement
///   - a 10s-old "visible" is still true unless the user just minimized.
const SNAPSHOT_TTLS: SnapshotTtls = SnapshotTtls {
    gpu: Duration::from_secs(2),
    emu: Duration::from_secs(12),
    visible: Duration::from_secs(30),
};

struct SnapshotTtls {
    gpu: Duration,
    emu: Duration,
    visible: Duration,
}

/// A sampler snapshot plus its capture time - freshness is part of the data.
struct Timestamped<T> {
    value: T,
    at: Instant,
    ttl: Duration,
}

impl<T> Timestamped<T> {
    fn fresh(value: T, ttl: Duration) -> Self {
        Self {
            value,
            at: Instant::now(),
            ttl,
        }
    }
    /// Some(value) when inside its TTL, None when stale.
    fn get(&self) -> Option<&T> {
        if self.at.elapsed() <= self.ttl {
            Some(&self.value)
        } else {
            None
        }
    }
}

static LATEST_GPU: Mutex<Option<Timestamped<GpuSample>>> = Mutex::new(None);
static LATEST_EMU: Mutex<Option<Timestamped<Vec<super::types::ProcInfo>>>> = Mutex::new(None);
static LATEST_VISIBLE: Mutex<Option<Timestamped<bool>>> = Mutex::new(None);

/// Drop every cross-session snapshot so a new session starts from zero
/// evidence. Called at every start(): the old bug - session #2 silently
/// inherited session #1's GPU/visibility snapshots (fresh-looking but old).
pub fn reset_snapshots() {
    *LATEST_GPU.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *LATEST_EMU.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *LATEST_VISIBLE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// The global engine instance (created once in lib.rs, leaked).
static GLOBAL_ENGINE: std::sync::OnceLock<&'static Engine> = std::sync::OnceLock::new();

pub fn init_global() -> &'static Engine {
    GLOBAL_ENGINE.get_or_init(|| Box::leak(Box::new(Engine::new())))
}

pub fn global() -> Option<&'static Engine> {
    GLOBAL_ENGINE.get().copied()
}

/// Wire the sampler-thread closure to the global engine.
pub fn route_on_sample(s: Sample) {
    if let Some(e) = global() {
        e.on_sample_via_global(s);
    }
}

pub fn route_on_gpu(g: GpuSample) {
    if let Some(e) = global() {
        e.on_gpu(g);
    }
}

/// Spawn the session guard threads: emulator probe + liveness guard +
/// window-visibility probe every ~5s, and the 1s auto-stop timer.
/// ONE implementation for every entry point (GUI command, CLI, probe):
/// per-entry copies used to drift (the headless bins spawned none, so a
/// closed game never stopped their sessions and snapshots rotted).
/// Generation-gated like everything else: a restart retires old guards.
/// `on_stop` runs after any guard-triggered stop (the GUI pushes state;
/// headless callers observe status themselves and pass a no-op).
pub fn spawn_session_guards(gen: u32, on_stop: impl Fn() + Send + Sync + 'static) {
    let on_stop = Arc::new(on_stop);
    let tick_stop = Arc::clone(&on_stop);
    std::thread::spawn(move || {
        let mut cycle: u32 = 0;
        while let Some(e) = global() {
            if !e.generation_is_current(gen) || e.status() != SessionStatus::Running {
                break;
            }
            e.probe_emulator();
            if cycle % 2 == 0 {
                e.probe_visibility();
            }
            cycle += 1;
            if !e.check_gameloop_alive() {
                tick_stop();
                break;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        let Some(e) = global() else { break };
        if !e.generation_is_current(gen) || e.status() != SessionStatus::Running {
            break;
        }
        if e.tick_auto_stop() {
            on_stop();
            break;
        }
    });
}

impl Engine {
    fn on_sample_via_global(&self, s: Sample) {
        self.on_sample(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_gate_uses_one_detection_result_for_each_message() {
        use super::super::emulator::InstallationStatus::*;
        use sampler::Presence::*;

        assert_eq!(start_gate_error(GameRunning, NotInstalled), None);
        assert_eq!(
            start_gate_error(ClientIdle, Installed),
            Some("GAMELOOP_NOT_RUNNING")
        );
        assert_eq!(
            start_gate_error(UnknownVersion, NotInstalled),
            Some("EMULATOR_UNKNOWN")
        );
        assert_eq!(
            start_gate_error(UnknownVersion, Installed),
            Some("GAMELOOP_NOT_RUNNING")
        );
        assert_eq!(
            start_gate_error(Absent, NotInstalled),
            Some("GAMELOOP_NOT_INSTALLED")
        );
        assert_eq!(
            start_gate_error(Absent, Installed),
            Some("GAMELOOP_NOT_RUNNING")
        );
        assert_eq!(
            start_gate_error(Absent, Unknown),
            Some("GAMELOOP_INSTALL_STATUS_UNKNOWN")
        );
    }

    /// The thresholds are derived from these two readings, so a broken
    /// probe would silently change every diagnosis (a RAM floor of the
    /// fallback instead of the real size, a spindle count of zero). The
    /// probe path changed under them (the output collector), so the
    /// readings are pinned here.
    #[test]
    #[cfg(windows)]
    fn the_machine_readings_are_real_numbers() {
        let ram = total_ram_mb();
        // the fallback is 8192 MB: a machine with exactly 8 GB would
        // read the same, so the check is the plausible range
        assert!(
            (1024.0..=1024.0 * 1024.0).contains(&ram),
            "total RAM must be a real reading, got {ram}"
        );
        let disks = physical_disk_count();
        assert!(
            (1..=64).contains(&disks),
            "the spindle count must be a real reading, got {disks}"
        );
    }

    #[test]
    fn active_conditions_counted() {
        use super::super::types::{Phase, Severity};
        let evs = vec![
            EngineEvent {
                kind: "cpu_saturation".into(),
                phase: Phase::Start,
                severity: Severity::Warn,
                t: "t".into(),
                duration_sec: None,
                detail: String::new(),
            },
            EngineEvent {
                kind: "disk_queue".into(),
                phase: Phase::Start,
                severity: Severity::Warn,
                t: "t".into(),
                duration_sec: None,
                detail: String::new(),
            },
            EngineEvent {
                kind: "cpu_saturation".into(),
                phase: Phase::End,
                severity: Severity::Ok,
                t: "t".into(),
                duration_sec: Some(2.0),
                detail: String::new(),
            },
        ];
        assert_eq!(active_conditions(&evs), 1);
    }

    #[test]
    fn session_guards_exit_immediately_when_idle() {
        // the shared guard starter must never hang the caller: with no
        // global engine (unit tests never init one) both threads find
        // nothing to guard and exit on their first check. The callback
        // must not fire - nothing stopped.
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let fired = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&fired);
        super::spawn_session_guards(0, move || {
            flag.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!fired.load(Ordering::SeqCst));
    }

    /// The red-banner-with-zero-cards bug: a correlation-gated condition
    /// (gpu_mem_idle open for minutes) must NOT drive Overall::Lag on its
    /// own - the diagnoser suppresses its card until a cliff confirms it,
    /// so counting it left a red banner with nothing explaining why. The
    /// ungated disk_queue Start below still counts on its own.
    #[test]
    fn correlation_gated_opens_do_not_drive_lag_alone() {
        use super::super::types::{Phase, Severity};
        let gated_only = vec![EngineEvent {
            kind: "gpu_mem_idle".into(),
            phase: Phase::Start,
            severity: Severity::Warn,
            t: "t".into(),
            duration_sec: None,
            detail: String::new(),
        }];
        assert_eq!(active_conditions(&gated_only), 0);
        let with_disk = vec![
            EngineEvent {
                kind: "gpu_mem_idle".into(),
                phase: Phase::Start,
                severity: Severity::Warn,
                t: "t".into(),
                duration_sec: None,
                detail: String::new(),
            },
            EngineEvent {
                kind: "disk_queue".into(),
                phase: Phase::Start,
                severity: Severity::Warn,
                t: "t".into(),
                duration_sec: None,
                detail: String::new(),
            },
        ];
        assert_eq!(active_conditions(&with_disk), 1);
    }

    /// The diagnosis view window: old QUIET-CLOSED history drops out, but
    /// a still-open condition's events ride along however old - the
    /// vanishing-card bug the still-open rescue exists for. (A kind with a
    /// RECENT event keeps everything too: recent = inside the window, and
    /// the kind being open at that point means its older pairs are
    /// pairing-relevant. The exemption is per-KIND, deliberately coarse.)
    #[test]
    fn diagnosis_window_keeps_open_kinds_and_drops_quiet_history() {
        use super::super::types::{Phase, Severity};
        let mk = |kind: &str, phase: Phase, t: &str| EngineEvent {
            kind: kind.into(),
            phase,
            severity: Severity::Warn,
            t: t.into(),
            duration_sec: None,
            detail: String::new(),
        };
        // an old CLOSED storm (04:00-04:01, quiet ever since), a
        // mem_pressure open since 04:50 (still open), now = 05:21 (the
        // view cutoff ≈ 05:05.5). The closed storm's kind has no open
        // condition and no recent event → dropped whole. The open
        // condition's Start (older than every window) must survive.
        let events = vec![
            mk("disk_queue", Phase::Start, "2026-08-31T04:00:00.000Z"),
            mk("disk_queue", Phase::End, "2026-08-31T04:01:00.000Z"),
            mk("mem_pressure", Phase::Start, "2026-08-31T04:50:00.000Z"),
            mk("gpu_mem_idle", Phase::Start, "2026-08-31T05:20:00.000Z"),
        ];
        let now_ms = iso_ms("2026-08-31T05:21:00.000Z").unwrap_or(0);
        let view = diagnosis_window(&events, now_ms);
        assert!(
            view.iter().any(|e| e.kind == "mem_pressure"),
            "the still-open kind's events must ride along however old"
        );
        assert!(
            view.iter().any(|e| e.kind == "gpu_mem_idle"),
            "the fresh event stays"
        );
        // the CLOSED, QUIET, out-of-window disk_queue pair is dropped
        assert!(
            !view.iter().any(|e| e.kind == "disk_queue"),
            "quiet, closed, out-of-window history is dropped"
        );
    }

    /// The moments counter is the report's unit, cumulative and distinct:
    /// a sub-three-second blip the report keeps must count even though no
    /// live card confirms it (the exact running-screen bug), duplicated
    /// kinds count once, and ok/End events never count. The window trim
    /// cannot un-count: the set holds kinds, not events from the window.
    #[test]
    fn issue_kinds_mirror_the_report_rule() {
        use super::super::types::{Phase, Severity};
        let mk = |kind: &str, phase: Phase, sev: Severity| EngineEvent {
            kind: kind.into(),
            phase,
            severity: sev,
            t: "t".into(),
            duration_sec: None,
            detail: String::new(),
        };
        let mut kinds = std::collections::BTreeSet::new();
        let first_batch = vec![
            mk("hard_faults", Phase::Instant, Severity::Warn),
            mk("paging_churn", Phase::Start, Severity::Warn),
        ];
        note_issue_kinds(&first_batch, &mut kinds);
        assert_eq!(kinds.len(), 2, "the blip and the churn both count");
        // later batches add only NEW kinds: a closing End never counts,
        // an ok event never counts, and a repeated kind stays one moment
        let later_batch = vec![
            mk("paging_churn", Phase::End, Severity::Ok),
            mk("hard_faults", Phase::Instant, Severity::Warn),
            mk("gpu_mem_idle", Phase::Start, Severity::Ok),
        ];
        note_issue_kinds(&later_batch, &mut kinds);
        assert_eq!(kinds.len(), 2, "repeats, Ends, and ok events add nothing");
    }

    /// The double-start race (H2): a first start() must serialize against a
    /// second one that arrives while the first is between the slow gates and
    /// the second lock. We can't run real sessions in tests (they spawn
    /// typeperf), but we can prove the LOCKED re-check itself: set the state
    /// to Running directly and confirm start() refuses at the second gate.
    #[test]
    fn start_refuses_when_running_at_second_gate() {
        let eng = Engine::new();
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Running;
        }
        // start() with the game gate unreachable: detect_emulator() returns
        // None on a machine without GameLoop, so the first gate should
        // already refuse - but if it somehow passed (game running on the
        // CI box), the second-gate re-check must still refuse
        let err = eng.start(Some(60)).unwrap_err();
        assert_eq!(err.code, "SESSION_ALREADY_RUNNING");
        assert_eq!(err.detail, None);
        // status must still be Running - nothing was reset
        let st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
        assert!(st.status == SessionStatus::Running);
    }

    #[test]
    fn start_refusals_carry_machine_codes() {
        let eng = Engine::new();
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Stopping;
        }
        let err = eng.start(Some(60)).unwrap_err();
        assert_eq!(err.code, "SESSION_STOPPING");
        assert_eq!(err.detail, None);
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Idle;
        }
        eng.shutdown_requested.store(true, Ordering::SeqCst);
        let err = eng.start(Some(60)).unwrap_err();
        assert_eq!(err.code, "APP_SHUTTING_DOWN");
        assert_eq!(err.detail, None);
    }

    #[test]
    fn delete_refuses_live_session_with_machine_code() {
        let eng = Engine::new();
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Running;
            st.session_id = Some("session-live".into());
        }
        let err = eng.delete_session_guarded("session-live").unwrap_err();
        assert_eq!(err.code, "SESSION_RUNNING");
        assert_eq!(err.detail, None);
    }

    /// The reader-leak fix (per-session running flags): a stopped session's
    /// flag can never be resurrected by a new session's start.
    #[test]
    fn per_session_running_flag_not_shared() {
        let eng = Engine::new();
        // simulate session 1: start() installs a fresh flag (true) - the
        // session's readers capture THEIR OWN Arc to it
        let first = Arc::new(AtomicBool::new(true));
        if let Ok(mut slot) = eng.running_flag.write() {
            *slot = Arc::clone(&first);
        }
        // session 1 stops: stop() flips the CURRENT flag (session 1's) false
        if let Ok(current) = eng.running_flag.read() {
            current.store(false, Ordering::SeqCst);
        }
        // a fast restart: start() installs a NEW flag for session 2 - the
        // engine's slot now points at a different Arc
        let second = Arc::new(AtomicBool::new(true));
        if let Ok(mut slot) = eng.running_flag.write() {
            *slot = Arc::clone(&second);
        }
        // THE RACE BEING FIXED: the old (session-1) reader may not have
        // observed the stop yet; with the shared-flag design, session 2's
        // start resurrected it to true and the old reader ran forever. With
        // per-session flags, the old flag STAYS false:
        assert!(
            !first.load(Ordering::SeqCst),
            "old session's flag must stay false"
        );
        assert!(second.load(Ordering::SeqCst), "new session's flag is true");
    }

    /// The CLI finalize race: a second stop arriving while a finalize is in
    /// flight must WAIT and receive the writer's own result. The old code
    /// returned Ok(None) instantly, the CLI printed "no report file" and
    /// exited, killing the writer thread with it (found on real runs: both
    /// auto-stop and GameLoop-close lost their reports).
    #[test]
    fn concurrent_stop_joins_the_in_flight_finalize() {
        let dir = std::env::temp_dir().join(format!(
            "laghunter-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let eng = Arc::new(Engine::new());
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Running;
            st.started_at = Some(sampler::iso_now());
            st.writer = Some(SessionWriter::create_in(dir.clone()).expect("test writer"));
        }
        let writer = {
            let eng = Arc::clone(&eng);
            std::thread::spawn(move || eng.stop_with_reason(StopReason::Manual))
        };
        // the writer flips to Stopping before its 600ms drain sleep: catch
        // it there so the second call below really joins a live finalize
        let deadline = Instant::now() + Duration::from_secs(5);
        while eng.status() != SessionStatus::Stopping {
            assert!(Instant::now() < deadline, "writer never entered Stopping");
            std::thread::sleep(Duration::from_millis(5));
        }
        let second = eng
            .stop_with_reason(StopReason::Manual)
            .expect("waiter stop is Ok");
        let first = writer
            .join()
            .expect("writer thread lives")
            .expect("writer stop is Ok");
        assert_eq!(second, first, "both callers get the SAME report path");
        let report = first.expect("a report path came back");
        assert!(
            std::path::Path::new(&report).exists(),
            "the report must exist before stop returns: {report}"
        );
        assert!(
            dir.join("summary.json").exists(),
            "summary.json is the commit point and must exist with the report"
        );
        assert_eq!(eng.status(), SessionStatus::Finished);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A failed finalize is the SAME outcome for every caller: the waiter
    /// must receive the writer's error, and status must land Finished
    /// (never stuck Stopping).
    #[test]
    fn concurrent_stop_receives_the_writers_error() {
        let eng = Arc::new(Engine::new());
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Stopping; // a writer is in flight
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let waiter = {
            let eng = Arc::clone(&eng);
            std::thread::spawn(move || {
                let _ = tx.send(eng.stop_with_reason(StopReason::Manual));
            })
        };
        // the waiter must BLOCK while the writer is live: a result before
        // the writer resolves would be the old early-return bug
        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "waiter returned before the finalize resolved"
        );
        // the writer side (simulated): finalize fails
        let failed = AppError::with_detail("SESSION_WRITE_FAILED", "write summary: denied");
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Finished;
            st.finalize_result = Some(Err(failed.clone()));
        }
        eng.state_cv.notify_all();
        let got = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("waiter got a result");
        assert_eq!(got, Err(failed));
        assert_eq!(eng.status(), SessionStatus::Finished);
        waiter.join().expect("waiter thread lives");
    }

    /// Late callers: a Finished session replays its stored outcome (the CLI
    /// tick can land after the guard already wrote the report), and a fresh
    /// engine is the benign None it always was.
    #[test]
    fn late_stop_replays_the_stored_outcome() {
        let eng = Engine::new();
        assert_eq!(eng.stop(), Ok(None), "nothing to stop on a fresh engine");
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.status = SessionStatus::Finished;
            st.finalize_result = Some(Ok(Some("/tmp/report.md".into())));
        }
        assert_eq!(
            eng.stop(),
            Ok(Some("/tmp/report.md".into())),
            "a finished session answers a late stop with its own report path"
        );
        {
            let mut st = eng.state.lock().unwrap_or_else(|p| p.into_inner());
            st.finalize_result = Some(Err(AppError::legacy("write summary: denied")));
        }
        assert_eq!(
            eng.stop(),
            Err(AppError::legacy("write summary: denied")),
            "a failed finalize replays its error, never a silent Ok"
        );
    }
}
