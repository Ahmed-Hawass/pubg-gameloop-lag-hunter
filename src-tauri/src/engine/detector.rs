// detector.rs - fingerprint matching: raw samples → engine events
// Every "lag story" we diagnosed on real hardware lives here as a rule.

use std::collections::HashMap;

use super::types::{EngineEvent, Phase, Sample, Severity, Thresholds};

/// Stateful detector: feed samples, get events. Hysteresis per condition key.
pub struct Detector {
    th: Thresholds,
    /// theoretical max core clock (nvidia-smi) - the gpu_clock_low ratio
    /// compares against it. The theoretical max MEMORY clock is
    /// deliberately absent: gpu_mem_idle compares against the highest
    /// mclk OBSERVED this session (some drivers never reach the
    /// theoretical max; comparing against it fired 12 phantom cards per
    /// session on a Quadro), so the queried value was dead on arrival.
    gpu_max_gr: Option<f64>,
    /// highest mclk actually observed this session - gpu_mem_idle compares
    /// against THIS, not the theoretical max (which some drivers never reach;
    /// comparing against it fired 12 phantom cards per session on a Quadro)
    gpu_observed_max_mclk: Option<f64>,
    /// active conditions: key -> (since_ms, severity)
    active: HashMap<String, (i64, Severity)>,
    /// last samples for spike logic
    prev_sm: Option<f64>,
    spike_acc: u32,
    /// true after this collapse emitted its (single) event - one per cliff
    cliff_fired: bool,
    /// consecutive sustained-churn ticks (paging_churn evidence)
    churn_acc: u32,
    /// rolling SM history for the activity gate (true rendering vs idle lobby)
    sm_hist: Vec<f64>,
    /// last instant emission per kind (wall ms): sustained storms emit one
    /// instant per minute, not one per tick (a 10-min storm was ~600
    /// identical instants bloating events.json and the per-tick UI walk)
    last_instant: HashMap<String, i64>,
}

/// The SM average (over ~60s) that separates "real rendering" from a static
/// screen (lobby, result screen). Below it, GPU rules stay silent - a lobby
/// is not a match, and desktop/browser activity is not the game.
/// This is the FLOOR for the learned baseline: a game whose rendering sits
/// above it learns its own activity level (e.g. 15-20% on an emulator GPU),
/// so gates don't flicker when a machine's normal sits exactly at a static
/// threshold. Session #1 data: 640/746 ticks in the 14-17% band.
const SM_ACTIVITY_FLOOR: f64 = 15.0;
/// Learned per session once enough visible SM evidence exists: the typical
/// rendering level while playing. Gates compare against max(learned, floor).
/// 10 ticks (~10s of visible play): session #3's lobby->match level shift
/// was recognizable within ~5 ticks, and a 20-tick window left the first
/// minutes of real play evaluated against the static floor instead of the
/// machine's own level.
const SM_BASELINE_WARMUP_TICKS: usize = 10;
/// The playing gate accepts a healthy SHARE of the learned baseline - during
/// a real stutter the rolling average sags, and a strict-equality gate would
/// silence the engine exactly when it must listen. 60% = clearly active.
const ACTIVITY_GATE_RATIO: f64 = 0.60;
/// How many consecutive churning ticks before "paging_churn" opens: 3s of
/// sustained background paging (two real sessions: 243 ticks >300/s in one
/// 13-min match, i.e. the pattern is chronic, not incidental). Below 3 is
/// the existing one-off hard_faults instant event.
const PAGING_CHURN_MIN_TICKS: u32 = 3;
/// A cliff is a DEEP CRATER, both relative AND absolute:
/// - relative: under 40% of the learned quiet-level baseline
/// - absolute: under 10% SM
///
/// Session #4 ground truth separated the real stutters from the mode
/// transitions cleanly: real craters landed at 1-5% SM (deep on both
/// axes), while combat->roaming transitions sat at 12-15% (rejected by
/// the absolute axis) and light-scene dips at 8-9% (rejected by the
/// relative axis against the quiet baseline). The old two-tick shallow
/// path produced 16 false cliffs per match on bimodal gameplay and is
/// gone; depth is the only evidence at 1 Hz.
const CLIFF_DEEP_RATIO: f64 = 0.40;
const CLIFF_DEEP_ABS: f64 = 10.0;

impl Detector {
    pub fn new(th: Thresholds) -> Self {
        Self {
            th,
            gpu_max_gr: None,
            gpu_observed_max_mclk: None,
            active: HashMap::new(),
            prev_sm: None,
            spike_acc: 0,
            cliff_fired: false,
            churn_acc: 0,
            sm_hist: Vec::new(),
            last_instant: HashMap::new(),
        }
    }

    pub fn set_gpu_max(&mut self, gr: f64, _mem: f64) {
        // mem stays in the signature: the caller reads BOTH clocks from
        // nvidia-smi in one query; the observed-max rule (above) ignores
        // the theoretical mem max
        self.gpu_max_gr = Some(gr);
    }

    /// Feed one sample; returns events emitted by this tick.
    pub fn feed(&mut self, s: &Sample) -> Vec<EngineEvent> {
        let mut evs = Vec::new();
        // the playing gate is decided FIRST, on the PAST history - before
        // this tick's activity enters it. A collapsing tick must not mute
        // the very rule that measures the collapse (feedback loop).
        let playing = self.playing(s);
        // activity history: only counts while the window is visible - an
        // invisible window renders nothing meaningful
        if s.game_visible != Some(false) {
            if let Some(sm) = s.gpu.as_ref().and_then(|g| g.sm_pct) {
                self.sm_hist.push(sm);
                let overflow = self.sm_hist.len().saturating_sub(60);
                if overflow > 0 {
                    self.sm_hist.drain(0..overflow);
                }
            }
        }
        // track the highest memory clock actually seen while visible - the
        // gpu_mem_idle rule compares against THIS (theoretical maxima are
        // driver fiction on some cards and produced endless phantom cards)
        if s.game_visible != Some(false) {
            if let Some(mclk) = s.gpu.as_ref().and_then(|g| g.mclk) {
                let slot = self.gpu_observed_max_mclk.get_or_insert(0.0);
                if mclk > *slot {
                    *slot = mclk;
                }
            }
        }
        self.check_cpu_saturation(s, &mut evs);
        self.check_throttle(s, &mut evs);
        self.check_memory(s, &mut evs);
        self.check_disk(s, &mut evs);
        self.check_cpu_perf_cliff(s, &mut evs);
        // one baseline per tick for the GPU rules below (was: one sort per
        // rule). playing() above keeps its own pre-push computation on
        // purpose: it must decide on PAST history before this tick enters
        // it (see its feedback-loop comment), so sharing that value here
        // would change behavior. The two GPU rules both read post-push
        // history, so they share this one.
        let baseline = self.learned_baseline();
        self.check_gpu(s, &mut evs, playing, baseline);
        self.check_gpu_activity_cliff(s, &mut evs, playing, baseline);
        evs
    }

    /// Sustained processor-performance cliff (the "spike" fingerprint): a
    /// loaded CPU (>= proc_perf_load_gate) running well under its nominal
    /// speed for several consecutive seconds. Pure CPU-side evidence -
    /// runs on EVERY machine, GPU or not: it used to live at the bottom
    /// of the GPU cliff path, so AMD/Intel machines (no dmon feed, no GPU
    /// sample) could never reach it and the fingerprint was dead for them.
    /// Its own load gate keeps it quiet at idle (power saving legitimately
    /// drops perf when nothing runs).
    fn check_cpu_perf_cliff(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>) {
        if let (Some(perf), Some(cpu)) = (s.proc_perf, s.cpu_total) {
            if cpu >= self.th.proc_perf_load_gate && perf < (100.0 - self.th.spike_cpu_drop_pct) {
                self.spike_acc += 1;
                if self.spike_acc == self.th.spike_sustained_sec {
                    evs.push(EngineEvent {
                        kind: "spike".into(),
                        phase: Phase::Instant,
                        severity: Severity::Crit,
                        t: s.t.clone(),
                        duration_sec: None,
                        detail: format!(
                            "Sustained perf cliff: {:.0}% for {}s",
                            perf, self.spike_acc
                        ),
                    });
                }
            } else {
                self.spike_acc = 0;
            }
        } else {
            // missing readings break continuity: bad ticks around a blind
            // tick must never sum across the gap into a fake sustained
            // cliff (same reset discipline as the idle tick above)
            self.spike_acc = 0;
        }
    }

    /// Is the user actually PLAYING? Two gates, both required:
    /// 1. the game window is VISIBLE (None = not probed yet → conservative:
    ///    no GPU cards, because we cannot attribute desktop GPU activity)
    /// 2. sustained rendering activity - recent SM average at a healthy
    ///    share of the learned baseline. A lobby/result screen with the
    ///    window open is "alive process, no match".
    ///
    /// The share (not equality) matters: mid-cliff the average sags while
    /// the learned median holds - a strict avg>=baseline gate would mute
    /// cliff detection halfway through the very stutter we exist to catch.
    fn playing(&self, s: &Sample) -> bool {
        if s.game_visible != Some(true) {
            return false;
        }
        if self.sm_hist.len() < 10 {
            return false; // not enough evidence yet
        }
        let baseline = self.learned_baseline();
        let avg = self.sm_hist.iter().sum::<f64>() / self.sm_hist.len() as f64;
        avg >= baseline * ACTIVITY_GATE_RATIO
    }

    /// The machine's own QUIET level: the lower quartile (P25) of visible SM
    /// history once warm. Games are BIMODAL - combat renders at 40-50% while
    /// roaming/looting sits at 13-16% on the same machine (session #4: 1300
    /// ticks in the quiet band, 310 in the combat band). A median baseline
    /// rides between the two modes and misreads every mode TRANSITION as a
    /// collapse (16 false cliffs in one match); P25 latches onto the quiet
    /// mode, so transitions never fire and only true craters (1-5%) do.
    /// Clamped from below by the static floor.
    fn learned_baseline(&self) -> f64 {
        if self.sm_hist.len() < SM_BASELINE_WARMUP_TICKS {
            return SM_ACTIVITY_FLOOR;
        }
        let mut sorted = self.sm_hist.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let q1 = sorted[sorted.len() / 4];
        q1.max(SM_ACTIVITY_FLOOR)
    }

    /// Close all open conditions (session end) and return their "end" events.
    pub fn finish(&mut self, now_iso: &str) -> Vec<EngineEvent> {
        let keys: Vec<String> = self.active.keys().cloned().collect();
        let mut evs = Vec::new();
        for k in keys {
            if let Some((since, _)) = self.active.remove(&k) {
                let dur = (now_ms() - since) as f64 / 1000.0;
                evs.push(EngineEvent {
                    kind: k.clone(),
                    phase: Phase::End,
                    severity: Severity::Ok,
                    t: now_iso.to_string(),
                    duration_sec: Some(dur.max(0.0)),
                    detail: format!("{} ended", k.replace('_', " ")),
                });
            }
        }
        evs
    }

    // ---- condition helpers: hysteresis via active map ----------------------

    /// Rate gate for instant events: first emission passes, repeats within
    /// 60s are suppressed (the open condition, if any, already tells the
    /// story). Returns true when this tick may emit.
    fn instant_allowed(&mut self, key: &str) -> bool {
        const MIN_GAP_MS: i64 = 60_000;
        let now = now_ms();
        match self.last_instant.get(key) {
            Some(&last) if now - last < MIN_GAP_MS => false,
            _ => {
                self.last_instant.insert(key.to_string(), now);
                true
            }
        }
    }

    fn condition(
        &mut self,
        key: &str,
        sev: Severity,
        active_now: bool,
        detail: String,
        t: &str,
        evs: &mut Vec<EngineEvent>,
    ) {
        let was = self.active.contains_key(key);
        match (active_now, was) {
            (true, false) => {
                self.active.insert(key.to_string(), (now_ms(), sev));
                evs.push(EngineEvent {
                    kind: key.to_string(),
                    phase: Phase::Start,
                    severity: sev,
                    t: t.to_string(),
                    duration_sec: None,
                    detail,
                });
            }
            (true, true) => {
                // ESCALATION: the condition is still open and got WORSE
                // (warn crossed into crit). The card must not stay frozen
                // at the severity it happened to open with - a saturation
                // that opened at 86% then pegged 99% is a high card, not
                // medium. The diagnoser keeps the WORST event severity.
                if let Some((_since, open_sev)) = self.active.get_mut(key) {
                    if *open_sev != Severity::Crit && sev == Severity::Crit {
                        *open_sev = Severity::Crit;
                        evs.push(EngineEvent {
                            kind: key.to_string(),
                            // Instant: not a new condition, an upgrade of
                            // the open one - no Start/End pair to close
                            phase: Phase::Instant,
                            severity: Severity::Crit,
                            t: t.to_string(),
                            duration_sec: None,
                            detail,
                        });
                    }
                }
            }
            (false, true) => {
                // same shape as finish() - remove returns the map entry, and
                // a missing key here would be a logic bug, not a panic case
                if let Some((since, _)) = self.active.remove(key) {
                    let dur = (now_ms() - since) as f64 / 1000.0;
                    evs.push(EngineEvent {
                        kind: key.to_string(),
                        phase: Phase::End,
                        severity: Severity::Ok,
                        t: t.to_string(),
                        duration_sec: Some(dur.max(0.0)),
                        detail,
                    });
                }
            }
            _ => {}
        }
    }

    fn check_cpu_saturation(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>) {
        let Some(cpu) = s.cpu_total else { return };
        let active = cpu >= self.th.cpu_saturation_pct;
        let sev = if cpu >= 95.0 {
            Severity::Crit
        } else {
            Severity::Warn
        };
        let detail = if active {
            format!("CPU at {:.0}%", cpu)
        } else {
            String::new()
        };
        self.condition("cpu_saturation", sev, active, detail, &s.t, evs);
    }

    fn check_throttle(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>) {
        let (Some(perf), Some(cpu)) = (s.proc_perf, s.cpu_total) else {
            return;
        };
        let active = perf < self.th.proc_perf_floor_pct && cpu >= self.th.proc_perf_load_gate;
        let detail = if active {
            format!(
                "CPU frequency at {:.0}% of nominal under {:.0}% load",
                perf, cpu
            )
        } else {
            String::new()
        };
        self.condition("cpu_throttle", Severity::Crit, active, detail, &s.t, evs);
    }

    fn check_memory(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>) {
        let Some(avail) = s.avail_mb else { return };
        let active = avail < self.th.avail_mem_floor_mb;
        let sev = if avail < self.th.avail_mem_floor_mb / 2.0 {
            Severity::Crit
        } else {
            Severity::Warn
        };
        let detail = if active {
            format!("Only {:.0} MB RAM available", avail)
        } else {
            String::new()
        };
        self.condition("mem_pressure", sev, active, detail, &s.t, evs);

        // Hard faults: instant events when spiking - but NOT while the
        // churn or disk-queue condition is already open describing the
        // same storm. A 10-minute sustained storm used to emit ~600
        // near-identical instants (one per tick), polluting events.json,
        // evicting other kinds from the capped feed, and double-counting
        // evidence in the disk_wait bucket. The condition's Start/End
        // already tells the story; the instant is for the FIRST ticks,
        // before any condition owns the narrative.
        if let Some(pi) = s.pages_in {
            if pi > self.th.hard_faults_per_sec
                && !self.active.contains_key("paging_churn")
                && !self.active.contains_key("disk_queue")
                && self.instant_allowed("hard_faults")
            {
                evs.push(EngineEvent {
                    kind: "hard_faults".into(),
                    phase: Phase::Instant,
                    severity: Severity::Warn,
                    t: s.t.clone(),
                    duration_sec: None,
                    detail: format!("Active pagefile reads: {:.0}/s", pi),
                });
            }
        }

        // PAGING CHURN - the observed-but-unclassified pattern from two real
        // sessions: sustained hard faults (300-1900/s) with a FLAT disk
        // queue (~0) and plenty of free RAM (20 GB free of 32). That shape
        // is NOT memory pressure (nothing is starved) and NOT a disk storm
        // (nothing is queued): it is the memory manager trimming game
        // working sets to standby and the game faulting them back in. The
        // old engine had no bucket for this - if it ever earned a card, it
        // would have been mislabeled "disk_wait / memory pressure". This
        // rule is an OBSERVATION with its own honest name; the diagnoser
        // decides (correlation rules) whether it explains a stutter.
        // Sustained-churn gate: 3+ consecutive ticks above the hard-fault
        // threshold, while queue and RAM stay healthy - one noisy tick is
        // the existing instant event, not churn.
        let churning_now = match (s.pages_in, s.disk_queue) {
            (Some(pi), Some(q)) => {
                pi > self.th.hard_faults_per_sec
                    && q < self.th.disk_queue_len
                    && avail >= self.th.avail_mem_floor_mb
            }
            // missing paging counters: no evidence either way - do not open,
            // but an already-open window still needs its chance to close
            _ => false,
        };
        if churning_now {
            self.churn_acc += 1;
            if self.churn_acc == PAGING_CHURN_MIN_TICKS {
                evs.push(EngineEvent {
                    kind: "paging_churn".into(),
                    phase: Phase::Start,
                    severity: Severity::Warn,
                    t: s.t.clone(),
                    duration_sec: None,
                    detail: format!(
                        "Background paging: {:.0} reads/s with healthy disk/RAM",
                        s.pages_in.unwrap_or(0.0)
                    ),
                });
                // open the condition so hysteresis tracks it like the rest
                self.active
                    .insert("paging_churn".into(), (now_ms(), Severity::Warn));
            }
        } else {
            if self.churn_acc >= PAGING_CHURN_MIN_TICKS {
                let (since, _) = self
                    .active
                    .remove("paging_churn")
                    .unwrap_or((now_ms(), Severity::Warn));
                let dur = (now_ms() - since) as f64 / 1000.0;
                evs.push(EngineEvent {
                    kind: "paging_churn".into(),
                    phase: Phase::End,
                    severity: Severity::Ok,
                    t: s.t.clone(),
                    duration_sec: Some(dur.max(0.0)),
                    detail: String::new(),
                });
            }
            self.churn_acc = 0;
        }
    }

    fn check_disk(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>) {
        let Some(q) = s.disk_queue else { return };
        let active = q >= self.th.disk_queue_len;
        let sev = if q >= self.th.disk_queue_len * 2.0 {
            Severity::Crit
        } else {
            Severity::Warn
        };
        let detail = if active {
            format!("Disk queue length {:.1}", q)
        } else {
            String::new()
        };
        self.condition("disk_queue", sev, active, detail, &s.t, evs);

        if let Some(busy) = s.disk_busy_pct {
            if busy >= self.th.disk_busy_pct && self.instant_allowed("disk_busy") {
                evs.push(EngineEvent {
                    kind: "disk_busy".into(),
                    phase: Phase::Instant,
                    severity: Severity::Warn,
                    t: s.t.clone(),
                    duration_sec: None,
                    detail: format!("Disk {busy:.0}% busy"),
                });
            }
        }
    }

    fn check_gpu(&mut self, s: &Sample, evs: &mut Vec<EngineEvent>, playing: bool, baseline: f64) {
        // GPU rules are only meaningful in real play. Minimized window,
        // missing GPU sample, or a static screen (lobby) means the dGPU's
        // clock drops are driver behavior, not the user's problem. Any
        // condition opened before the pause must CLOSE here, or the card
        // stays frozen open until session end.
        let Some(g) = s.gpu.as_ref() else {
            self.close_gpu_conditions(&s.t, evs);
            return;
        };
        if !playing {
            self.close_gpu_conditions(&s.t, evs);
            return;
        }

        // GPU temp
        if let Some(temp) = g.temp {
            let active = temp >= self.th.gpu_temp_warn_c;
            let sev = if temp >= self.th.gpu_temp_crit_c {
                Severity::Crit
            } else {
                Severity::Warn
            };
            let detail = if active {
                format!("GPU temperature {:.0}C", temp)
            } else {
                String::new()
            };
            self.condition("gpu_temp", sev, active, detail, &s.t, evs);
        } else {
            self.condition("gpu_temp", Severity::Warn, false, String::new(), &s.t, evs);
        }

        // GPU core clock ratio to max (chronic low clock while gaming)
        if let (Some(pclk), Some(max)) = (g.pclk, self.gpu_max_gr) {
            if max > 0.0 {
                let ratio = pclk / max * 100.0;
                let active = ratio < self.th.gpu_clock_floor_pct;
                let sev = if ratio < self.th.gpu_clock_floor_pct / 2.0 {
                    Severity::Crit
                } else {
                    Severity::Warn
                };
                let detail = if active {
                    format!("GPU core at {:.0} MHz ({:.0}% of max)", pclk, ratio)
                } else {
                    String::new()
                };
                self.condition("gpu_clock_low", sev, active, detail, &s.t, evs);
            } else {
                self.condition(
                    "gpu_clock_low",
                    Severity::Warn,
                    false,
                    String::new(),
                    &s.t,
                    evs,
                );
            }
        } else {
            self.condition(
                "gpu_clock_low",
                Severity::Warn,
                false,
                String::new(),
                &s.t,
                evs,
            );
        }

        // GPU memory wake: low mclk while ACTUALLY RENDERING -> hitch on
        // transition. The reference clock is the highest mclk OBSERVED this
        // session (fed in feed()), not the theoretical max - drivers on some
        // cards never come near the queried max, and comparing against it
        // produced endless phantom "wake" cards (12 per session on a Quadro
        // M2000M whose mclk sits at ~849 of a nominal 2505).
        // "Actually rendering" = the playing gate (learned baseline) AND a
        // tick at a healthy share of that baseline - a static sm>25 floor
        // would blind the rule on emulator GPUs whose normal is ~16%, while
        // an absolute-free check would let light scenes (menus, 10% of a 50%
        // baseline) masquerade as rendering.
        // Before any mclk was observed (warmup) the rule stays silent - an
        // event with zero reference would be fabricated evidence.
        if let (Some(mclk), Some(max)) = (g.mclk, self.gpu_observed_max_mclk) {
            if max > 0.0 {
                let rendering_now = playing
                    && g.sm_pct
                        .map(|sm| sm >= baseline * ACTIVITY_GATE_RATIO)
                        .unwrap_or(false);
                let active = rendering_now && mclk < max * 0.5;
                let detail = if active {
                    format!("GPU memory clock idle at {:.0} MHz while rendering", mclk)
                } else {
                    String::new()
                };
                self.condition("gpu_mem_idle", Severity::Warn, active, detail, &s.t, evs);
            } else {
                self.condition(
                    "gpu_mem_idle",
                    Severity::Warn,
                    false,
                    String::new(),
                    &s.t,
                    evs,
                );
            }
        } else {
            self.condition(
                "gpu_mem_idle",
                Severity::Warn,
                false,
                String::new(),
                &s.t,
                evs,
            );
        }
    }

    /// Close any open GPU condition when GPU monitoring pauses (window
    /// minimized, sample missing, lobby/static screen). No-op when nothing
    /// is open (`condition` only emits on an active -> inactive transition).
    fn close_gpu_conditions(&mut self, t: &str, evs: &mut Vec<EngineEvent>) {
        for key in ["gpu_temp", "gpu_clock_low", "gpu_mem_idle"] {
            self.condition(key, Severity::Warn, false, String::new(), t, evs);
        }
    }

    /// The killer fingerprint - now honest about what it measures: a sharp
    /// drop in GPU activity to a DEEP CRATER, relative to the machine's own
    /// learned quiet-level baseline. We do not measure frame time; the event
    /// is named for the measurement (an activity cliff), not for a claim.
    /// Both axes must agree: under CLIFF_DEEP_RATIO of baseline AND under
    /// CLIFF_DEEP_ABS - the relative axis alone misfires on mode
    /// transitions (12-15% quiet band vs a 40s combat-flavored baseline),
    /// the absolute axis alone misfires on light scenes of low-baseline
    /// GPUs. One event per collapse: continuation ticks never re-emit.
    fn check_gpu_activity_cliff(
        &mut self,
        s: &Sample,
        evs: &mut Vec<EngineEvent>,
        playing: bool,
        baseline: f64,
    ) {
        let Some(g) = s.gpu.as_ref() else { return };
        // not in real play: reset the running comparison so the return to
        // the game never reads as one giant cliff (idle SM -> live SM)
        if !playing {
            self.prev_sm = None;
            self.cliff_fired = false;
            return;
        }
        let Some(sm) = g.sm_pct else {
            self.prev_sm = None;
            self.cliff_fired = false;
            return;
        };
        let deep_floor = baseline * CLIFF_DEEP_RATIO;
        let prev = self.prev_sm.replace(sm);

        let deep = sm < deep_floor && sm < CLIFF_DEEP_ABS;
        if deep {
            // ONE event per collapse: the first qualifying tick emits, later
            // ticks of the same crater are continuation, not new events
            if !self.cliff_fired {
                // shared gate (Thresholds::others_ok) - the machine-tuned
                // rule the diagnoser agrees with, applied to THIS sample:
                // the classification is decided HERE, at emit time, and the
                // event kind carries it. Nothing downstream re-derives it
                // from later machine state.
                let others_ok = self.th.others_ok(s.disk_queue, s.cpu_total, s.avail_mb);
                let (kind, detail) = if others_ok {
                    (
                        "gpu_activity_cliff",
                        format!(
                            "GPU activity collapsed: {:.0}% -> {:.0}% (quiet level {:.0}%) with healthy CPU/disk/RAM",
                            prev.unwrap_or(baseline), sm, baseline
                        ),
                    )
                } else {
                    (
                        "gpu_activity_cliff_loaded",
                        format!(
                            "GPU activity collapsed under load: {:.0}% -> {:.0}% (quiet level {:.0}%)",
                            prev.unwrap_or(baseline), sm, baseline
                        ),
                    )
                };
                evs.push(EngineEvent {
                    kind: kind.into(),
                    phase: Phase::Instant,
                    severity: Severity::Crit,
                    t: s.t.clone(),
                    duration_sec: None,
                    detail,
                });
                self.cliff_fired = true;
            }
        } else {
            self.cliff_fired = false;
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_disk_busy_rate_limited_to_one_per_minute() {
        // 10 ticks of sustained disk_busy must emit 1 instant, not 10
        let th = Thresholds {
            disk_busy_pct: 10.0,
            ..Thresholds::default()
        };
        let mut d = Detector::new(th);
        let mk = |t: &str| Sample {
            t: t.into(),
            cpu_total: Some(10.0),
            proc_perf: Some(100.0),
            avail_mb: Some(8192.0),
            pages_in: Some(0.0),
            disk_queue: Some(0.0),
            disk_busy_pct: Some(99.0),
            gpu: None,
            emu: vec![],
            game_visible: None,
        };
        let first = d.feed(&mk("2026-08-31T00:00:00.000Z"));
        assert_eq!(
            first.iter().filter(|e| e.kind == "disk_busy").count(),
            1,
            "first storm tick emits"
        );
        for i in 1..10 {
            let evs = d.feed(&mk(&format!("2026-08-31T00:00:{i:02}.000Z")));
            assert_eq!(
                evs.iter().filter(|e| e.kind == "disk_busy").count(),
                0,
                "sustained storm must not re-emit within the minute (tick {i})"
            );
        }
    }

    #[test]
    fn others_ok_gate_agrees_on_ram_pressure() {
        // the shared gate (Thresholds::others_ok), machine-tuned: the bars
        // are the session's own thresholds, not static numbers - detector
        // and diagnoser must classify the same collapse the same way.
        // Default thresholds: queue < 2.0, cpu < 85, avail > 2048.
        let th = Thresholds::default();
        assert!(th.others_ok(Some(0.1), Some(50.0), Some(4096.0)));
        assert!(!th.others_ok(Some(0.1), Some(50.0), Some(1024.0))); // RAM pressure
        assert!(!th.others_ok(Some(2.0), Some(50.0), Some(4096.0))); // disk load
        assert!(!th.others_ok(Some(0.1), Some(95.0), Some(4096.0))); // cpu load
                                                                     // missing counters abstain as healthy - never blame load blind
        assert!(th.others_ok(None, None, None));
    }

    #[test]
    fn others_ok_gate_is_machine_tuned() {
        // a multi-disk machine (queue bar 2.0) and a big-RAM machine
        // (floor 4096): the gate must use THEIR bars. A static 0.5 queue
        // bar called this healthy 2-disk machine "loaded"; a static 2048
        // RAM bar read a mem_pressure machine (3 GB free of 64) healthy.
        let multi_disk = Thresholds::for_machine(super::super::types::MachineProfile {
            total_mem_mb: 16_384.0,
            disk_count: 4,
        });
        assert!(
            multi_disk.others_ok(Some(1.5), Some(50.0), Some(6000.0)),
            "queue 1.5 is under a 4-spindle machine's own bar (4.0), not loaded"
        );
        let big_ram = Thresholds::for_machine(super::super::types::MachineProfile {
            total_mem_mb: 65_536.0,
            disk_count: 1,
        });
        // 6 GB free on a 64 GB machine: above its own floor (~4 GB) - healthy
        assert!(big_ram.others_ok(Some(0.1), Some(50.0), Some(6000.0)));
        // 3 GB free on the same machine: UNDER its floor - loaded, even
        // though a static 2048 bar would have read it healthy
        assert!(!big_ram.others_ok(Some(0.1), Some(50.0), Some(3000.0)));
    }

    fn sample(cpu: f64, perf: f64, avail: f64, q: f64, sm: Option<f64>) -> Sample {
        Sample {
            t: "2026-08-31T00:00:00.000Z".into(),
            cpu_total: Some(cpu),
            proc_perf: Some(perf),
            avail_mb: Some(avail),
            pages_in: None,
            disk_queue: Some(q),
            disk_busy_pct: Some(5.0),
            gpu: sm.map(|v| super::super::types::GpuSample {
                sm_pct: Some(v),
                ..Default::default()
            }),
            emu: vec![],
            game_visible: None,
        }
    }

    /// Test helper: set hard faults on a sample.
    trait WithPagesIn {
        fn with_pages_in(self, pi: f64) -> Sample;
    }
    impl WithPagesIn for Sample {
        fn with_pages_in(mut self, pi: f64) -> Sample {
            self.pages_in = Some(pi);
            self
        }
    }

    /// A sample from a VISIBLE window (the only state where GPU rules run).
    fn live_sample(sm: f64) -> Sample {
        let mut s = sample(50.0, 119.0, 20000.0, 0.0, Some(sm));
        s.game_visible = Some(true);
        s
    }

    /// A visible sample that also carries an mclk (mem-idle warmup).
    fn live_sample_mclk(sm: f64, mclk: f64) -> Sample {
        let mut s = live_sample(sm);
        s.gpu.as_mut().unwrap().mclk = Some(mclk);
        s
    }

    /// Warm the activity gate: 12 visible samples at the given SM level.
    fn warm_playing(d: &mut Detector, sm: f64) {
        for _ in 0..12 {
            d.feed(&live_sample(sm));
        }
    }

    /// Full warmup: enough ticks for the learned baseline (median) to engage.
    fn warm_baseline(d: &mut Detector, sm: f64) {
        for _ in 0..SM_BASELINE_WARMUP_TICKS {
            d.feed(&live_sample(sm));
        }
    }

    #[test]
    fn saturation_and_recovery() {
        let mut d = Detector::new(Thresholds::default());
        let e1 = d.feed(&sample(90.0, 120.0, 20000.0, 0.1, None));
        assert!(e1
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.phase == Phase::Start));
        let e2 = d.feed(&sample(40.0, 120.0, 20000.0, 0.1, None));
        assert!(e2
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.phase == Phase::End));
    }

    #[test]
    fn severity_escalates_while_open() {
        // opened at 90 (warn), deepened to 99 (crit line) while STILL OPEN:
        // an escalation event must raise the card, and the diagnoser keeps
        // the worst severity (crit -> high card)
        let mut d = Detector::new(Thresholds::default());
        let e1 = d.feed(&sample(90.0, 120.0, 20000.0, 0.1, None));
        assert!(e1
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.severity == Severity::Warn));
        let e2 = d.feed(&sample(99.0, 120.0, 20000.0, 0.1, None));
        assert!(
            e2.iter().any(|e| e.kind == "cpu_saturation"
                && e.severity == Severity::Crit
                && e.phase == Phase::Instant),
            "the crit crossing while open must emit an escalation event"
        );
        // and only ONE escalation, not one per crit tick
        let e3 = d.feed(&sample(99.0, 120.0, 20000.0, 0.1, None));
        assert!(!e3
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.phase == Phase::Instant));
        // the end still pairs with the (single) open condition
        let e4 = d.feed(&sample(40.0, 120.0, 20000.0, 0.1, None));
        assert!(e4
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.phase == Phase::End));
    }

    #[test]
    fn throttle_detect() {
        let mut d = Detector::new(Thresholds::default());
        let e = d.feed(&sample(80.0, 60.0, 20000.0, 0.1, None));
        assert!(e
            .iter()
            .any(|e| e.kind == "cpu_throttle" && e.severity == Severity::Crit));
    }

    // ---- spike: the sustained CPU perf cliff, with and without a GPU ----

    #[test]
    fn spike_fires_without_any_gpu_sample() {
        // the AMD/Intel machine: no dmon feed, s.gpu is None. The spike
        // fingerprint is pure CPU evidence and MUST still fire - it used to
        // sit behind the GPU early-return and was dead for these machines.
        let mut d = Detector::new(Thresholds::default());
        for i in 0..(d.th.spike_sustained_sec - 1) {
            let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None)); // sm=None
            assert!(
                !e.iter().any(|e| e.kind == "spike"),
                "tick {i}: not sustained yet"
            );
        }
        let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        assert!(e
            .iter()
            .any(|e| e.kind == "spike" && e.severity == Severity::Crit));
    }

    #[test]
    fn spike_resets_when_load_drops() {
        // the load gate is part of the fingerprint: a perf dip at idle is
        // normal power saving, only a LOADED CPU slowing down counts
        let mut d = Detector::new(Thresholds::default());
        for _ in 0..2 {
            d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        }
        let e = d.feed(&sample(20.0, 80.0, 20000.0, 0.1, None)); // idle tick
        assert!(!e.iter().any(|e| e.kind == "spike"));
        let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        assert!(!e.iter().any(|e| e.kind == "spike")); // accumulator restarted
        let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        assert!(!e.iter().any(|e| e.kind == "spike"));
        let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        assert!(e.iter().any(|e| e.kind == "spike")); // 3 loaded ticks again
    }

    #[test]
    fn spike_resets_across_a_data_gap() {
        // bad ticks, one blind tick (no perf reading), then bad ticks:
        // the gap restarts the count, so the run after it is fresh and
        // must complete a FULL sustained run to fire, never inherit the
        // ticks from before the gap
        let mut d = Detector::new(Thresholds::default());
        for _ in 0..(d.th.spike_sustained_sec - 1) {
            let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
            assert!(!e.iter().any(|e| e.kind == "spike"));
        }
        let mut blind = sample(80.0, 80.0, 20000.0, 0.1, None);
        blind.proc_perf = None;
        let e = d.feed(&blind);
        assert!(!e.iter().any(|e| e.kind == "spike"));
        for _ in 0..(d.th.spike_sustained_sec - 1) {
            let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
            assert!(!e.iter().any(|e| e.kind == "spike"));
        }
        // ... and the tick that completes the FRESH run fires honestly
        let e = d.feed(&sample(80.0, 80.0, 20000.0, 0.1, None));
        assert!(e.iter().any(|e| e.kind == "spike"));
    }

    // ---- paging churn: the healthy-RAM background paging fingerprint -------

    /// A churning sample: hard faults high, queue flat, RAM plentiful.
    fn churn_sample(pi: f64) -> Sample {
        sample(55.0, 119.0, 20000.0, 0.1, None).with_pages_in(pi)
    }

    #[test]
    fn sustained_churn_opens_and_closes() {
        // two real sessions: 300-1900 reads/s for minutes with a flat queue
        // and 20 GB free. 3+ consecutive ticks open the condition; recovery
        // closes it with the measured duration.
        let mut d = Detector::new(Thresholds::default());
        for _ in 0..2 {
            let e = d.feed(&churn_sample(700.0));
            assert!(!e.iter().any(|e| e.kind == "paging_churn"));
        }
        let e3 = d.feed(&churn_sample(700.0));
        assert!(e3
            .iter()
            .any(|e| e.kind == "paging_churn" && e.phase == Phase::Start));
        let e4 = d.feed(&churn_sample(800.0)); // continues, no duplicate
        assert!(!e4.iter().any(|e| e.kind == "paging_churn"));
        let end = d.feed(&sample(55.0, 119.0, 20000.0, 0.1, None));
        assert!(end
            .iter()
            .any(|e| e.kind == "paging_churn" && e.phase == Phase::End));
    }

    #[test]
    fn churn_under_real_pressure_is_not_churn() {
        // the guard: high faults + LOW available RAM = classic mem_pressure
        // territory - the churn rule must stay silent so the story stays
        // "memory shortage", not "background reordering"
        let mut d = Detector::new(Thresholds::default());
        for _ in 0..5 {
            let e = d.feed(&sample(55.0, 119.0, 800.0, 0.1, None).with_pages_in(900.0));
            assert!(
                !e.iter().any(|e| e.kind == "paging_churn"),
                "starved RAM means mem_pressure owns the story"
            );
        }
    }

    #[test]
    fn churn_with_busy_disk_is_not_churn() {
        // the other guard: faults + a LOADED queue = a disk storm - again,
        // disk_wait owns that story; churn must not speak over it
        let mut d = Detector::new(Thresholds::default());
        for _ in 0..5 {
            let e = d.feed(&sample(55.0, 119.0, 20000.0, 6.0, None).with_pages_in(900.0));
            assert!(
                !e.iter().any(|e| e.kind == "paging_churn"),
                "a queued disk means disk_wait owns the story"
            );
        }
    }

    #[test]
    fn one_churn_tick_is_just_hard_faults() {
        // a single spiking tick: the classic instant event, never churn
        let mut d = Detector::new(Thresholds::default());
        let e = d.feed(&churn_sample(600.0));
        assert!(!e.iter().any(|e| e.kind == "paging_churn"));
        assert!(e.iter().any(|e| e.kind == "hard_faults"));
    }

    #[test]
    fn disk_storm() {
        let mut d = Detector::new(Thresholds::default());
        let mut s = sample(60.0, 119.0, 20000.0, 5.0, None);
        s.pages_in = Some(800.0);
        let e = d.feed(&s);
        assert!(e
            .iter()
            .any(|e| e.kind == "disk_queue" && e.phase == Phase::Start));
        assert!(e.iter().any(|e| e.kind == "hard_faults"));
    }

    // ---- gpu_activity_cliff: relative, honest, session-2-tuned ----------------

    #[test]
    fn cliff_fires_on_sustained_collapse_below_learned_baseline() {
        // session #1's MISSED stutter: baseline 15% (real emulator level),
        // SM collapses to 4-5% for 4-5 seconds. Old rule required prev>40
        // and missed it entirely; the learned-baseline rule must catch it.
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 15.0); // learn: this machine renders at ~15%

        d.feed(&live_sample(15.0));
        let e1 = d.feed(&live_sample(5.0)); // deep tick 1 (25-33% of baseline)
        assert!(e1
            .iter()
            .any(|e| e.kind == "gpu_activity_cliff" && e.severity == Severity::Crit));
        let e2 = d.feed(&live_sample(4.0)); // tick 2 - no duplicate event
        assert_eq!(
            e2.iter()
                .filter(|e| e.kind.starts_with("gpu_activity_cliff"))
                .count(),
            0,
            "one cliff = one event, not one per tick"
        );
    }

    #[test]
    fn lone_deep_tick_fires_cliff() {
        // session #2 ground truth: 8 of 9 real stutters lasted exactly ONE
        // 1 Hz tick (SM 15-16 -> 3-5). A single deep crater IS the stutter.
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 16.0);

        d.feed(&live_sample(16.0));
        let e = d.feed(&live_sample(4.0)); // 25% of baseline → deep
        assert!(e
            .iter()
            .any(|e| e.kind == "gpu_activity_cliff" && e.severity == Severity::Crit));
    }

    #[test]
    fn mode_transition_is_never_a_cliff() {
        // session #4's FALSE pattern (16 times in one match): combat at
        // 40-50% ends, SM settles into the 12-15% roaming band. The quiet
        // band is ABOVE the deep floor (40% of a 40% quiet level = 16) and
        // above the absolute axis (10) - a mode transition, never a crater.
        // No number of consecutive quiet ticks may fire a cliff.
        let mut d = Detector::new(Thresholds::default());
        // build a mixed history like a real match: quiet ticks dominate,
        // combat bursts ride on top - P25 latches onto the quiet band (40)
        let quiet = 40.0;
        for i in 0..40 {
            let s = if i % 4 == 0 {
                live_sample(48.0)
            } else {
                live_sample(quiet)
            };
            d.feed(&s);
        }
        d.feed(&live_sample(48.0)); // last combat tick
        for _ in 0..10 {
            let e = d.feed(&live_sample(13.0)); // roaming band
            assert!(
                !e.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")),
                "combat->roaming is a mode transition, not a collapse"
            );
        }
    }

    #[test]
    fn light_scene_dip_on_low_baseline_gpu_is_not_a_cliff() {
        // a light scene (menus, map) at 8-9% on a GPU whose quiet level is
        // 16: under the absolute axis (10) but ABOVE 40% of the baseline
        // (6.4) - the relative axis rejects it; light scenes are not craters
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 16.0);
        d.feed(&live_sample(16.0));
        let e = d.feed(&live_sample(9.0)); // 56% of baseline
        assert!(
            !e.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")),
            "a light scene at half the quiet level is not a stutter"
        );
    }

    #[test]
    fn burst_then_baseline_is_not_a_cliff() {
        // session #1's FALSE pattern: a 47% burst ends, SM returns to the
        // 14% baseline. The return is NOT a collapse - no cliff may fire.
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 14.0); // the machine's normal
        d.feed(&live_sample(47.0)); // burst (e.g. plane drop)
        let e = d.feed(&live_sample(14.0)); // back to baseline
        assert!(
            !e.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")),
            "a burst ending is the baseline resuming, not a cliff"
        );
    }

    #[test]
    fn shallow_noise_dip_near_floor_is_not_a_cliff() {
        // a dip hovering just under the cliff floor that recovers: sampling
        // noise at 1 Hz - neither deep enough alone nor sustained
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 40.0); // floor = 14, deep = 10

        d.feed(&live_sample(40.0));
        let e1 = d.feed(&live_sample(13.5)); // just under floor
        assert!(!e1.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")));
        let e2 = d.feed(&live_sample(40.0)); // recovered immediately
        assert!(!e2.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")));
    }

    #[test]
    fn cliff_under_load_reports_loaded_variant() {
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 40.0);

        d.feed(&live_sample(40.0));
        let mut low1 = live_sample(5.0);
        low1.cpu_total = Some(95.0); // CPU saturated → loaded variant
        let e = d.feed(&low1);
        assert!(e
            .iter()
            .any(|e| e.kind == "gpu_activity_cliff_loaded" && e.severity == Severity::Crit));
    }

    // ---- gpu_mem_idle: observed-max reference + warmup ------------------------

    #[test]
    fn gpu_mem_idle_uses_observed_max_not_theoretical() {
        // the Quadro case: theoretical mem max 2505 MHz, but the card's
        // real in-game mclk is ~849-1110. mclk 800 must NOT be "idle" -
        // it's within normal for this card (old rule: 12 phantom cards).
        let mut d = Detector::new(Thresholds::default());
        d.set_gpu_max(1137.0, 2505.0); // theoretical - must be ignored now
        warm_baseline(&mut d, 40.0);
        // observed max becomes 1110 (fed via live samples)
        for _ in 0..3 {
            d.feed(&live_sample_mclk(40.0, 1110.0));
        }
        let e = d.feed(&live_sample_mclk(40.0, 849.0)); // normal in-game clock
        assert!(
            !e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "849 of an observed 1110 is normal, not a wake event"
        );
    }

    #[test]
    fn gpu_mem_idle_fires_on_true_idle_after_warmup() {
        // the REAL wake pattern: card ran at 1110, then dropped to 405
        // (desktop idle level) while rendering - a genuine power-state event
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 40.0);
        for _ in 0..3 {
            d.feed(&live_sample_mclk(40.0, 1110.0));
        }
        let e = d.feed(&live_sample_mclk(40.0, 405.0));
        assert!(e.iter().any(|e| e.kind == "gpu_mem_idle"));
    }

    #[test]
    fn gpu_mem_idle_silent_before_mclk_observed() {
        // warmup: no mclk seen yet → no reference → the rule must stay
        // silent rather than invent evidence from nothing
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 40.0);
        let e = d.feed(&live_sample_mclk(40.0, 300.0));
        assert!(
            !e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "no observed clock yet - silence is the honest answer"
        );
    }

    #[test]
    fn finish_closes_open_conditions() {
        let mut d = Detector::new(Thresholds::default());
        d.feed(&sample(90.0, 120.0, 20000.0, 0.1, None));
        let e = d.finish("2026-08-31T00:01:00.000Z");
        assert!(e
            .iter()
            .any(|e| e.kind == "cpu_saturation" && e.phase == Phase::End));
    }

    // ---- visibility + activity gates (the desktop/lobby phantom fix) ----

    #[test]
    fn minimized_window_mutes_gpu_rules() {
        let mut d = Detector::new(Thresholds::default());
        d.set_gpu_max(1137.0, 2505.0);
        warm_baseline(&mut d, 50.0);
        for _ in 0..3 {
            d.feed(&live_sample_mclk(50.0, 1110.0)); // establish observed max
        }
        let mut bg = live_sample_mclk(50.0, 300.0);
        bg.game_visible = Some(false); // minimized → desktop activity
        let e = d.feed(&bg);
        assert!(
            !e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "a minimized window must never produce GPU-wake cards"
        );
    }

    #[test]
    fn unprobed_visibility_mutes_gpu_rules() {
        let mut d = Detector::new(Thresholds::default());
        // game_visible = None (probe not back yet) → conservative silence
        let mut s = sample(40.0, 119.0, 20000.0, 0.0, Some(30.0));
        s.game_visible = None;
        s.gpu.as_mut().unwrap().mclk = Some(300.0);
        let e = d.feed(&s);
        assert!(!e.iter().any(|e| e.kind == "gpu_mem_idle"));
    }

    #[test]
    fn static_screen_mutes_gpu_rules() {
        let mut d = Detector::new(Thresholds::default());
        // window visible but SM average below the floor → lobby/result screen
        warm_playing(&mut d, 3.0);
        let mut s = live_sample(3.0);
        s.gpu.as_mut().unwrap().mclk = Some(300.0);
        let e = d.feed(&s);
        assert!(
            !e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "a lobby (open window, no rendering) is not a match"
        );
    }

    #[test]
    fn returning_from_minimized_does_not_fire_cliff() {
        let mut d = Detector::new(Thresholds::default());
        // warm up playing, minimize for a while (SM drops to idle), come back
        warm_baseline(&mut d, 50.0);
        let mut bg = live_sample(1.0);
        bg.game_visible = Some(false);
        d.feed(&bg);
        d.feed(&bg);
        // back in the game: SM returns - must NOT read as a "cliff recovery"
        let e = d.feed(&live_sample(50.0));
        assert!(
            !e.iter().any(|e| e.kind.starts_with("gpu_activity_cliff")),
            "baseline resets on pause - the return is not a cliff"
        );
    }

    #[test]
    fn light_scene_below_25pct_sm_does_not_fire_mem_idle() {
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 50.0);
        for _ in 0..3 {
            d.feed(&live_sample_mclk(50.0, 1110.0)); // observed max: 1110
        }
        // one light scene tick with idle clocks and SM 10% - menus territory
        let e = d.feed(&live_sample_mclk(10.0, 405.0));
        assert!(
            !e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "SM under 25% with idle clocks is light-scene driver behavior, not a wake hitch"
        );
    }

    #[test]
    fn gpu_conditions_close_when_play_pauses_or_sample_disappears() {
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 50.0);
        let mut hot = live_sample(50.0);
        hot.gpu.as_mut().unwrap().temp = Some(95.0);
        let e = d.feed(&hot);
        assert!(
            e.iter()
                .any(|e| e.kind == "gpu_temp" && e.phase == Phase::Start),
            "hot GPU during play opens the condition"
        );
        // minimized window: the open GPU condition must close, never stay
        // frozen open until session end
        let mut bg = hot.clone();
        bg.game_visible = Some(false);
        let e = d.feed(&bg);
        assert!(
            e.iter()
                .any(|e| e.kind == "gpu_temp" && e.phase == Phase::End),
            "pausing play must close the open GPU condition"
        );
        // reopen, then lose the GPU sample entirely (dmon dies): still closes
        let e = d.feed(&hot);
        assert!(e
            .iter()
            .any(|e| e.kind == "gpu_temp" && e.phase == Phase::Start));
        let mut gone = hot.clone();
        gone.gpu = None;
        let e = d.feed(&gone);
        assert!(
            e.iter()
                .any(|e| e.kind == "gpu_temp" && e.phase == Phase::End),
            "a missing GPU sample must close open GPU conditions"
        );
    }

    #[test]
    fn learned_baseline_adapts_to_low_smgpu() {
        // an emulator GPU that renders at 16%: after warmup the baseline is
        // 16 (not the static floor 15) and the playing gate accepts it -
        // the machine whose normal sits at the old static threshold
        let mut d = Detector::new(Thresholds::default());
        warm_baseline(&mut d, 16.0);
        // feed one more tick: gate must say "playing" (no GPU mute) - check
        // indirectly: a true mem-idle event (405 vs observed 1110, SM 40)
        // fires only when playing; at 16% baseline the gate must accept it
        for _ in 0..3 {
            d.feed(&live_sample_mclk(16.0, 1110.0));
        }
        let e = d.feed(&live_sample_mclk(16.0, 405.0));
        assert!(
            e.iter().any(|e| e.kind == "gpu_mem_idle"),
            "a 16%-rendering machine is playing; its wake events must count"
        );
    }
}
