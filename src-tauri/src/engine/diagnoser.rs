// diagnoser.rs - engine events → user-facing diagnoses (English, plain language)
// The UI never shows engine jargon; it shows these.

use super::types::{iso_ms, Diagnosis, EngineEvent, Overall, Phase, Sample, Severity, UiState};

/// How recent an event must be to count as live evidence for a card.
/// Was a bare inline `5 * 60 * 1000` - now named, and every window reads it.
const LIVE_WINDOW_MS: i64 = 5 * 60 * 1000;
/// How far back the correlator looks for a cliff that could confirm a wake
/// card. Must be ≥ LIVE_WINDOW_MS (a cliff can age out of the live window
/// while the wake it confirmed is still open - the pairing survives here).
/// Checked at COMPILE time: the day someone tightens this below the live
/// window, the build itself refuses (a test could be skipped; this cannot).
const CORRELATION_WINDOW_MS: i64 = 15 * 60 * 1000;
const _: () = assert!(
    CORRELATION_WINDOW_MS >= LIVE_WINDOW_MS,
    "CORRELATION_WINDOW_MS must be >= LIVE_WINDOW_MS (the wake/churn pairing reads cliffs the live window has aged out)"
);

/// Map an engine event to a diagnosis key. The classification was decided
/// by the DETECTOR at emit time and is already encoded in the event kind
/// (`gpu_activity_cliff` vs `gpu_activity_cliff_loaded`): re-deriving it
/// here from the LATEST sample re-classified the same collapse with
/// machine state from minutes later (a cliff that fired while healthy
/// retroactively read as gpu_busy once the machine dipped, and vice
/// versa). The kind carries the answer; we read it, we don't re-decide.
pub(crate) fn key_for(ev: &EngineEvent) -> &'static str {
    match ev.kind.as_str() {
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

/// Static copy per diagnosis key: title / simple / cause / fix / severity.
/// One place to edit all user-facing strings.
pub fn diagnosis_copy(
    key: &str,
) -> Option<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    Some(match key {
        "disk_wait" => (
            "Game is waiting on disk",
            "The game stalls while loading files from disk, causing heavy lag during hot drops and crowded fights.",
            "Memory pressure forces active paging (hard faults + disk queue)",
            "Increase the pagefile size and give GameLoop more RAM in its settings",
            "high",
        ),
        "cpu_busy" => (
            "CPU maxed out",
            "The processor is running at full capacity, so the game needs more cores than available.",
            "CPU saturation",
            "Limit GameLoop cores to physical cores, close background apps (browsers, Discord) before playing",
            "high",
        ),
        "cpu_throttle" => (
            "CPU slowing itself down",
            "The processor is hot and protecting itself by dropping its speed, so performance collapses under load.",
            "Thermal or power throttling",
            "Clean the fans, use a cooling pad, keep the charger plugged in",
            "high",
        ),
        "mem_low" => (
            "Running out of memory",
            "RAM is filling up and the game keeps swapping files in and out, and each swap is a stutter.",
            "Memory pressure",
            "Close background apps and increase the pagefile (or add more GameLoop RAM)",
            "high",
        ),
        "paging_churn" => (
            "Background file shuffling",
            "The system was moving game files between RAM and disk in the background, even though both were running normally. It's normal housekeeping, not a shortage, but each move can show up as a tiny hitch.",
            "Memory manager trimming game working sets to standby (healthy RAM + flat disk queue + sustained page reads)",
            "Give GameLoop more RAM in its settings. If it keeps happening, increase the pagefile size on an SSD.",
            "medium",
        ),
        "gpu_wake" => (
            "GPU waking from sleep",
            "The graphics card drops to a power-saving state between scenes and needs a moment to wake up, and that moment is a visible hitch.",
            "GPU power-state transition (memory clock)",
            "In the GPU control panel, set power management to 'Prefer maximum performance' for every GameLoop process. If it still appears, the driver is trimming memory clocks in light scenes, common on laptops with hybrid graphics; the effect is usually a brief hitch between scenes, not a persistent problem.",
            "medium",
        ),
        "scene_hitch" => (
            "First-time scene loading",
            "The first time a scene appears (lobby, new map) the system prepares its graphics, causing one hard hitch, then smooth. Revisiting the same scene is smooth because it is cached.",
            "Shader compile / first asset load (normal for GameLoop)",
            "No permanent fix: it fades as scenes repeat and shrinks with GPU driver updates",
            "low",
        ),
        "gpu_busy" => (
            "GPU at its limit",
            "The graphics card is running at full capacity and frames drop as a result.",
            "GPU bottleneck",
            "Lower the game resolution or graphics quality by one step",
            "medium",
        ),
        _ => return None,
    })
}

/// Recent events → FEW, CONFIRMED, root-cause diagnoses.
///
/// Precision rules (learned from real sessions - one disk storm used to show
/// three cards: disk busy + hard faults + CPU sat, all symptoms of one cause):
/// 1. ROOT-CAUSE GROUPING: disk symptoms collapse into one "disk_wait" card
///    that mentions it drags the CPU along.
/// 2. SUSTAINED WINDOW: a card only exists if its condition actually lasted
///    (start..end duration ≥ 3s, or ≥3 instant repeats within 60s). Brief
///    blips live in the Activity feed only - cards mean "confirmed problem".
/// 3. ACTIVE-ONLY: once a condition truly ends and stayed ended, its card
///    goes away (the UI keeps history in the feed and the report).
fn diagnoses_from(events: &[EngineEvent], now_iso: &str) -> Vec<Diagnosis> {
    let now_ms = iso_ms(now_iso).unwrap_or(0);

    // ONE pass over the history builds every index the correlator needs:
    // the old shape ran a nested full scan (events × starts) for each of
    // the still-open / wake-window / churn-window questions on EVERY tick,
    // inside the session lock - a 60-min paging session (thousands of
    // events, hundreds of Starts) burned millions of string compares per
    // second while stop()/status() waited on the same lock.
    //
    // kind → (last_end_ms, latest_start_ms): the still-open rescue asks
    // "does ANY End of this kind come at/after this Start?" - the newest
    // Start paired with the newest End answers it: a Start with a newer
    // End is closed, the newest Start without one is open.
    use std::collections::BTreeMap;
    let mut last_end_by_kind: BTreeMap<&str, i64> = BTreeMap::new();
    let mut latest_start_by_kind: BTreeMap<&str, i64> = BTreeMap::new();
    // per-kind open window list (start, matching end) for the correlation
    // envelopes - matching End = the first End at/after the Start
    let mut wake_starts: Vec<i64> = Vec::new();
    let mut wake_ends: Vec<i64> = Vec::new();
    let mut churn_starts: Vec<i64> = Vec::new();
    let mut churn_ends: Vec<i64> = Vec::new();
    for ev in events {
        let Some(ev_ms) = iso_ms(&ev.t) else { continue };
        match ev.phase {
            Phase::Start => {
                let slot = latest_start_by_kind
                    .entry(ev.kind.as_str())
                    .or_insert(ev_ms);
                if ev_ms > *slot {
                    *slot = ev_ms;
                }
                if ev.kind == "gpu_mem_idle" {
                    wake_starts.push(ev_ms);
                }
                if ev.kind == "paging_churn" {
                    churn_starts.push(ev_ms);
                }
            }
            Phase::End => {
                let slot = last_end_by_kind.entry(ev.kind.as_str()).or_insert(ev_ms);
                if ev_ms >= *slot {
                    *slot = ev_ms;
                }
                if ev.kind == "gpu_mem_idle" {
                    wake_ends.push(ev_ms);
                }
                if ev.kind == "paging_churn" {
                    churn_ends.push(ev_ms);
                }
            }
            Phase::Instant => {}
        }
    }
    // oldest moment that still contributes evidence to the live cards
    let live_cutoff = now_ms.saturating_sub(LIVE_WINDOW_MS);
    let open_since = |kind: &str| -> Option<i64> {
        let start = latest_start_by_kind.get(kind).copied()?;
        let end = last_end_by_kind.get(kind).copied().unwrap_or(i64::MIN);
        // numeric >=, not string >: two events inside the same millisecond
        // (a zero-duration condition closed in one tick's batch) must pair
        // as closed - the strict string compare left the Start "open"
        // forever. iso_ms values are also immune to the DST fall-back
        // window where lexicographic ISO ordering lies.
        (end < start).then_some(start)
    };
    let still_open = |ev: &EngineEvent, ev_ms: i64| -> bool {
        ev.phase == Phase::Start && open_since(&ev.kind) == Some(ev_ms)
    };
    // window envelopes: for each Start, the next unused End at/after it
    // (an open window ends at None = extends to now). Starts/ends are
    // sorted and each End is consumed once so overlapping/malformed batches
    // cannot pair two starts with the same end.
    let windows = |starts: &[i64], ends: &[i64]| -> Vec<(i64, Option<i64>)> {
        let mut starts = starts.to_vec();
        let mut ends = ends.to_vec();
        starts.sort_unstable();
        ends.sort_unstable();
        let mut used = vec![false; ends.len()];
        starts
            .iter()
            .map(|&s| {
                let end = (0..ends.len())
                    .find(|&i| !used[i] && ends[i] >= s)
                    .map(|i| {
                        used[i] = true;
                        ends[i]
                    });
                (s, end)
            })
            .collect()
    };
    // A correlation window that ended before the live window cannot
    // evidence a card rendered now: an old wake (with its own old cliff)
    // must never confirm a brand-new wake that has not stuttered yet.
    let live_windows = |ws: Vec<(i64, Option<i64>)>| -> Vec<(i64, Option<i64>)> {
        ws.into_iter()
            .filter(|(s, end)| *s <= now_ms && end.map(|e| e >= live_cutoff).unwrap_or(true))
            .collect()
    };
    // Only the NEWEST live window can confirm the card: the card is alive
    // because of the current/latest condition, so a cliff inside an earlier
    // window (even one still in the live window) explains nothing about the
    // fresh wake/churn that has not stuttered on its own yet.
    let wake_window = live_windows(windows(&wake_starts, &wake_ends))
        .last()
        .copied();
    let churn_window = live_windows(windows(&churn_starts, &churn_ends))
        .last()
        .copied();

    // pass 1: group events into root-cause buckets with duration evidence
    // bucket → (total_sustained_ms, last_seen_ms, worst_sev)
    let mut buckets: BTreeMap<&'static str, (i64, i64, &'static str)> = BTreeMap::new();
    // open Start events per bucket: start_ms (to pair with the matching End)
    let mut open_starts: BTreeMap<&'static str, i64> = BTreeMap::new();

    for ev in events {
        if ev.severity == Severity::Ok && ev.phase != Phase::End {
            continue;
        }
        let ev_ms = iso_ms(&ev.t).unwrap_or(0);
        // OUTSIDE the live window - but a condition that is STILL OPEN is
        // never stale: its Start keeps earning its card until the problem
        // actually ends. Skipping open Starts made long conditions
        // (mem_pressure open for 20 min) emit ONE Start, age it out of the
        // window after 5 min, and the card VANISHED while the problem was
        // ongoing - Overall stayed "lag" with no explanatory card at all.
        // The open/closed pairing below resolves this Start when its End
        // arrives (Ends are never skipped, whatever their age).
        // A crit escalation of a STILL-OPEN condition is rescuing evidence
        // too: the detector emits it once (Instant), so after the live
        // window ages it out the open Start kept the card alive at its
        // original severity (warn -> medium card forever after 5 minutes).
        let escalation_of_open = ev.phase == Phase::Instant
            && ev.severity == Severity::Crit
            && open_since(&ev.kind).is_some_and(|s| ev_ms >= s);
        if now_ms.saturating_sub(ev_ms) > LIVE_WINDOW_MS
            && !still_open(ev, ev_ms)
            && !escalation_of_open
        {
            continue; // outside the live window
        }
        let key = key_for(ev);
        if key.is_empty() {
            continue;
        }
        let entry = buckets.entry(key).or_insert((0, 0, ""));
        entry.1 = entry.1.max(ev_ms);
        // severity: keep the WORST raw event severity ("crit" > "warn")
        if ev.phase != Phase::End
            && (entry.2.is_empty() || (ev.severity == Severity::Crit && entry.2 != "crit"))
        {
            entry.2 = ev.severity.as_str();
        }
        match ev.phase {
            Phase::Start => {
                open_starts.insert(key, ev_ms);
            }
            Phase::End => {
                // duration comes from the End event itself (authoritative)
                let dur_ms = ev
                    .duration_sec
                    .map(|d| (d * 1000.0) as i64)
                    .unwrap_or_else(|| {
                        // fall back to pairing with the open Start
                        let start = open_starts.get(key).copied().unwrap_or(ev_ms);
                        (ev_ms - start).max(0)
                    });
                entry.0 += dur_ms;
                open_starts.remove(key);
            }
            Phase::Instant => {
                entry.0 += 1000; // each instant counts as ~1s of evidence
            }
        }
    }
    // still-open conditions count time elapsed since their Start (once)
    for (key, start_ms) in &open_starts {
        if let Some(entry) = buckets.get_mut(key) {
            entry.0 += now_ms.saturating_sub(*start_ms).min(LIVE_WINDOW_MS);
        }
    }

    // pass 2: a bucket earns a card only with ≥3s of confirmed evidence
    let mut out: Vec<Diagnosis> = Vec::new();
    // CORRELATION EVIDENCE: did a real activity collapse happen, and did it
    // happen DURING a wake it could explain? A cliff from BEFORE a wake
    // started is not evidence for it - the old 15-minute window used to
    // let a stall from 12 minutes prior "confirm" a wake card (false
    // correlation). Pairing is PER WINDOW: a cliff confirms a wake only if
    // it falls inside THAT wake's [start, end] envelope (an open wake
    // extends to now). The envelopes come from the single-pass index
    // above, not a nested scan per cliff.
    let in_window = |window: Option<(i64, Option<i64>)>, ev_ms: i64| -> bool {
        window.is_some_and(|(start, end)| ev_ms >= start && end.map(|t| ev_ms <= t).unwrap_or(true))
    };
    let stall_evidence = events.iter().any(|e| {
        if !e.kind.starts_with("gpu_activity_cliff") {
            return false;
        }
        let Some(ev_ms) = iso_ms(&e.t) else {
            return false;
        };
        if now_ms.saturating_sub(ev_ms) > CORRELATION_WINDOW_MS {
            return false; // too old to matter
        }
        // the cliff must fall inside the latest wake window: an earlier
        // collapse explains nothing about a later wake (open wake runs to now)
        in_window(wake_window, ev_ms)
    });
    // PAGING CORRELATION: a churn card must be backed by a cliff that fell
    // INSIDE a churn window (same direction as the wake rule: the evidence
    // must occur during the condition it explains). PER WINDOW, like the
    // wake rule - the old first-start/last-end ENVELOPE counted a cliff in
    // the GAP between two churn windows as inside the churn. A churn with
    // zero correlated stutters is background behavior - feed-only.
    let churn_evidence = events.iter().any(|e| {
        if !e.kind.starts_with("gpu_activity_cliff") {
            return false;
        }
        let Some(ev_ms) = iso_ms(&e.t) else {
            return false;
        };
        if now_ms.saturating_sub(ev_ms) > CORRELATION_WINDOW_MS {
            return false; // too old to matter
        }
        in_window(churn_window, ev_ms)
    });
    for (key, (sustained_ms, _last, raw_sev)) in &buckets {
        if *sustained_ms < 3000 {
            continue; // blip - feed-worthy, not card-worthy
        }
        // a wake-up story without a measured freeze is an observation, not a
        // confirmed problem - it stays in the feed only
        if *key == "gpu_wake" && !stall_evidence {
            continue;
        }
        // churn without a correlated stutter is background paging, not a
        // confirmed problem - the feed keeps the observation
        if *key == "paging_churn" && !churn_evidence {
            continue;
        }
        // SUBORDINATION: a short CPU spike riding a strong disk storm is a
        // symptom of the storm, not its own problem. One cause, one card.
        if *key == "cpu_busy" {
            let disk_ms = buckets.get("disk_wait").map(|b| b.0).unwrap_or(0);
            if disk_ms >= 5000 && *sustained_ms < 5000 {
                continue;
            }
        }
        if let Some((title, simple, cause, fix, sev_default)) = diagnosis_copy(key) {
            // confirmed cards are always "high" if their worst event was crit,
            // otherwise keep the copy's own weight
            let sev = if *raw_sev == "crit" {
                "high"
            } else {
                sev_default
            };
            out.push(Diagnosis {
                key: key.to_string(),
                title: title.to_string(),
                simple: simple.to_string(),
                cause: cause.to_string(),
                fix: fix.to_string(),
                severity: sev.to_string(),
                at: now_iso.to_string(),
            });
        }
    }

    let order = |s: &str| match s {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    };
    out.sort_by_key(|d| order(&d.severity));
    out
}

/// Final-session verdict from the FULL event history: the finished card
/// must agree with the saved report it links to. The report maps every
/// distinct warn/crit kind to a finding (no thresholds, no subordination,
/// no live windows), so this mirrors exactly that rule - and the headline
/// seconds are the sustained durations behind those same findings (End
/// durations authoritative, instants ~1s, Starts paired by their End).
/// Unknown engine kinds are skipped (no card, no seconds): the report keeps
/// them as forensic rows, but a headline must never hinge on a kind no
/// dictionary knows (only hand-planted files can contain one - our own
/// detector emits a closed kind set). Live cards keep their own stricter
/// rules; this runs once, at finalize.
pub fn final_verdict(events: &[EngineEvent], now_iso: &str) -> (Vec<Diagnosis>, u32) {
    use std::collections::BTreeMap;
    // per-kind sustained ms + worst severity, in first-seen order
    let mut sustained_ms: BTreeMap<&str, i64> = BTreeMap::new();
    let mut worst_sev: BTreeMap<&str, &str> = BTreeMap::new();
    let mut open_starts: BTreeMap<&str, i64> = BTreeMap::new();
    let mut seen_order: Vec<&str> = Vec::new();
    for ev in events {
        let key = key_for(ev);
        if key.is_empty() {
            continue;
        }
        if ev.severity == Severity::Ok && ev.phase != Phase::End {
            continue;
        }
        let ev_ms = iso_ms(&ev.t).unwrap_or(0);
        if !sustained_ms.contains_key(key) {
            sustained_ms.insert(key, 0);
            worst_sev.insert(key, "");
            seen_order.push(key);
        }
        if ev.phase != Phase::End
            && (worst_sev[key].is_empty()
                || (ev.severity == Severity::Crit && worst_sev[key] != "crit"))
        {
            worst_sev.insert(key, ev.severity.as_str());
        }
        match ev.phase {
            Phase::Start => {
                open_starts.insert(key, ev_ms);
            }
            Phase::End => {
                let dur_ms = ev
                    .duration_sec
                    .map(|d| (d * 1000.0) as i64)
                    .unwrap_or_else(|| {
                        let start = open_starts.get(key).copied().unwrap_or(ev_ms);
                        (ev_ms - start).max(0)
                    });
                // the key is always inserted above: a missing entry here
                // would be an internal contradiction, fail loud in tests
                *sustained_ms.get_mut(key).expect("bucket inserted above") += dur_ms;
                open_starts.remove(key);
            }
            Phase::Instant => {
                *sustained_ms.get_mut(key).expect("bucket inserted above") += 1000;
            }
        }
    }
    let order = |s: &str| match s {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    };
    // order by the FINAL card severity (crit promoted to high, else the
    // dictionary's default), never the raw event severity: a warn-only
    // disk event is a high disk_wait card and must outrank a medium card.
    let card_severity = |key: &str| -> &'static str {
        if worst_sev.get(key).copied().unwrap_or("") == "crit" {
            "high"
        } else {
            diagnosis_copy(key).map(|c| c.4).unwrap_or("low")
        }
    };
    let mut keys = seen_order;
    keys.sort_by_key(|k| order(card_severity(k)));
    let total_ms: i64 = keys
        .iter()
        .map(|k| sustained_ms.get(k).copied().unwrap_or(0))
        .sum();
    let mut out = Vec::new();
    for key in keys {
        if let Some((title, simple, cause, fix, sev_default)) = diagnosis_copy(key) {
            let sev = if worst_sev.get(key).copied().unwrap_or("") == "crit" {
                "high"
            } else {
                sev_default
            };
            out.push(Diagnosis {
                key: key.to_string(),
                title: title.to_string(),
                simple: simple.to_string(),
                cause: cause.to_string(),
                fix: fix.to_string(),
                severity: sev.to_string(),
                at: now_iso.to_string(),
            });
        }
    }
    (out, (total_ms.max(0) / 1000) as u32)
}

/// Everything `build_ui_state` needs, bundled - keeps the call site readable
/// and clippy happy (too_many_arguments on the old 11-param form).
pub struct UiStateInput<'a> {
    pub session: Option<&'a str>,
    pub started_at: Option<&'a str>,
    pub samples: &'a [Sample],
    pub samples_total: u64,
    pub events: &'a [EngineEvent],
    pub active_count: usize,
    /// cumulative distinct problem kinds (session-side set, never trimmed)
    pub issue_kinds: usize,
    pub game_running: bool,
    pub emulator: Option<&'a str>,
    pub total_mem_mb: f64,
    pub session_secs: u64,
    pub auto_stop_sec: Option<u64>,
}

/// Build the complete UI state - the only payload the frontend receives.
pub fn build_ui_state(inp: UiStateInput) -> UiState {
    let UiStateInput {
        session,
        started_at,
        samples,
        samples_total,
        events,
        active_count,
        issue_kinds,
        game_running,
        emulator,
        total_mem_mb,
        session_secs,
        auto_stop_sec,
    } = inp;
    let latest = samples.last().cloned().unwrap_or_default();
    let now_iso = super::sampler::iso_now();
    let diagnoses = diagnoses_from(events, &now_iso);
    let lag_count = events
        .iter()
        .filter(|e| e.kind.starts_with("gpu_activity_cliff") || e.kind == "spike")
        .count() as u32;

    let pct = |v: Option<f64>| -> Option<u8> { v.map(|x| x.clamp(0.0, 100.0) as u8) };
    // RAM bar: when avail ≥ the assumed total, the numbers are an
    // implausible pair - the 8 GB fallback total (rig cache missing +
    // PowerShell unavailable) meeting a 32 GB machine's real reading.
    // Clamping painted the bar permanently 0% ("full"); None paints "--",
    // the honest no-data state. Events are unaffected (their floor clamps
    // independently).
    let ram_pct = |avail: Option<f64>| -> Option<u8> {
        avail.and_then(|a| {
            if a >= total_mem_mb {
                None
            } else {
                Some((100.0 - (a / total_mem_mb) * 100.0).clamp(0.0, 100.0) as u8)
            }
        })
    };
    let bars = super::types::Bars {
        cpu: pct(latest.cpu_total),
        ram: ram_pct(latest.avail_mb),
        gpu: latest
            .gpu
            .as_ref()
            .and_then(|g| g.sm_pct)
            .map(|v| v.clamp(0.0, 100.0) as u8),
        disk: pct(latest.disk_busy_pct),
    };

    // sparkline history: last 60 ticks of each metric
    let hist_window = samples.iter().rev().take(60).collect::<Vec<_>>();
    let mut history = super::types::History::default();
    for s in hist_window.iter().rev() {
        history
            .cpu
            .push(s.cpu_total.map(|v| v.clamp(0.0, 100.0) as u8).unwrap_or(0));
        // same implausible-pair gate as the bar: a fallback total smaller
        // than the reading is missing data, not a full stick of RAM
        let ram = s
            .avail_mb
            .and_then(|a| {
                if a >= total_mem_mb {
                    None
                } else {
                    Some((100.0 - (a / total_mem_mb) * 100.0).clamp(0.0, 100.0) as u8)
                }
            })
            .unwrap_or(0);
        history.ram.push(ram);
        let gpu = s
            .gpu
            .as_ref()
            .and_then(|g| g.sm_pct)
            .map(|v| v.clamp(0.0, 100.0) as u8)
            .unwrap_or(0);
        history.gpu.push(gpu);
        history.disk.push(
            s.disk_busy_pct
                .map(|v| v.clamp(0.0, 100.0) as u8)
                .unwrap_or(0),
        );
    }

    // live event feed: recent non-ok events, newest first, max 20
    let feed: Vec<super::types::FeedEntry> = events
        .iter()
        .filter(|e| e.severity != Severity::Ok)
        .rev()
        .take(20)
        .map(|e| super::types::FeedEntry {
            phase: match e.phase {
                Phase::Start => "start".into(),
                Phase::End => "end".into(),
                Phase::Instant => "instant".into(),
            },
            kind: e.kind.clone(),
            sev: e.severity.as_str().to_string(),
            clock: e.t.get(11..19).unwrap_or("").to_string(),
        })
        .collect();

    // spike markers on the timeline, relative to session start
    let start_ms = started_at.and_then(iso_ms);
    let spikes: Vec<super::types::SpikeMark> = events
        .iter()
        .filter(|e| e.kind.starts_with("gpu_activity_cliff") || e.kind == "spike")
        .filter_map(|e| {
            let ev_ms = iso_ms(&e.t)?;
            let start = start_ms?;
            Some(super::types::SpikeMark {
                offset_ms: (ev_ms - start).max(0),
                kind: e.kind.clone(),
            })
        })
        .collect();

    // Overall status: only meaningful while the game is running
    let overall = if game_running {
        if active_count >= 1 || diagnoses.iter().any(|d| d.severity == "high") {
            Overall::Lag
        } else if lag_count > 0 || !diagnoses.is_empty() {
            Overall::Watch
        } else {
            Overall::Ok
        }
    } else if diagnoses.iter().any(|d| d.severity == "high") {
        Overall::Watch
    } else {
        Overall::Ok
    };

    UiState {
        v: 1,
        session: session.map(String::from),
        started_at: started_at.map(String::from),
        time: now_iso,
        game_running,
        game_visible: latest.game_visible,
        overall,
        lag_count,
        issue_kinds: issue_kinds as u32,
        bars,
        history,
        spikes,
        elapsed_sec: session_secs,
        auto_stop_sec,
        feed,
        diagnoses: diagnoses.into_iter().take(3).collect(),
        samples_count: samples_total,
        emulator: emulator.map(String::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, phase: Phase, sev: Severity, t: &str, dur: Option<f64>) -> EngineEvent {
        EngineEvent {
            kind: kind.into(),
            phase,
            severity: sev,
            t: t.into(),
            duration_sec: dur,
            detail: String::new(),
        }
    }

    #[test]
    fn one_disk_storm_is_one_card_not_three() {
        // the real-world disk storm: queue + hard faults + CPU sat, one cause
        let events = vec![
            ev(
                "disk_queue",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "hard_faults",
                Phase::Instant,
                Severity::Warn,
                "2026-08-31T05:00:01.000Z",
                None,
            ),
            ev(
                "hard_faults",
                Phase::Instant,
                Severity::Warn,
                "2026-08-31T05:00:02.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:03.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:05.000Z",
                Some(2.0),
            ),
            ev(
                "disk_queue",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:12.000Z",
                Some(12.0),
            ),
        ];
        let now = "2026-08-31T05:00:13.000Z";
        let d = diagnoses_from(&events, now);
        assert_eq!(d.len(), 1, "one storm must produce exactly one card");
        assert_eq!(d[0].key, "disk_wait");
        assert_eq!(d[0].severity, "high");
    }

    #[test]
    fn final_verdict_agrees_with_the_report_on_cpu_and_disk() {
        // the real contradictory session: cpu + disk evidence, zero spikes,
        // zero cliffs - the live headline read 0 seconds over it while the
        // report carried two findings. The finished card must mirror the
        // report: both cards present, seconds from their sustained evidence.
        let events = vec![
            ev(
                "cpu_saturation",
                Phase::Start,
                Severity::Warn,
                "2026-10-14T06:32:59.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::End,
                Severity::Ok,
                "2026-10-14T06:33:01.000Z",
                Some(2.0),
            ),
            ev(
                "hard_faults",
                Phase::Instant,
                Severity::Warn,
                "2026-10-14T06:33:09.000Z",
                None,
            ),
            ev(
                "disk_queue",
                Phase::Start,
                Severity::Warn,
                "2026-10-14T06:33:10.000Z",
                None,
            ),
            ev(
                "disk_queue",
                Phase::Instant,
                Severity::Crit,
                "2026-10-14T06:33:11.000Z",
                None,
            ),
            ev(
                "disk_queue",
                Phase::End,
                Severity::Ok,
                "2026-10-14T06:33:13.000Z",
                Some(3.0),
            ),
            ev(
                "hard_faults",
                Phase::Instant,
                Severity::Warn,
                "2026-10-14T06:35:28.000Z",
                None,
            ),
            ev(
                "hard_faults",
                Phase::Instant,
                Severity::Warn,
                "2026-10-14T06:36:58.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::Start,
                Severity::Warn,
                "2026-10-14T06:37:35.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::End,
                Severity::Ok,
                "2026-10-14T06:37:36.000Z",
                Some(1.0),
            ),
        ];
        let (cards, secs) = final_verdict(&events, "2026-10-14T06:37:49.000Z");
        assert_eq!(cards.len(), 2, "cpu and disk findings both survive");
        assert_eq!(cards[0].key, "cpu_busy");
        assert_eq!(cards[1].key, "disk_wait");
        // cpu 2+1s, disk 3s + 1 crit instant + 3 fault instants
        assert_eq!(secs, 10, "headline seconds from the same evidence");
    }

    #[test]
    fn final_verdict_orders_by_card_severity_not_raw_event_severity() {
        // paging_churn is a MEDIUM card from a warn event, disk_wait is a
        // HIGH card from a warn event too: raw severity ties, but the
        // final card order must follow the severity the reader sees.
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:05.000Z",
                Some(5.0),
            ),
            ev(
                "disk_queue",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "disk_queue",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:05.000Z",
                Some(5.0),
            ),
        ];
        let (cards, _) = final_verdict(&events, "2026-08-31T05:00:06.000Z");
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].key, "disk_wait");
        assert_eq!(cards[0].severity, "high");
        assert_eq!(cards[1].key, "paging_churn");
        assert_eq!(cards[1].severity, "medium");
    }

    #[test]
    fn old_wake_cliff_cannot_confirm_a_fresh_wake_card() {
        // wake #1 ended long enough ago to fall out of the live window;
        // its cliff is still inside the 15-minute correlation horizon.
        // wake #2 has no stutter of its own and must NOT inherit wake #1's
        // evidence through the global "any window" scan.
        let events = vec![
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:10.000Z",
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(20.0),
            ),
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:06:00.000Z",
                None,
            ),
        ];
        let now = "2026-08-31T05:06:10.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "gpu_wake"),
            "an old wake window's cliff must not confirm a fresh wake"
        );
    }

    #[test]
    fn earlier_live_wake_cliff_cannot_confirm_a_fresh_wake() {
        // both wakes are still inside the 5-minute live window, so the
        // old live-window filter alone kept wake #1's cliff eligible and
        // confirmed wake #2 through the any-window scan. Only the latest
        // wake window may confirm the card: wake #2 has no cliff of its own.
        let events = vec![
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:10.000Z",
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(20.0),
            ),
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:01:00.000Z",
                None,
            ),
        ];
        let now = "2026-08-31T05:01:10.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "gpu_wake"),
            "a cliff from an earlier live wake window must not confirm a fresh wake"
        );
    }

    #[test]
    fn earlier_live_churn_cliff_cannot_confirm_a_fresh_churn() {
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:15.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:30.000Z",
                Some(30.0),
            ),
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:01:00.000Z",
                None,
            ),
        ];
        let now = "2026-08-31T05:01:10.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "paging_churn"),
            "a cliff from an earlier live churn window must not confirm a fresh churn"
        );
    }

    #[test]
    fn crit_escalation_keeps_a_long_open_condition_high() {
        // gpu_temp opens at warn, escalates to crit once, and stays open
        // past the live window. The escalation Instant ages out of the
        // window, but the open condition must not drop back to medium.
        let events = vec![
            ev(
                "gpu_temp",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T04:40:00.000Z",
                None,
            ),
            ev(
                "gpu_temp",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T04:50:00.000Z",
                None,
            ),
        ];
        let now = "2026-08-31T05:00:00.000Z";
        let d = diagnoses_from(&events, now);
        let card = d
            .iter()
            .find(|x| x.key == "gpu_busy")
            .expect("an open gpu_temp keeps its card alive");
        assert_eq!(
            card.severity, "high",
            "a still-open condition that escalated to crit stays high"
        );
    }

    #[test]
    fn final_verdict_stays_clean_and_quiet_on_nothing() {
        let (cards, secs) = final_verdict(&[], "2026-10-14T06:37:49.000Z");
        assert!(cards.is_empty());
        assert_eq!(secs, 0);
        // unknown kinds stay forensic-only: no card, no seconds
        let events = vec![ev(
            "mystery_kind",
            Phase::Instant,
            Severity::Warn,
            "2026-10-14T06:37:00.000Z",
            None,
        )];
        let (cards, secs) = final_verdict(&events, "2026-10-14T06:37:49.000Z");
        assert!(cards.is_empty());
        assert_eq!(secs, 0);
    }

    #[test]
    fn blips_stay_in_feed_not_cards() {
        // a single 1s queue bump: recorded, but NOT card-worthy
        let events = vec![
            ev(
                "disk_queue",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "disk_queue",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:01.000Z",
                Some(1.0),
            ),
        ];
        let now = "2026-08-31T05:00:02.000Z";
        let d = diagnoses_from(&events, now);
        assert!(d.is_empty(), "1s blip must not earn a card");
    }

    #[test]
    fn cliff_classification_is_frozen_at_emit_time() {
        // the drift bug: a plain gpu_activity_cliff (fired while the rest
        // of the machine was HEALTHY - the detector checked at emit time)
        // must stay a scene_hitch even when the machine dips under load
        // MINUTES LATER. The old code re-derived the classification from
        // the latest sample and retroactively relabeled the event.
        let events = vec![ev(
            "gpu_activity_cliff",
            Phase::Instant,
            Severity::Crit,
            "2026-08-31T05:00:05.000Z",
            None,
        )];
        // the machine NOW: disk queued, CPU pegged, RAM tight. The OLD
        // logic re-derived the classification from this data and called
        // the cliff "gpu_busy"; the kind is frozen at emit time, so this
        // sample shapes nothing. (Kept as documentation of the shape the
        // old bug fed in - the assert proves it no longer matters.)
        let _loaded_now = Sample {
            disk_queue: Some(5.0),
            cpu_total: Some(96.0),
            avail_mb: Some(1024.0),
            ..Default::default()
        };
        let now = "2026-08-31T05:02:00.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            d.iter().all(|x| x.key != "gpu_busy"),
            "a healthy-elsewhere cliff keeps its emit-time classification"
        );
        // and the loaded variant stays loaded even after the machine heals
        let events2 = vec![ev(
            "gpu_activity_cliff_loaded",
            Phase::Instant,
            Severity::Crit,
            "2026-08-31T05:00:05.000Z",
            None,
        )];
        let d2 = diagnoses_from(&events2, now);
        assert!(
            d2.iter().all(|x| x.key != "scene_hitch"),
            "a loaded cliff keeps its emit-time classification too"
        );
    }

    #[test]
    fn sustained_throttle_earns_card() {
        let events = vec![
            ev(
                "cpu_throttle",
                Phase::Start,
                Severity::Crit,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "cpu_throttle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:08.000Z",
                Some(8.0),
            ),
        ];
        let now = "2026-08-31T05:00:09.000Z";
        let d = diagnoses_from(&events, now);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].key, "cpu_throttle");
    }

    #[test]
    fn zero_duration_start_end_same_ms_pairs_as_closed() {
        // the same-millisecond pairing bug: a condition opened and closed
        // within one tick's event batch (Start and End stamped the same
        // ms - finish() stamps its Ends with one now_iso) read as
        // still-open under the strict string `>` compare and never let
        // the card expire. Numeric >= must pair them as closed.
        let events = vec![
            ev(
                "mem_pressure",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "mem_pressure",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:00.000Z",
                Some(0.0),
            ),
        ];
        // the End is 6 minutes old (outside the live window) - the Start
        // must NOT be rescued as still-open, or the card lives forever
        let now = "2026-08-31T05:06:00.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "mem_low"),
            "a condition closed in the same ms it opened must never read as still-open"
        );
    }

    #[test]
    fn open_condition_keeps_its_card_beyond_the_window() {
        // the vanishing-card bug: a condition that STAYS open emits one
        // Start and nothing else. Six minutes in, the Start is older than
        // the 5-minute live window - but the problem is ONGOING. The card
        // must stay; skipping open Starts made it vanish with Overall still
        // red and nothing explaining why.
        let events = vec![ev(
            "mem_pressure",
            Phase::Start,
            Severity::Warn,
            "2026-08-31T04:54:00.000Z", // 6 minutes before now
            None,
        )];
        let now = "2026-08-31T05:00:00.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            d.iter().any(|x| x.key == "mem_low"),
            "a still-open condition keeps its card no matter how old the Start is"
        );
    }

    #[test]
    fn closed_old_condition_still_expires() {
        // the flip side: an ENDED condition from before the window is
        // really over - the still-open rescue must not resurrect history.
        // Start 10 min ago, End 9 min ago, nothing open now.
        let events = vec![
            ev(
                "cpu_saturation",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T04:50:00.000Z",
                None,
            ),
            ev(
                "cpu_saturation",
                Phase::End,
                Severity::Ok,
                "2026-08-31T04:51:00.000Z",
                Some(60.0),
            ),
        ];
        let now = "2026-08-31T05:00:00.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "cpu_busy"),
            "an ended condition outside the window stays expired"
        );
    }

    #[test]
    fn gpu_wake_without_stall_stays_in_feed() {
        // sustained mem-idle evidence but ZERO measured freezes - the old
        // bug: a "visible hitch" card with no hitch ever recorded
        let events = vec![
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(20.0),
            ),
        ];
        let now = "2026-08-31T05:00:21.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "gpu_wake"),
            "a wake story without a measured freeze is not a confirmed problem"
        );
    }

    #[test]
    fn gpu_wake_with_cliff_earns_card() {
        // same wake evidence, but a GPU activity cliff happened DURING the
        // wake window - correlation confirms the hitch was real
        let events = vec![
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:05.000Z",
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(20.0),
            ),
        ];
        let now = "2026-08-31T05:00:21.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            d.iter().any(|x| x.key == "gpu_wake"),
            "a wake followed by a measured activity cliff is a confirmed hitch"
        );
    }

    #[test]
    fn cliff_before_wake_is_not_evidence_for_it() {
        // the false-correlation bug: a cliff at 04:55 used to "confirm" a
        // wake that only started at 05:00 - an earlier collapse explains
        // nothing about a later wake. The card must NOT appear.
        let events = vec![
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:00.000Z", // cliff FIRST
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:01.000Z", // wake starts AFTER
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(19.0),
            ),
        ];
        let now = "2026-08-31T05:00:21.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "gpu_wake"),
            "evidence must fall inside the window it explains, not before it"
        );
    }

    #[test]
    fn cliff_after_an_older_wake_ended_is_not_evidence_for_a_newer_one() {
        // the envelope bug: wake #1 ended at 05:00:20, a NEW wake starts at
        // 05:04, and a cliff lands at 05:05 - after the new wake began.
        // The old earliest-wake check compared against wake #1's start
        // only, so this cliff confirmed... whichever wake the card was
        // for. The cliff IS inside wake #2's window, so the card stands -
        // but the mirror case below (cliff in the GAP between wakes)
        // must not.
        let events = vec![
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_mem_idle",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:20.000Z",
                Some(20.0),
            ),
            ev(
                "gpu_mem_idle",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:04:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:05:00.000Z", // inside wake #2 (still open)
                None,
            ),
        ];
        let now = "2026-08-31T05:05:10.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            d.iter().any(|x| x.key == "gpu_wake"),
            "a cliff inside the CURRENT wake window confirms it"
        );
    }

    #[test]
    fn cliff_in_the_gap_between_churn_windows_is_not_evidence() {
        // the churn envelope bug: churn #1 (05:00:00-05:00:30), a quiet
        // gap, churn #2 opens at 05:04, and a cliff lands at 05:02 - in
        // the GAP, before churn #2 even started. The old first-start/
        // last-end envelope spanned 05:00:00..(churn#2's end) and counted
        // this gap cliff as inside the churn. It explains nothing: no
        // churn was running when it happened.
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:30.000Z",
                Some(30.0),
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:02:00.000Z", // the GAP
                None,
            ),
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:04:00.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:04:30.000Z",
                Some(30.0),
            ),
        ];
        let now = "2026-08-31T05:04:31.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "paging_churn"),
            "a cliff between churn windows confirms neither"
        );
    }

    // ---- paging churn: observation vs confirmed card ------------------------

    #[test]
    fn churn_without_stutter_stays_in_feed() {
        // minutes of sustained churn (duration ≥3s earns the bucket) but
        // ZERO measured cliffs inside it - background reordering, not a
        // confirmed problem. No card; the feed keeps the observation.
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:40.000Z",
                Some(40.0),
            ),
        ];
        let now = "2026-08-31T05:00:41.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "paging_churn"),
            "churn without a correlated stutter is an observation, not a card"
        );
    }

    #[test]
    fn churn_with_cliff_inside_earns_card() {
        // same churn window, but a GPU activity cliff fired mid-churn - the
        // temporal overlap is the correlation that upgrades the observation
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:12.000Z", // inside the churn window
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:40.000Z",
                Some(40.0),
            ),
        ];
        let now = "2026-08-31T05:00:41.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            d.iter().any(|x| x.key == "paging_churn"),
            "churn with a stutter inside it is a confirmed, explained problem"
        );
    }

    #[test]
    fn churn_with_cliff_outside_stays_in_feed() {
        // churn window 05:00-05:00:40, but the cliff fired AFTER the churn
        // ended - no overlap, no correlation, no card
        let events = vec![
            ev(
                "paging_churn",
                Phase::Start,
                Severity::Warn,
                "2026-08-31T05:00:00.000Z",
                None,
            ),
            ev(
                "paging_churn",
                Phase::End,
                Severity::Ok,
                "2026-08-31T05:00:40.000Z",
                Some(40.0),
            ),
            ev(
                "gpu_activity_cliff",
                Phase::Instant,
                Severity::Crit,
                "2026-08-31T05:00:50.000Z", // after the churn ended
                None,
            ),
        ];
        let now = "2026-08-31T05:00:51.000Z";
        let d = diagnoses_from(&events, now);
        assert!(
            !d.iter().any(|x| x.key == "paging_churn"),
            "a stutter after the churn ended does not explain the churn"
        );
    }
}
