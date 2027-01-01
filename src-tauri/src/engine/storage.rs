// storage.rs - AppData layout, session files, settings persistence
// %LOCALAPPDATA%\LagHunter\
//   sessions\<id>\ {samples.jsonl, events.json, report.md, samples.csv}
//   settings.json

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::error::AppError;
use super::types::{iso_ms, EngineEvent, Sample, Thresholds};

pub fn app_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        // LOCALAPPDATA is always set on Windows; a missing value must never
        // land writes in the current directory (often read-only or the wrong
        // drive). Fall back to the OS temp dir, still under our own folder.
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("LagHunter")
}

pub fn sessions_root() -> PathBuf {
    app_dir().join("sessions")
}

/// Ensure the sessions root exists at boot. It is born with the first
/// session otherwise, so a fresh user who somehow reaches an "open the
/// sessions folder" affordance before any scan (or a user who deleted
/// the folder by hand while old reports are still listed) hits a
/// missing-path error instead of an empty folder. One cheap mkdir.
pub fn ensure_sessions_root() {
    let _ = fs::create_dir_all(sessions_root());
}

/// Crash-safe file write: readers either see the previous complete file
/// or the new complete file, never a truncated half-write. This matters
/// because the Reports list reads `events.json`/`summary.json` while a
/// running session's autosave rewrites them on a timer.
pub(crate) fn write_file_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("laghunter-tmp");
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

/// Hard bound for trusted-but-tinkerable local JSON (mirrors the network
/// MAX_METADATA_BYTES in update.rs): a hand-planted multi-GB summary or
/// events file must read as missing, never as an OOM that aborts the app.
pub(crate) const MAX_LOCAL_META_BYTES: u64 = 2 * 1024 * 1024;

/// Bounded file read: None when missing, oversized, or unreadable.
/// Every session/settings/history reader goes through this so no single
/// planted file can exhaust memory (panic=abort would kill the app).
/// TOCTOU-safe: the cap is enforced DURING the read via take(), not by a
/// prior metadata check (a file growing between stat and read can't bypass).
/// Public because the CLI bin shares this bound with the engine.
pub fn read_limited(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    let mut limited = file.take(MAX_LOCAL_META_BYTES + 1);
    let mut buf = String::new();
    limited.read_to_string(&mut buf).ok()?;
    if buf.len() as u64 > MAX_LOCAL_META_BYTES {
        return None;
    }
    Some(buf)
}

/// Create a new session directory named by local time: session-YYYY-MM-DD_HHMMSS
/// (local = wall-clock time on the user's machine, DST-aware).
/// Second-resolution ids collide when a stop+start lands inside the same
/// wall-clock second - the id must stay SORTABLE (it is the list ordering
/// AND carries the date), so a collision takes a monotonic -2, -3, ...
/// suffix instead of waiting for the next second (which could land the new
/// session BEFORE its true start time).
pub fn new_session_dir() -> Result<(String, PathBuf), AppError> {
    let base_id = session_id_from(&super::sampler::iso_now());
    let root = sessions_root();
    // the root may not exist yet (first run): create it once, then use
    // atomic create_dir per session so two writers (GUI + CLI) can never
    // claim the same id (exists()+create_dir_all was a TOCTOU: both could
    // see "free" then share a dir while File::create truncated samples).
    fs::create_dir_all(&root)
        .map_err(|e| AppError::legacy(format!("cannot create sessions root: {e}")))?;
    claim_session_dir(&root, &base_id)
}

/// Pure-ish claim step (testable): atomically claim base_id or the next
/// -N suffix inside an existing root. create_dir fails on existing, so the
/// check-and-create is one syscall, never a TOCTOU window.
fn claim_session_dir(root: &Path, base_id: &str) -> Result<(String, PathBuf), AppError> {
    let mut id = base_id.to_string();
    let mut n = 2;
    loop {
        let dir = root.join(&id);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                id = format!("{base_id}-{n}");
                n += 1;
                // bound the suffix walk: a pathological folder with
                // thousands of collisions must fail, never loop forever
                if n > 10000 {
                    return Err(AppError::legacy("too many session collisions"));
                }
            }
            Err(e) => {
                return Err(AppError::legacy(format!("cannot create session dir: {e}")));
            }
        }
    }
}

fn session_id_from(iso: &str) -> String {
    // 2026-08-31T00:19:52.123Z -> session-2026-08-31_001952
    let date = iso.get(0..10).unwrap_or("unknown");
    let time = iso.get(11..19).unwrap_or("000000").replace(':', "");
    format!("session-{date}_{time}")
}

/// Display date from a session id (`session-YYYY-MM-DD_HHMMSS`).
/// Byte slicing would panic on multi-byte names (and this app builds
/// with panic=abort), so every cut is a char-boundary-safe `.get`.
/// Anything unexpected reads as the id itself, never a blank. Pure.
fn session_id_date(id: &str) -> String {
    id.strip_prefix("session-")
        .map(|s| {
            let d = s.get(0..10).unwrap_or(s);
            let t = s.get(11..17).unwrap_or("000000");
            let hh = t.get(0..2).unwrap_or("00");
            let mm = t.get(2..4).unwrap_or("00");
            format!("{d} {hh}:{mm}")
        })
        .unwrap_or_else(|| id.to_string())
}

pub struct SessionWriter {
    samples: fs::File,
    dir: PathBuf,
}

impl SessionWriter {
    pub fn create() -> Result<Self, AppError> {
        let (_id, dir) = new_session_dir()?;
        let samples = fs::File::create(dir.join("samples.jsonl"))
            .map_err(|e| AppError::legacy(format!("cannot create samples file: {e}")))?;
        Ok(Self { samples, dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Test-only writer rooted at an explicit directory: the real create()
    /// always claims a fresh dir under %LOCALAPPDATA%, and unit tests must
    /// never write into the user's sessions folder.
    #[cfg(test)]
    pub(crate) fn create_in(dir: PathBuf) -> Result<Self, AppError> {
        fs::create_dir_all(&dir)
            .map_err(|e| AppError::legacy(format!("cannot create test dir: {e}")))?;
        let samples = fs::File::create(dir.join("samples.jsonl"))
            .map_err(|e| AppError::legacy(format!("cannot create samples file: {e}")))?;
        Ok(Self { samples, dir })
    }

    pub fn append_sample(&mut self, s: &Sample) -> Result<(), AppError> {
        let line = serde_json::to_string(s)
            .map_err(|e| AppError::legacy(format!("serialize sample: {e}")))?;
        writeln!(self.samples, "{line}").map_err(|e| AppError::legacy(format!("write sample: {e}")))
    }

    pub fn flush(&mut self) -> Result<(), AppError> {
        self.samples
            .flush()
            .map_err(|e| AppError::legacy(format!("flush samples: {e}")))
    }

    /// Autosafe: rewrite events + summary-lite periodically so a crash never loses data.
    pub fn autosave(
        &self,
        events: &[EngineEvent],
        thresholds: &Thresholds,
        started_at: &str,
    ) -> Result<(), AppError> {
        write_file_atomic(
            &self.dir.join("events.json"),
            serde_json::to_string_pretty(events)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|e| AppError::legacy(format!("autosave events: {e}")))?;
        let summary = serde_json::json!({
            "session": self.dir.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "startedAt": started_at,
            "partial": true,
            "thresholds": thresholds,
            "eventsCount": events.len(),
        });
        write_file_atomic(
            &self.dir.join("summary.json"),
            serde_json::to_string_pretty(&summary)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|e| AppError::legacy(format!("autosave summary: {e}")))?;
        Ok(())
    }

    /// Final write: events, summary, CSV, Markdown report.
    /// Reads samples back from the jsonl file (the RAM window may have trimmed them).
    /// Best-effort by design: a failing disk must still leave a listable
    /// partial session behind instead of an invisible directory the summary
    /// card points at. summary.json is the one hard requirement (the list
    /// and the reader both key off it); everything else degrades to the
    /// storageWriteFailed flag the outcome readers map to partial.
    pub fn finalize_from_disk(
        &mut self,
        events: &[EngineEvent],
        started_at: &str,
        thresholds: &Thresholds,
        samples_total: u64,
        storage_write_failed: bool,
    ) -> Result<PathBuf, AppError> {
        let _ = self.flush();

        // Stream samples from disk (never read_to_string the whole file):
        // a planted multi-GB jsonl must finalize as empty/partial, never
        // as an OOM that aborts the app. Cap: 32 MB or 200k samples.
        // The byte counter below (not the metadata pre-check) is the real
        // guard: the file can grow between stat and read (TOCTOU), so every
        // successfully parsed line accumulates its length and crossing the
        // cap discards everything and stops collecting (empty/partial out).
        let samples: Vec<Sample> = {
            use std::io::BufReader;
            const MAX_SAMPLE_BYTES: u64 = 32 * 1024 * 1024;
            const MAX_SAMPLES: usize = 200_000;
            let mut out = Vec::new();
            if let Ok(f) = fs::File::open(self.dir.join("samples.jsonl")) {
                let meta_len = f.metadata().map(|m| m.len()).unwrap_or(0);
                if meta_len <= MAX_SAMPLE_BYTES {
                    let mut reader = BufReader::new(f);
                    let mut line = String::new();
                    let mut parsed_bytes: u64 = 0;
                    loop {
                        match read_line_bounded(&mut reader, &mut line, 64 * 1024) {
                            Ok((0, _)) => break,
                            Ok((_, true)) => continue, // overlong line: skip it whole
                            Ok((_, false)) => {
                                if out.len() >= MAX_SAMPLES {
                                    break;
                                }
                                let t = line.trim();
                                if t.is_empty() {
                                    continue;
                                }
                                if let Ok(s) = serde_json::from_str(t) {
                                    parsed_bytes += t.len() as u64;
                                    if parsed_bytes > MAX_SAMPLE_BYTES {
                                        // TOCTOU growth: file was small at
                                        // stat but streamed past the cap -
                                        // drop everything, finalize empty.
                                        out.clear();
                                        break;
                                    }
                                    out.push(s);
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
            out
        };

        let mut failed = storage_write_failed;
        // events.json
        if write_file_atomic(
            &self.dir.join("events.json"),
            serde_json::to_string_pretty(events)
                .unwrap_or_default()
                .as_bytes(),
        )
        .is_err()
        {
            failed = true;
        }

        // samples.csv
        let mut csv = String::from("time,cpu_pct,proc_perf_pct,avail_mb,pages_in_ps,disk_queue,disk_busy_pct,gpu_sm_pct,gpu_clk_mhz,gpu_temp_c\n");
        for s in &samples {
            let g = s.gpu.as_ref();
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{}\n",
                s.t,
                fmt(s.cpu_total),
                fmt(s.proc_perf),
                fmt(s.avail_mb),
                fmt(s.pages_in),
                fmt(s.disk_queue),
                fmt(s.disk_busy_pct),
                fmt(g.and_then(|g| g.sm_pct)),
                fmt(g.and_then(|g| g.pclk)),
                fmt(g.and_then(|g| g.temp)),
            ));
        }
        if write_file_atomic(&self.dir.join("samples.csv"), csv.as_bytes()).is_err() {
            failed = true;
        }

        // report.md before the summary so the flag below covers every write
        let stats = SessionStats::from(&samples);
        let report = build_report(&stats, events, samples.len() as u64);
        let rp = self.dir.join("report.md");
        if write_file_atomic(&rp, report.as_bytes()).is_err() {
            failed = true;
        }

        // summary.json last: the commit point the list and reader key off
        let summary = serde_json::json!({
            "session": self.dir.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "startedAt": started_at,
            "endedAt": super::sampler::iso_now(),
            "durationSec": stats.duration_sec,
            "samplesCount": samples.len(),
            "samplesTotal": samples_total,
            "storageWriteFailed": failed,
            "thresholds": thresholds,
            "stats": {
                "cpuAvg": stats.cpu_avg, "cpuP95": stats.cpu_p95,
                "procPerfMin": stats.perf_min, "availMin": stats.avail_min,
                "gpuSmAvg": stats.gpu_sm_avg, "gpuTempMax": stats.gpu_temp_max,
                "backgroundPct": stats.background_pct,
            },
        });
        write_file_atomic(
            &self.dir.join("summary.json"),
            serde_json::to_string_pretty(&summary)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|e| AppError::legacy(format!("write summary: {e}")))?;
        Ok(rp)
    }
}

fn fmt(v: Option<f64>) -> String {
    match v {
        Some(v) => format!("{v:.1}"),
        None => String::new(),
    }
}

pub struct SessionStats {
    pub duration_sec: u64,
    pub cpu_avg: Option<f64>,
    pub cpu_p95: Option<f64>,
    pub perf_min: Option<f64>,
    pub avail_min: Option<f64>,
    pub gpu_sm_avg: Option<f64>,
    pub gpu_temp_max: Option<f64>,
    /// % of samples where the game window was NOT visible (0 = always up).
    /// None = the field wasn't recorded (sessions from older versions).
    pub background_pct: Option<f64>,
}

impl SessionStats {
    pub fn from(samples: &[Sample]) -> Self {
        let mut cpus = samples
            .iter()
            .filter_map(|s| s.cpu_total)
            .collect::<Vec<_>>();
        // NaN-safe ordering: a "NaN" string CAN parse as f64 out of a typeperf
        // CSV field, and partial_cmp on NaN is None - with panic="abort" that
        // single bad line would kill the whole app and take the session with
        // it. Equal-comparison on unorderable pairs keeps the sort total.
        cpus.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        // p95 by nearest-rank: ceil(0.95·n) − 1 clamped to the data. The
        // old floor-index form returned the MAXIMUM for any n ≤ 20 (index
        // (n·0.95) % n = n−1) and overstated "CPU p95" in short sessions.
        let p95 = |v: &mut Vec<f64>| {
            if v.is_empty() {
                return None;
            }
            let rank = ((v.len() as f64 * 0.95).ceil() as usize).clamp(1, v.len());
            v.get(rank - 1).copied()
        };
        let avg = |v: &[f64]| {
            if v.is_empty() {
                None
            } else {
                Some(v.iter().sum::<f64>() / v.len() as f64)
            }
        };

        let perfs: Vec<f64> = samples.iter().filter_map(|s| s.proc_perf).collect();
        let avails: Vec<f64> = samples.iter().filter_map(|s| s.avail_mb).collect();
        let sms: Vec<f64> = samples
            .iter()
            .filter_map(|s| s.gpu.as_ref().and_then(|g| g.sm_pct))
            .collect();
        let temps: Vec<f64> = samples
            .iter()
            .filter_map(|s| s.gpu.as_ref().and_then(|g| g.temp))
            .collect();

        let duration_sec = samples
            .first()
            .zip(samples.last())
            .and_then(|(a, b)| {
                let (Some(x), Some(y)) = (iso_ms(&a.t), iso_ms(&b.t)) else {
                    return None;
                };
                Some((y.saturating_sub(x) / 1000).max(0) as u64)
            })
            .unwrap_or(0);

        // window-visibility share: only over samples that carry the field
        // (older sessions parse without it → None → the report says nothing)
        let vis: Vec<bool> = samples.iter().filter_map(|s| s.game_visible).collect();
        let background_pct = if vis.is_empty() {
            None
        } else {
            Some(vis.iter().filter(|v| !**v).count() as f64 / vis.len() as f64 * 100.0)
        };

        Self {
            duration_sec,
            cpu_avg: avg(&cpus.clone()),
            cpu_p95: p95(&mut cpus),
            perf_min: perfs.iter().cloned().reduce(f64::min),
            avail_min: avails.iter().cloned().reduce(f64::min),
            gpu_sm_avg: avg(&sms),
            gpu_temp_max: temps.iter().cloned().reduce(f64::max),
            background_pct,
        }
    }
}

/// Markdown report, English, self-contained.
fn build_report(stats: &SessionStats, events: &[EngineEvent], n: u64) -> String {
    let mut md = String::new();
    md.push_str("# Lag Hunter Report\n\n");
    md.push_str(&format!("- Samples: {n}\n"));
    md.push_str(&format!("- Duration: {}s\n", stats.duration_sec));
    // honesty line: timestamps are wall-clock LOCAL time (the trailing Z is a
    // fixed-format artifact, not a UTC claim)
    md.push_str("- All times are your machine's local clock\n");
    if let Some(v) = stats.cpu_avg {
        md.push_str(&format!("- CPU avg: {v:.1}%\n"));
    }
    if let Some(v) = stats.cpu_p95 {
        md.push_str(&format!("- CPU p95: {v:.1}%\n"));
    }
    if let Some(v) = stats.perf_min {
        md.push_str(&format!("- Processor performance min: {v:.1}%\n"));
    }
    if let Some(v) = stats.avail_min {
        md.push_str(&format!("- Available RAM min: {v:.0} MB\n"));
    }
    if let Some(v) = stats.gpu_sm_avg {
        md.push_str(&format!("- GPU SM avg: {v:.1}%\n"));
    }
    if let Some(v) = stats.gpu_temp_max {
        md.push_str(&format!("- GPU temp max: {v:.0}C\n"));
    }
    // honesty line: a session spent mostly outside the game is not a match
    // report - say so instead of letting GPU numbers masquerade as gameplay
    if let Some(pct) = stats.background_pct {
        if pct >= 60.0 {
            md.push_str(&format!(
                "- Note: the game window was in the background for ~{pct:.0}% of this session - results may not reflect a real match.\n"
            ));
        }
    }
    md.push_str("\n## Events\n\n");
    if events.is_empty() {
        md.push_str("No notable events captured.\n");
    } else {
        md.push_str(
            "| Time | Type | Severity | Phase | Duration | Detail |\n|---|---|---|---|---|---|\n",
        );
        for e in events.iter().take(200) {
            md.push_str(&format!(
                "| {} | {} | {} | {:?} | {} | {} |\n",
                // .get, not slicing: a malformed timestamp from a future
                // producer must never panic the app (panic = abort here)
                e.t.get(11..19).unwrap_or(&e.t),
                e.kind,
                e.severity.as_str(),
                e.phase,
                e.duration_sec
                    .map(|d| format!("{d:.0}s"))
                    .unwrap_or_else(|| "-".into()),
                e.detail.replace('|', "/"),
            ));
        }
        // never silently truncate: the full log stays in events.json
        if events.len() > 200 {
            md.push_str(&format!(
                "\n_Showing the first 200 of {} events - see events.json for the full list._\n",
                events.len()
            ));
        }
    }
    md
}

/// Read one line into `buf` with a hard byte cap, draining any remainder
/// of an overlong line straight from the buffered stream. Returns
/// `(total_bytes_in_line, truncated)`; `Ok(0)` at EOF. This is the
/// streaming-safe replacement for `read_line`: a planted multi-GB line
/// with no newline can no longer grow the String before the size check.
fn read_line_bounded<R: std::io::BufRead>(
    reader: &mut R,
    buf: &mut String,
    max_bytes: usize,
) -> std::io::Result<(usize, bool)> {
    use std::io::ErrorKind;
    buf.clear();
    let mut total = 0usize;
    let mut raw: Vec<u8> = Vec::new();
    let mut truncated = false;
    loop {
        let (done, consumed) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                break;
            }
            let consumed = match available.iter().position(|&b| b == b'\n') {
                Some(i) => i + 1,
                None => available.len(),
            };
            total += consumed;
            if raw.len() < max_bytes {
                let take = (max_bytes - raw.len()).min(consumed);
                raw.extend_from_slice(&available[..take]);
                if take < consumed {
                    truncated = true;
                }
            } else {
                truncated = true;
            }
            let done = available[..consumed].last() == Some(&b'\n');
            (done, consumed)
        };
        reader.consume(consumed);
        if done {
            break;
        }
    }
    if total == 0 {
        return Ok((0, false));
    }
    match String::from_utf8(raw) {
        Ok(s) => {
            *buf = s;
            Ok((total, truncated))
        }
        Err(e) if truncated => {
            // prefix cut a multi-byte scalar: callers skip overlong lines
            *buf = String::from_utf8_lossy(e.as_bytes()).into_owned();
            Ok((total, truncated))
        }
        Err(e) => Err(std::io::Error::new(ErrorKind::InvalidData, e.utf8_error())),
    }
}

/// Stream-count the samples file: `read_to_string` pulled the WHOLE file
/// into memory (tens of MB on long sessions) just to count lines, on
/// every Reports-list refresh. A buffered newline walk reads in chunks
/// and never holds the file (or an unbounded single line).
fn count_lines(path: &Path) -> u64 {
    use std::io::BufReader;
    let Ok(f) = fs::File::open(path) else {
        return 0;
    };
    let mut reader = BufReader::new(f);
    let mut count = 0u64;
    let mut line = String::new();
    loop {
        match read_line_bounded(&mut reader, &mut line, 64 * 1024) {
            Ok((0, _)) => break,
            Ok((_, _)) => {
                if !line.trim().is_empty() {
                    count += 1;
                }
            }
            Err(_) => break,
        }
    }
    count
}

/// All session dirs sorted by name (= chronological, newest last).
/// Foreign folder names (hand-planted, wrong shape) never enter the
/// list: readers below can assume the strict id shape.
pub fn list_sessions() -> Vec<String> {
    let Ok(rd) = fs::read_dir(sessions_root()) else {
        return vec![];
    };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|name| validate_session_id(name).is_ok())
        .collect();
    v.sort();
    v
}

/// One entry per saved session, for the Reports list.
/// A session is HIDDEN while it's still being written (no summary.json yet
/// and a fresh samples file updated in the last minute = scan in progress).
#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionEntry {
    pub id: String,
    /// local-formatted date string from the session id (e.g. "2026-08-31 00:19")
    pub date: String,
    pub duration_sec: u64,
    pub samples: u64,
    pub lag_spikes: u64,
    /// "clean" = nothing at all | "issues" = findings but no frame freeze | "laggy" = frame freezes | "partial" = crashed/incomplete
    pub outcome: String,
}

/// Session list with the numbers users care about. Newest first.
/// `live_id`: the session being written RIGHT NOW (from the engine, not
/// the filesystem) - hidden from the list whatever state its files are
/// in. The old heuristic (hide only when summary.json is missing) broke
/// at the first autosave (~50s in, summary.json appears with
/// partial:true) and the half-written session showed up as a
/// half-finished report.
pub fn session_entries(live_id: Option<&str>) -> Vec<SessionEntry> {
    let ids = list_sessions();
    let mut out: Vec<SessionEntry> = Vec::new();
    for id in ids {
        if Some(id.as_str()) == live_id {
            continue; // live session - not a report yet
        }
        let dir = sessions_root().join(&id);
        // legacy safety net for crashed runs: a session with no summary
        // whose samples were touched within the last minute is a run that
        // died mid-write - hide it until it is a minute old
        let summary_exists = dir.join("summary.json").is_file();
        if !summary_exists {
            if let Ok(meta) = fs::metadata(dir.join("samples.jsonl")) {
                if let Ok(modified) = meta.modified() {
                    if let Ok(age) = modified.elapsed() {
                        if age.as_secs() < 60 {
                            continue; // fresh corpse of a crashed run - not a report yet
                        }
                    }
                }
            }
        }
        // date from the id, boundary-safe for any local folder name
        let date = session_id_date(&id);
        // samples count from jsonl (streamed line count, no full parse)
        let samples = count_lines(&dir.join("samples.jsonl"));
        // summary numbers when finalized (bounded: a planted GB file
        // reads as missing, never as an OOM)
        let (duration, spikes, outcome) = match read_limited(&dir.join("summary.json")) {
            Some(text) => match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(v) => {
                    let partial = v.get("partial").and_then(|p| p.as_bool()).unwrap_or(false);
                    let write_failed = v
                        .get("storageWriteFailed")
                        .and_then(|w| w.as_bool())
                        .unwrap_or(false);
                    let dur = v.get("durationSec").and_then(|d| d.as_u64()).unwrap_or(0);
                    let (spikes, distinct_issues) = classify_events(&dir);
                    let outcome = if partial || write_failed {
                        "partial".to_string()
                    } else {
                        honest_outcome(spikes, distinct_issues)
                    };
                    (dur, spikes, outcome)
                }
                Err(_) => (0, 0, "partial".into()),
            },
            None => {
                let (spikes, _distinct_issues) = classify_events(&dir);
                // samples exist but no summary = crashed mid-session: NEVER call it clean
                let outcome = if samples == 0 {
                    "partial".to_string()
                } else if spikes > 0 {
                    "laggy".to_string()
                } else {
                    "partial".to_string()
                };
                (0, spikes, outcome)
            }
        };
        out.push(SessionEntry {
            id,
            date,
            duration_sec: duration,
            samples,
            lag_spikes: spikes,
            outcome,
        });
    }
    out.reverse(); // newest first
    out
}

/// Frame freezes + distinct issue kinds from a session's events.
/// Returns (lag_spikes, distinct_issue_kinds).
fn classify_events(dir: &Path) -> (u64, u64) {
    let Some(text) = read_limited(&dir.join("events.json")) else {
        return (0, 0);
    };
    let Ok(evs) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else {
        return (0, 0);
    };
    let mut spikes = 0u64;
    let mut kinds: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in &evs {
        let kind = e.get("kind").and_then(|k| k.as_str()).unwrap_or("");
        let sev = e.get("severity").and_then(|s| s.as_str()).unwrap_or("warn");
        let phase = e.get("phase").and_then(|p| p.as_str()).unwrap_or("");
        if sev == "ok" || kind.is_empty() {
            continue;
        }
        if kind.starts_with("gpu_activity_cliff") || kind == "spike" {
            spikes += 1;
        }
        if phase != "end" {
            kinds.insert(kind.to_string());
        }
    }
    (spikes, kinds.len() as u64)
}

/// Honest outcome: only "clean" when literally nothing happened.
fn honest_outcome(spikes: u64, distinct_issues: u64) -> String {
    if spikes > 0 {
        "laggy".into()
    } else if distinct_issues > 0 {
        "issues".into()
    } else {
        "clean".into()
    }
}

/// Strict session-id shape: session-YYYY-MM-DD_HHMMSS with an optional
/// -N collision suffix. Anything else (ADS colons, wildcards, spaces,
/// unicode, trailing dots, wrong lengths) is refused before touching
/// the filesystem. Pure.
fn validate_session_id(id: &str) -> Result<(), AppError> {
    if id.len() > 40 || !id.starts_with("session-") {
        return Err(AppError::legacy("invalid session id"));
    }
    let rest = &id["session-".len()..];
    // head is exactly date(10) + '_' + time(6); anything after must be
    // a -N collision suffix (the id stays sortable and chronological)
    if rest.len() < 17 {
        return Err(AppError::legacy("invalid session id"));
    }
    // `rest.len() >= 17` counts bytes, not chars: a multi-byte UTF-8
    // scalar can straddle byte 17, and `split_at` would panic on a
    // non-boundary (panic = "abort" in release). `get` refuses instead.
    let Some(head) = rest.get(..17) else {
        return Err(AppError::legacy("invalid session id"));
    };
    let suffix = &rest[17..];
    let b = head.as_bytes();
    // YYYY-MM-DD_HHMMSS
    for &i in &[4, 7] {
        if b[i] != b'-' {
            return Err(AppError::legacy("invalid session id"));
        }
    }
    if b[10] != b'_' {
        return Err(AppError::legacy("invalid session id"));
    }
    for (i, &c) in b.iter().enumerate() {
        if i == 4 || i == 7 || i == 10 {
            continue;
        }
        if !c.is_ascii_digit() {
            return Err(AppError::legacy("invalid session id"));
        }
    }
    if !suffix.is_empty() {
        if !suffix.starts_with('-') || suffix.len() < 2 || suffix.len() > 6 {
            return Err(AppError::legacy("invalid session id"));
        }
        if !suffix[1..].bytes().all(|c| c.is_ascii_digit()) {
            return Err(AppError::legacy("invalid session id"));
        }
    }
    Ok(())
}

/// One fail-closed session dir check: not a symlink/reparse point, is a
/// directory, and canonicalizes inside the sessions root. Called before
/// use AND again immediately before deletion so a swap after the first
/// check cannot turn the delete into a junction traversal.
fn validated_session_dir(dir: &Path, canonical_root: &Path) -> Result<PathBuf, AppError> {
    let meta = std::fs::symlink_metadata(dir).map_err(|_| AppError::legacy("session not found"))?;
    if meta.is_symlink() {
        return Err(AppError::legacy("session is a link, refusing"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(AppError::legacy("session is a link, refusing"));
        }
    }
    if !meta.is_dir() {
        return Err(AppError::legacy("session is not a directory"));
    }
    let canonical = dir
        .canonicalize()
        .map_err(|e| AppError::legacy(format!("session unreadable: {e}")))?;
    if !canonical.starts_with(canonical_root) {
        return Err(AppError::legacy("session escapes the app data folder"));
    }
    Ok(canonical)
}

/// Resolve a session dir fail-closed: strict id, not a symlink, and
/// canonicalized inside the sessions root (a planted junction pointing
/// at System32 must never be emptied by the Reports delete buttons).
fn checked_session_dir(id: &str) -> Result<PathBuf, AppError> {
    validate_session_id(id)?;
    let root = sessions_root();
    let dir = root.join(id);
    if std::fs::symlink_metadata(&dir).is_err() {
        return Err(AppError::legacy(format!("session not found: {id}")));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|e| AppError::legacy(format!("app data unavailable: {e}")))?;
    validated_session_dir(&dir, &canonical_root)
}

/// Delete a session directory (Reports page cleanup).
pub fn delete_session(id: &str) -> Result<(), AppError> {
    // refuse anything that doesn't look like a session id (path safety)
    let checked = checked_session_dir(id)?;
    let root = sessions_root();
    let canonical_root = root
        .canonicalize()
        .map_err(|e| AppError::legacy(format!("app data unavailable: {e}")))?;
    // fresh re-check right before removal; a directory swapped for a
    // junction while the first check ran is refused, never traversed
    let fresh = validated_session_dir(&root.join(id), &canonical_root)?;
    if fresh != checked {
        return Err(AppError::legacy("session changed during delete, refusing"));
    }
    fs::remove_dir_all(&fresh).map_err(|e| AppError::legacy(format!("cannot delete: {e}")))
}

/// Delete every saved session directory (bulk cleanup from Reports).
/// Only `session-*` directories are touched - anything else in the folder
/// (and anything failing the id guard) is left alone; a locked file skips
/// its session instead of aborting the whole run (the list refresh right
/// after shows what is really gone).
/// The live writer's directory is skipped when its id is passed: deleting
/// it mid-write would corrupt its report. The UI also disables the button
/// while a session runs - this is the second lock.
pub fn delete_all_sessions(root: &Path, exclude_id: Option<&str>) -> Result<Vec<String>, AppError> {
    let mut deleted = Vec::new();
    let Ok(rd) = fs::read_dir(root) else {
        return Ok(deleted);
    };
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for e in rd.flatten() {
        let name = e.file_name().to_str().unwrap_or("").to_string();
        if validate_session_id(&name).is_err() {
            continue;
        }
        if Some(name.as_str()) == exclude_id {
            continue;
        }
        let p = e.path();
        // same link + containment gate as single delete: a planted
        // junction must never be emptied by the bulk button either
        let Ok(canonical) = validated_session_dir(&p, &canonical_root) else {
            continue;
        };
        // fresh re-check right before removal (a swap after the first
        // check must not turn remove_dir_all into a junction traversal)
        match validated_session_dir(&p, &canonical_root) {
            Ok(fresh) if fresh == canonical => {}
            _ => continue,
        }
        if fs::remove_dir_all(&p).is_ok() {
            deleted.push(name);
        }
    }
    deleted.sort();
    Ok(deleted)
}

/// Full path of a session dir (for "open folder").
pub fn session_dir(id: &str) -> Result<String, AppError> {
    let dir = checked_session_dir(id)?;
    Ok(dir.to_string_lossy().to_string())
}

/// Background share from a session's summary (None for pre-visibility files).
fn stats_bg_pct(summary: &serde_json::Value) -> Option<f64> {
    summary.get("stats")?.get("backgroundPct")?.as_f64()
}

/// Friendly in-app report: human sections built from summary + events.
/// The UI renders this - same language and tone as the rest of the app.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FriendlyReport {
    pub id: String,
    pub date: String,
    pub duration_sec: u64,
    pub samples: u64,
    pub lag_spikes: u64,
    /// "clean" | "issues" | "laggy" | "partial" - honest outcome
    pub outcome: String,
    /// user-facing lines: key moments in plain language
    pub highlights: Vec<HighlightEntry>,
    /// metric summary facts: machine keys + raw numbers, the UI composes
    /// the sentence per language (same contract as highlights)
    pub metrics_summary: Vec<MetricEntry>,
    /// plain-language findings (one per distinct issue)
    pub findings: Vec<FriendlyFinding>,
    /// raw markdown file path (for "open externally")
    pub raw_path: String,
}

/// One metrics-summary fact: a machine key plus the measured number.
/// The UI owns the sentence (per language); the engine owns the fact.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MetricEntry {
    /// e.g. "cpuPeak" | "cpuPerfMin" | "ramFreeMin" | "gpuTempMax" | "gpuUsageAvg"
    pub key: String,
    pub value: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FriendlyFinding {
    /// machine key for UI translation (e.g. "disk_wait")
    pub key: String,
    /// English fallback text (UI translates via key when available)
    pub title: String,
    pub simple: String,
    pub fix: String,
    pub severity: String,
}

pub fn friendly_report(id: &str) -> Result<FriendlyReport, AppError> {
    let dir = checked_session_dir(id)?;
    Ok(friendly_report_in(&dir, id))
}

/// Report builder rooted at an explicit session dir (testable without
/// touching the real sessions folder). Missing or unreadable summary or
/// events files make the report partial: an absent file is incomplete
/// data, never evidence of a clean session.
fn friendly_report_in(dir: &Path, id: &str) -> FriendlyReport {
    let summary_parsed: Option<serde_json::Value> = read_limited(&dir.join("summary.json"))
        .as_deref()
        .and_then(|t| serde_json::from_str(t).ok());
    let summary_missing = summary_parsed.is_none();
    let summary = summary_parsed.unwrap_or_else(|| serde_json::json!({}));
    let events_parsed: Option<Vec<serde_json::Value>> = read_limited(&dir.join("events.json"))
        .as_deref()
        .and_then(|t| serde_json::from_str(t).ok());
    let events_missing = events_parsed.is_none();
    let events = events_parsed.unwrap_or_default();
    let samples = count_lines(&dir.join("samples.jsonl"));

    let duration = summary
        .get("durationSec")
        .and_then(|d| d.as_u64())
        .unwrap_or(0);
    let (spikes, distinct_issues) = classify_events(dir);
    let partial = summary
        .get("partial")
        .and_then(|p| p.as_bool())
        .unwrap_or(false);
    let write_failed = summary
        .get("storageWriteFailed")
        .and_then(|w| w.as_bool())
        .unwrap_or(false);
    let outcome = if partial || write_failed || summary_missing || events_missing {
        "partial".to_string()
    } else {
        honest_outcome(spikes, distinct_issues)
    };

    let date = session_id_date(id);

    // findings: map distinct event kinds to friendly copy (same copy as
    // diagnoser). The card severity follows the WORST event severity for
    // that kind: a crit event promotes the card to high like the live cards,
    // never the dictionary's default alone. Findings are ordered by that
    // final severity (high, then medium, then low), stable within a tier.
    let mut findings: Vec<FriendlyFinding> = Vec::new();
    let mut index_by_key: std::collections::HashMap<&'static str, usize> =
        std::collections::HashMap::new();
    for ev in &events {
        let kind = ev.get("kind").and_then(|k| k.as_str()).unwrap_or("");
        let sev = ev
            .get("severity")
            .and_then(|s| s.as_str())
            .unwrap_or("warn");
        if sev == "ok" || kind.is_empty() {
            continue;
        }
        let copy = finding_copy(kind);
        let kind_key = finding_key(kind);
        if let Some(&idx) = index_by_key.get(kind_key) {
            if sev == "crit" {
                findings[idx].severity = "high".to_string();
            }
            continue;
        }
        index_by_key.insert(kind_key, findings.len());
        findings.push(FriendlyFinding {
            key: kind_key.to_string(),
            title: copy.0.to_string(),
            simple: copy.1.to_string(),
            fix: copy.2.to_string(),
            severity: if sev == "crit" {
                "high".to_string()
            } else {
                copy.3.to_string()
            },
        });
    }
    findings.sort_by_key(|f| match f.severity.as_str() {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    });

    // highlights: known event facts only (kind + clock + duration) - the
    // UI composes the sentence in the user's language. Max 8, newest
    // last. Unknown kinds are skipped (a planted kind string never
    // reaches the UI verbatim); findings already map them to Other event.
    let mut highlights: Vec<HighlightEntry> = Vec::new();
    for ev in &events {
        let kind = ev.get("kind").and_then(|k| k.as_str()).unwrap_or("");
        if !is_known_highlight_kind(kind) {
            continue;
        }
        let sev = ev
            .get("severity")
            .and_then(|s| s.as_str())
            .unwrap_or("warn");
        let phase = ev.get("phase").and_then(|p| p.as_str()).unwrap_or("");
        if sev == "ok" || phase == "end" || phase == "End" {
            continue;
        }
        if highlights.len() >= 8 {
            break;
        }
        let t = ev.get("t").and_then(|t| t.as_str()).unwrap_or("");
        let clock = t.get(11..19).map(|s| s.to_string()).unwrap_or_default();
        let dur = ev.get("duration_sec").and_then(|d| d.as_f64());
        highlights.push(HighlightEntry {
            kind: kind.to_string(),
            clock,
            dur_sec: dur,
        });
    }
    if highlights.is_empty() {
        let k = if samples > 0 { "nothing" } else { "noSamples" };
        highlights.push(HighlightEntry {
            kind: k.into(),
            clock: String::new(),
            dur_sec: None,
        });
    }
    // honesty first: a session mostly outside the game opens the report with
    // the caveat, before any numbers get read as match data
    if let Some(pct) = stats_bg_pct(&summary) {
        if pct >= 60.0 {
            highlights.insert(
                0,
                HighlightEntry {
                    kind: "mostly_background".into(),
                    clock: String::new(),
                    dur_sec: None,
                },
            );
        }
    }

    // metrics summary from summary.json stats - machine keys + raw numbers,
    // the UI composes the sentence per language (the old English sentences
    // shipped verbatim into Arabic reports; keys follow the highlights
    // contract now)
    let stats = summary
        .get("stats")
        .cloned()
        .unwrap_or(serde_json::json!({}));
    let mut metrics_summary = Vec::new();
    if let Some(v) = stats.get("cpuP95").and_then(|v| v.as_f64()) {
        metrics_summary.push(MetricEntry {
            key: "cpuPeak".into(),
            value: v,
        });
    }
    if let Some(v) = stats.get("procPerfMin").and_then(|v| v.as_f64()) {
        if v < 90.0 {
            metrics_summary.push(MetricEntry {
                key: "cpuPerfMin".into(),
                value: v,
            });
        }
    }
    if let Some(v) = stats.get("availMin").and_then(|v| v.as_f64()) {
        metrics_summary.push(MetricEntry {
            key: "ramFreeMin".into(),
            value: v,
        });
    }
    if let Some(v) = stats.get("gpuTempMax").and_then(|v| v.as_f64()) {
        metrics_summary.push(MetricEntry {
            key: "gpuTempMax".into(),
            value: v,
        });
    }
    if let Some(v) = stats.get("gpuSmAvg").and_then(|v| v.as_f64()) {
        metrics_summary.push(MetricEntry {
            key: "gpuUsageAvg".into(),
            value: v,
        });
    }

    let raw_path = dir.join("report.md").to_string_lossy().to_string();

    FriendlyReport {
        id: id.to_string(),
        date,
        duration_sec: duration,
        samples,
        lag_spikes: spikes,
        outcome,
        highlights,
        metrics_summary,
        findings,
        raw_path,
    }
}

/// A report highlight: raw facts - the UI composes the sentence per language.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HighlightEntry {
    /// machine event kind (e.g. "disk_queue", "nothing", "noSamples")
    pub kind: String,
    /// HH:MM:SS clock from the sample, empty for summary entries
    pub clock: String,
    /// duration in seconds when known
    pub dur_sec: Option<f64>,
}

/// Allowlist for highlight kinds: only engine-known moments reach the UI.
/// Anything else (including a hand-planted string in events.json) is
/// skipped by the highlights loop. Pure.
fn is_known_highlight_kind(kind: &str) -> bool {
    matches!(
        kind,
        "disk_queue"
            | "disk_busy"
            | "hard_faults"
            | "cpu_saturation"
            | "cpu_throttle"
            | "mem_pressure"
            | "paging_churn"
            | "gpu_mem_idle"
            | "gpu_activity_cliff"
            | "gpu_activity_cliff_loaded"
            | "gpu_clock_low"
            | "gpu_temp"
            | "spike"
    )
}

/// Machine key for UI translation (mirrors the diagnoser dictionary keys).
/// Unknown engine kinds map to "" like the live path (diagnoser ignores
/// them; the report reader falls back to the English "Other event" copy
/// below instead of mislabeling them as GPU strain).
fn finding_key(kind: &str) -> &'static str {
    match kind {
        "disk_queue" | "disk_busy" | "hard_faults" => "disk_wait",
        "cpu_saturation" => "cpu_busy",
        "cpu_throttle" | "spike" => "cpu_throttle",
        "mem_pressure" => "mem_low",
        "paging_churn" => "paging_churn",
        "gpu_mem_idle" => "gpu_wake",
        "gpu_activity_cliff" => "scene_hitch",
        "gpu_activity_cliff_loaded" => "gpu_busy",
        "gpu_clock_low" | "gpu_temp" => "gpu_busy",
        _ => "",
    }
}

/// (key, title, simple, fix, severity) - SINGLE-SOURCED from the
/// diagnoser's dictionary: the saved report and the live cards can never
/// drift apart in wording again. Only the English fallback text flows
/// from here (the UI translates by key); `cause` is dropped, reports
/// don't carry it.
fn finding_copy(kind: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    let key = finding_key(kind);
    if let Some((title, simple, _cause, fix, sev)) = super::diagnoser::diagnosis_copy(key) {
        return (title, simple, fix, sev);
    }
    (
        "Other event",
        "Something unusual was captured in this session.",
        "Check the raw report for details.",
        "low",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_format() {
        let id = session_id_from("2026-08-31T00:19:52.123Z");
        assert_eq!(id, "session-2026-08-31_001952");
    }

    #[test]
    fn session_id_date_never_panics_on_foreign_names() {
        // a hand-planted folder with multi-byte chars must degrade to
        // readable text, never panic (panic=abort would kill the app)
        assert_eq!(
            session_id_date("session-2026-08-31_001952"),
            "2026-08-31 00:19"
        );
        let odd = session_id_date("session-中文-2026-08-31_001952");
        assert!(!odd.is_empty());
        assert_eq!(session_id_date("garbage"), "garbage");
        assert_eq!(session_id_date("session-"), " 00:00");
    }

    #[test]
    fn atomic_write_replaces_target_and_leaves_no_temp() {
        // readers must only ever see a complete file: the helper writes a
        // sibling and renames it over the target, so a crash cannot leave
        // a truncated events.json/summary.json behind for the Reports list.
        let d = std::env::temp_dir().join(format!("lh-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let target = d.join("events.json");
        fs::write(&target, r#"[{"old":true}]"#).unwrap();
        write_file_atomic(&target, br#"[{"new":true}]"#).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), r#"[{"new":true}]"#);
        assert!(!d.join("events.laghunter-tmp").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn iso_ms_known_epoch() {
        // shared parser (types::iso_ms) keeps its epoch contract here
        assert_eq!(iso_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(iso_ms("2026-08-31T00:00:00.000Z"), Some(1_788_134_400_000));
    }

    #[test]
    fn p95_is_nearest_rank_not_max_for_small_samples() {
        // 20 sorted values 1..20: nearest-rank p95 = ceil(0.95·20) − 1 =
        // index 18 → 19.0. The old form returned index 19 → 20.0 (the
        // MAX) - every short session overstated its CPU p95.
        let vals: Vec<Sample> = (1..=20)
            .map(|i| Sample {
                t: "2026-08-31T05:00:00.000Z".into(),
                cpu_total: Some(i as f64),
                ..Default::default()
            })
            .collect();
        let stats = SessionStats::from(&vals);
        assert_eq!(stats.cpu_p95, Some(19.0));
        // n=1: the only value is the p95
        let one = vec![vals[0].clone()];
        assert_eq!(SessionStats::from(&one).cpu_p95, Some(1.0));
    }

    #[test]
    fn honest_outcome_never_clean_with_findings() {
        assert_eq!(honest_outcome(0, 0), "clean");
        assert_eq!(honest_outcome(0, 2), "issues");
        assert_eq!(honest_outcome(3, 0), "laggy");
        // a session with BOTH freezes and issues is laggy (the stronger signal)
        assert_eq!(honest_outcome(3, 2), "laggy");
    }

    #[test]
    fn background_pct_computed_from_visible_samples() {
        // 2 of 4 samples with the window hidden → 50% background
        let mk = |vis: bool| Sample {
            t: "2026-08-31T05:00:00.000Z".into(),
            game_visible: Some(vis),
            ..Default::default()
        };
        let samples = vec![mk(true), mk(false), mk(true), mk(false)];
        let stats = SessionStats::from(&samples);
        assert_eq!(stats.background_pct, Some(50.0));
    }

    #[test]
    fn old_samples_without_visibility_stay_none() {
        // sessions recorded before this feature parse fine - backgroundPct is
        // simply absent and the report says nothing about background share
        let mk = || Sample {
            t: "2026-08-31T05:00:00.000Z".into(),
            ..Default::default()
        };
        let stats = SessionStats::from(&[mk(), mk()]);
        assert_eq!(stats.background_pct, None);
    }

    #[test]
    fn delete_all_removes_only_sessions_and_skips_active() {
        let d = std::env::temp_dir().join(format!("lh-delall-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("session-2026-01-01_000000")).unwrap();
        fs::create_dir_all(d.join("session-2026-01-02_000000")).unwrap();
        fs::create_dir_all(d.join("not-a-session")).unwrap();
        fs::write(d.join("loose.txt"), "x").unwrap();
        let out = delete_all_sessions(&d, Some("session-2026-01-02_000000")).unwrap();
        assert_eq!(out, vec!["session-2026-01-01_000000".to_string()]);
        assert!(d.join("session-2026-01-02_000000").is_dir());
        assert!(d.join("not-a-session").is_dir());
        assert!(d.join("loose.txt").is_file());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn delete_all_refuses_linked_session_dirs() {
        // a session-shaped junction must be refused without touching its
        // target (fresh link/reparse check before deletion)
        let d = std::env::temp_dir().join(format!("lh-dellink-{}", std::process::id()));
        let target = std::env::temp_dir().join(format!("lh-dellink-target-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&target);
        fs::create_dir_all(&d).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("victim.txt"), "keep").unwrap();
        let link = d.join("session-2026-01-03_000000");
        let mk = std::process::Command::new(super::super::system::system32_exe("cmd.exe"))
            .args([
                "/C",
                "mklink",
                "/J",
                link.to_str().unwrap(),
                target.to_str().unwrap(),
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if mk {
            let out = delete_all_sessions(&d, None).unwrap();
            assert!(
                out.is_empty(),
                "a linked session dir must not be reported deleted"
            );
            assert!(
                target.join("victim.txt").is_file(),
                "junction target survives"
            );
            let _ = fs::remove_dir(&link);
        }
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn classify_counts_spikes_and_kinds() {
        let d = std::env::temp_dir().join(format!("lh-classify-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let events = serde_json::json!([
            {"kind": "gpu_activity_cliff", "severity": "crit", "phase": "instant"},
            {"kind": "gpu_activity_cliff", "severity": "crit", "phase": "instant"},
            {"kind": "cpu_saturation", "severity": "warn", "phase": "start"},
            {"kind": "cpu_saturation", "severity": "ok", "phase": "end"},
            {"kind": "disk_queue", "severity": "warn", "phase": "start"}
        ]);
        fs::write(d.join("events.json"), events.to_string()).unwrap();
        let (spikes, kinds) = classify_events(&d);
        assert_eq!(spikes, 2);
        assert_eq!(kinds, 3);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn crash_mid_session_never_reports_clean() {
        // samples exist, no summary.json -> partial, no matter what events say
        let d = std::env::temp_dir().join(format!("lh-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("samples.jsonl"), "{\"t\":\"x\"}\n{\"t\":\"y\"}\n").unwrap();
        // NO summary.json - as if the app died mid-session
        let entries_path = d.join("events.json");
        fs::write(&entries_path, "[]").unwrap();
        // re-use the outcome branch logic directly (no summary file present)
        let samples = fs::read_to_string(d.join("samples.jsonl")).unwrap();
        let count = samples.lines().filter(|l| !l.trim().is_empty()).count() as u64;
        assert_eq!(count, 2);
        // simulate what session_entries does with a missing summary:
        let (spikes, _kinds) = classify_events(&d);
        let outcome = if count == 0 {
            "partial".to_string()
        } else if spikes > 0 {
            "laggy".to_string()
        } else {
            "partial".to_string()
        };
        assert_eq!(outcome, "partial");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn path_traversal_rejected() {
        // delete/session-dir ids must match the strict shape and stay inside our root
        assert!(delete_session("../evil").is_err());
        assert!(delete_session("session-..\\..\\evil").is_err());
        assert!(delete_session("not-a-session").is_err());
        assert!(session_dir("..\\..\\Windows").is_err());
        // ADS, wildcards, spaces, unicode, and overlong ids are refused too
        assert!(validate_session_id("session-2026-08-31_000000:evil").is_err());
        assert!(validate_session_id("session-2026-08-31_000000 evil").is_err());
        assert!(validate_session_id("session-2026-08-31_000000*.exe").is_err());
        assert!(validate_session_id("session-中文-2026-08-31_000000").is_err());
        assert!(validate_session_id(&format!("session-{}_000000", "9".repeat(60))).is_err());
        // strict shape passes, including the -N collision suffix
        assert!(validate_session_id("session-2026-08-31_001952").is_ok());
        assert!(validate_session_id("session-2026-08-31_001952-2").is_ok());
        assert!(validate_session_id("session-2026-08-31_00195").is_err());
        // a multi-byte scalar straddling byte 17 must refuse, never panic
        // (release builds abort the process on panic)
        assert!(validate_session_id("session-2026-11-05_1234世").is_err());
        assert!(validate_session_id("session-2026-11-05_00000世").is_err());
        // a well-formed id that simply doesn't exist = clean error, no panic
        assert!(delete_session("session-2026-08-31_000000").is_err());
    }

    #[test]
    fn storage_errors_preserve_legacy_fallback_text() {
        let err = validate_session_id("not-a-session").unwrap_err();
        assert_eq!(err.code, "invalid session id");
        assert_eq!(err.detail, None);
        let err = friendly_report("../evil").unwrap_err();
        assert_eq!(err.code, "invalid session id");
        assert_eq!(err.detail, None);
    }

    #[test]
    fn oversized_local_meta_reads_as_missing() {
        // a hand-planted multi-MB summary must read as missing (partial),
        // never as an OOM: the bound mirrors the network metadata cap
        let d = std::env::temp_dir().join(format!("lh-limited-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let big = d.join("summary.json");
        let blob = "x".repeat((MAX_LOCAL_META_BYTES + 16) as usize);
        fs::write(&big, blob).unwrap();
        assert!(read_limited(&big).is_none());
        let small = d.join("small.json");
        fs::write(&small, r#"{"ok":true}"#).unwrap();
        assert_eq!(read_limited(&small).as_deref(), Some(r#"{"ok":true}"#));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn claim_session_dir_is_atomic_on_collision() {
        // pre-claim base id: the next claim must take -2 without reusing
        let root = std::env::temp_dir().join(format!("lh-claim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let base = "session-2026-08-31_001952";
        let (first, _) = claim_session_dir(&root, base).unwrap();
        assert_eq!(first, base);
        let (second, second_dir) = claim_session_dir(&root, base).unwrap();
        assert_eq!(second, format!("{base}-2"));
        assert!(second_dir.is_dir());
        // the first dir was never truncated/reused
        assert!(root.join(base).is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn highlight_allowlist_skips_planted_kinds() {
        assert!(is_known_highlight_kind("disk_queue"));
        assert!(is_known_highlight_kind("spike"));
        assert!(!is_known_highlight_kind(""));
        assert!(!is_known_highlight_kind("evil<script>"));
        assert!(!is_known_highlight_kind("disk_queue; rm -rf"));
    }

    #[test]
    fn report_dictionary_matches_the_live_one() {
        // the report reader and the live cards must classify every engine
        // kind identically: with two separate dictionaries the same event
        // could show as gpu_busy live and scene_hitch in the report. This
        // pins finding_key to the diagnoser's key_for for every kind both
        // know (finding_key sees a bare kind string; key_for an event).
        let mk_ev = |kind: &str| super::super::types::EngineEvent {
            kind: kind.into(),
            phase: super::super::types::Phase::Instant,
            severity: super::super::types::Severity::Crit,
            t: "2026-08-31T05:00:00.000Z".into(),
            duration_sec: None,
            detail: String::new(),
        };
        for kind in [
            "disk_queue",
            "disk_busy",
            "hard_faults",
            "cpu_saturation",
            "cpu_throttle",
            "spike",
            "mem_pressure",
            "paging_churn",
            "gpu_mem_idle",
            "gpu_activity_cliff",
            "gpu_activity_cliff_loaded",
            "gpu_clock_low",
            "gpu_temp",
        ] {
            assert_eq!(
                finding_key(kind),
                super::super::diagnoser::key_for(&mk_ev(kind)),
                "the live cards and the saved report must agree on '{kind}'"
            );
        }
        // unknown kinds map to "" on BOTH sides (never mislabeled)
        assert_eq!(finding_key("mystery_kind"), "");
        assert_eq!(super::super::diagnoser::key_for(&mk_ev("mystery_kind")), "");
    }

    #[test]
    fn bounded_line_reader_drains_overlong_line_and_keeps_next() {
        use std::io::BufReader;
        let data = format!("{}\nshort\n", "x".repeat(100));
        let mut reader = BufReader::new(data.as_bytes());
        let mut line = String::new();
        let (total, truncated) = read_line_bounded(&mut reader, &mut line, 16).unwrap();
        assert!(truncated, "an overlong line must be reported as truncated");
        assert_eq!(total, 101, "all bytes of the overlong line are drained");
        let (total, truncated) = read_line_bounded(&mut reader, &mut line, 16).unwrap();
        assert!(!truncated);
        assert_eq!(total, 6);
        assert_eq!(line, "short\n", "the next line still reads after a skip");
        let (total, _) = read_line_bounded(&mut reader, &mut line, 16).unwrap();
        assert_eq!(total, 0);
    }

    #[test]
    fn friendly_report_partial_when_summary_or_events_missing() {
        let dir = std::env::temp_dir().join(format!("lh-friendly-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("samples.jsonl"), "{}\n").unwrap();
        fs::write(
            dir.join("summary.json"),
            r#"{"durationSec":5,"partial":false,"storageWriteFailed":false}"#,
        )
        .unwrap();
        fs::write(dir.join("events.json"), "[]").unwrap();
        let id = "session-2026-08-31_001952";
        assert_eq!(friendly_report_in(&dir, id).outcome, "clean");
        // missing events file is incomplete data, never clean
        fs::remove_file(dir.join("events.json")).unwrap();
        assert_eq!(friendly_report_in(&dir, id).outcome, "partial");
        // missing summary file is equally partial
        fs::write(dir.join("events.json"), "[]").unwrap();
        fs::remove_file(dir.join("summary.json")).unwrap();
        assert_eq!(friendly_report_in(&dir, id).outcome, "partial");
        // corrupt events JSON is partial too, not an empty clean report
        fs::write(
            dir.join("summary.json"),
            r#"{"durationSec":5,"partial":false,"storageWriteFailed":false}"#,
        )
        .unwrap();
        fs::write(dir.join("events.json"), "not json").unwrap();
        assert_eq!(friendly_report_in(&dir, id).outcome, "partial");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn friendly_report_findings_follow_worst_event_severity_and_order() {
        let dir = std::env::temp_dir().join(format!("lh-friendly-order-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("samples.jsonl"), "{}\n").unwrap();
        fs::write(
            dir.join("summary.json"),
            r#"{"durationSec":5,"partial":false,"storageWriteFailed":false}"#,
        )
        .unwrap();
        let events = serde_json::json!([
            {"kind": "paging_churn", "severity": "warn", "phase": "start"},
            {"kind": "gpu_mem_idle", "severity": "warn", "phase": "start"},
            {"kind": "gpu_mem_idle", "severity": "crit", "phase": "instant"},
            {"kind": "cpu_saturation", "severity": "warn", "phase": "start"}
        ]);
        fs::write(dir.join("events.json"), events.to_string()).unwrap();
        let r = friendly_report_in(&dir, "session-2026-08-31_001952");
        assert_eq!(
            r.findings
                .iter()
                .map(|f| f.key.as_str())
                .collect::<Vec<_>>(),
            vec!["gpu_wake", "cpu_busy", "paging_churn"],
            "high cards first, stable within a tier"
        );
        assert_eq!(r.findings[0].severity, "high");
        assert_eq!(r.findings[1].severity, "high");
        assert_eq!(r.findings[2].severity, "medium");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn huge_samples_file_finalizes_empty_without_oom() {
        // a planted multi-GB jsonl must finalize as empty/partial, never as
        // an OOM: the streaming byte counter drops everything past 32 MB.
        // The file here is just over the cap (padded valid samples so every
        // line parses and accumulates); finalize must still succeed with a
        // zero-sample summary and a report on disk.
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("lh-huge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pad = "x".repeat(8192);
        let line =
            format!("{{\"t\":\"2026-08-31T05:00:00.000Z\",\"cpu_total\":50.0,\"pad\":\"{pad}\"}}");
        let line_len = line.len() as u64;
        // just over 32 MB worth of parsed bytes
        let target: u64 = 32 * 1024 * 1024 + 64 * 1024;
        let n = (target / line_len + 1) as usize;
        let f = fs::File::create(dir.join("samples.jsonl")).unwrap();
        let mut w = std::io::BufWriter::new(f);
        for _ in 0..n {
            w.write_all(line.as_bytes()).unwrap();
            w.write_all(b"\n").unwrap();
        }
        w.flush().unwrap();
        drop(w);
        let handle = fs::OpenOptions::new()
            .append(true)
            .open(dir.join("samples.jsonl"))
            .unwrap();
        let mut sw = SessionWriter {
            samples: handle,
            dir: dir.clone(),
        };
        let rp = sw
            .finalize_from_disk(
                &[],
                "2026-08-31T05:00:00.000Z",
                &Thresholds::default(),
                n as u64,
                false,
            )
            .expect("huge file must still finalize");
        assert!(rp.is_file());
        let summary: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("summary.json")).unwrap()).unwrap();
        assert_eq!(
            summary.get("samplesCount").and_then(|v| v.as_u64()),
            Some(0),
            "over-cap stream must finalize with zero samples"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
