// contract.rs - the Rust side of the Rust<->TypeScript wire contract.
//
// Contract snapshot lives at src-tauri/contract.json and is checked by two
// tests: this module proves it matches what Rust actually serializes, and
// src/tests/contract.test.ts proves src/bridge.ts matches the snapshot.
// Changing a wire shape means running `npm run contract`, then updating
// bridge.ts in the same change.

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::engine::cleanup::{
    CleanupCategory, CleanupHistory, CleanupProgress, CleanupResult, CleanupScan,
};
use crate::engine::emulator::InstallationStatus;
use crate::engine::error::AppError;
use crate::engine::icons::ProcessIcon;
use crate::engine::settings::Settings;
use crate::engine::startup::StartupEntry;
use crate::engine::storage::{
    FriendlyFinding, FriendlyReport, HighlightEntry, MetricEntry, SessionEntry,
};
use crate::engine::system::{
    CpuInfo, DiskInfo, DisplayInfo, GpuInfo, PagefileDriveState, PagefileMode, PagefileSettings,
    RamInfo, RowState, SystemChecks, SystemIdentity, SystemInfo, TopProcess, TopProcesses,
    TweakStates,
};
use crate::engine::tweaks::TweakResult;
use crate::engine::types::{
    Bars, Diagnosis, FeedEntry, History, Overall, SessionStatus, Severity, SpikeMark, StopReason,
    Thresholds, UiState,
};
use crate::engine::update::{DownloadEvent, UpdateInfo};
use crate::StatusPayload;

fn sorted_keys(value: &Value) -> Vec<String> {
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("expected object for contract struct, got {value}"));
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort();
    keys
}

fn put_struct<T: Serialize>(map: &mut Map<String, Value>, name: &str, sample: T) {
    let value = serde_json::to_value(sample).expect("serialize contract sample");
    map.insert(name.to_string(), json!(sorted_keys(&value)));
}

fn sorted_values(mut values: Vec<Value>) -> Value {
    values.sort_by_key(|v| v.to_string());
    Value::Array(values)
}

fn enum_entry<T: Serialize>(variants: &[T]) -> Value {
    sorted_values(
        variants
            .iter()
            .map(|v| serde_json::to_value(v).expect("serialize enum variant"))
            .collect(),
    )
}

fn tagged_entry<T: Serialize>(variants: &[T]) -> Value {
    let mut out = Map::new();
    for variant in variants {
        let value = serde_json::to_value(variant).expect("serialize tagged variant");
        let object = value
            .as_object()
            .unwrap_or_else(|| panic!("expected tagged object, got {value}"));
        let tag = object
            .get("event")
            .and_then(Value::as_str)
            .expect("tagged enum requires string event field");
        let mut fields: Vec<String> = object
            .keys()
            .filter(|key| key.as_str() != "event")
            .cloned()
            .collect();
        fields.sort();
        out.insert(tag.to_string(), json!(fields));
    }
    Value::Object(out)
}

fn command_names() -> Vec<String> {
    let source = include_str!("lib.rs");
    let marker = "tauri::generate_handler![";
    let start = source
        .find(marker)
        .expect("lib.rs must register commands with generate_handler!")
        + marker.len();
    let rest = &source[start..];
    let end = rest
        .find("])")
        .expect("generate_handler! command list must close");
    let mut names: Vec<String> = rest[..end]
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter(|entry| {
            entry
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == ':')
        })
        .map(|entry| entry.rsplit("::").next().unwrap_or(entry).to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

fn sample_thresholds() -> Thresholds {
    Thresholds::default()
}

fn sample_ui_state() -> UiState {
    UiState {
        v: 1,
        session: Some("session".into()),
        started_at: Some("2026-01-01T00:00:00.000Z".into()),
        time: "2026-01-01T00:00:00.000Z".into(),
        game_running: true,
        game_visible: Some(true),
        overall: Overall::Ok,
        lag_count: 0,
        issue_kinds: 0,
        bars: Bars::default(),
        history: History::default(),
        spikes: vec![SpikeMark {
            offset_ms: 0,
            kind: "spike".into(),
        }],
        elapsed_sec: 0,
        auto_stop_sec: Some(5),
        feed: vec![FeedEntry {
            phase: "instant".into(),
            kind: "spike".into(),
            sev: "warn".into(),
            clock: "00:00:00".into(),
        }],
        diagnoses: vec![Diagnosis {
            key: "key".into(),
            title: "title".into(),
            simple: "simple".into(),
            cause: "cause".into(),
            fix: "fix".into(),
            severity: "high".into(),
            at: "00:00:00".into(),
        }],
        samples_count: 0,
        emulator: Some("GameLoop".into()),
    }
}

fn build_structs() -> Map<String, Value> {
    let mut structs = Map::new();

    put_struct(
        &mut structs,
        "AppError",
        AppError::with_detail("SETTINGS_WRITE_FAILED", "cannot write temp: access denied"),
    );
    put_struct(
        &mut structs,
        "Diagnosis",
        Diagnosis {
            key: "key".into(),
            title: "title".into(),
            simple: "simple".into(),
            cause: "cause".into(),
            fix: "fix".into(),
            severity: "high".into(),
            at: "00:00:00".into(),
        },
    );
    put_struct(&mut structs, "UiState", sample_ui_state());
    put_struct(&mut structs, "Bars", Bars::default());
    put_struct(&mut structs, "History", History::default());
    put_struct(
        &mut structs,
        "FeedEntry",
        FeedEntry {
            phase: "instant".into(),
            kind: "spike".into(),
            sev: "warn".into(),
            clock: "00:00:00".into(),
        },
    );
    put_struct(
        &mut structs,
        "SpikeMark",
        SpikeMark {
            offset_ms: 0,
            kind: "spike".into(),
        },
    );
    put_struct(&mut structs, "Thresholds", sample_thresholds());
    put_struct(
        &mut structs,
        "StatusPayload",
        StatusPayload {
            status: SessionStatus::Idle,
            ui: Some(sample_ui_state()),
            stop_reason: Some(StopReason::Manual),
        },
    );

    put_struct(
        &mut structs,
        "GpuInfo",
        GpuInfo {
            name: "gpu".into(),
            vram_gb: Some(8.0),
            driver: Some("1.0".into()),
        },
    );
    put_struct(
        &mut structs,
        "DiskInfo",
        DiskInfo {
            name: "disk".into(),
            media: "SSD".into(),
            bus: "NVMe".into(),
            size_gb: 512.0,
            free_gb: Some(100.0),
        },
    );
    put_struct(
        &mut structs,
        "CpuInfo",
        CpuInfo {
            name: "cpu".into(),
            max_mhz: Some(5000),
            cores: Some(8),
            threads: Some(16),
        },
    );
    put_struct(
        &mut structs,
        "RamInfo",
        RamInfo {
            total_gb: 16.0,
            mem_type: Some("DDR4".into()),
            speed_mhz: Some(3200),
        },
    );
    put_struct(
        &mut structs,
        "DisplayInfo",
        DisplayInfo {
            width: Some(1920),
            height: Some(1080),
            refresh_hz: Some(144),
            scale_pct: Some(100),
        },
    );
    put_struct(
        &mut structs,
        "SystemIdentity",
        SystemIdentity {
            manufacturer: "maker".into(),
            model: "model".into(),
            os_caption: "Windows".into(),
            os_release: "11".into(),
            directx: "12".into(),
        },
    );
    put_struct(
        &mut structs,
        "SystemInfo",
        SystemInfo {
            cpu: CpuInfo {
                name: "cpu".into(),
                max_mhz: Some(5000),
                cores: Some(8),
                threads: Some(16),
            },
            gpus: Vec::new(),
            ram: RamInfo {
                total_gb: 16.0,
                mem_type: Some("DDR4".into()),
                speed_mhz: Some(3200),
            },
            disks: Vec::new(),
            display: DisplayInfo {
                width: Some(1920),
                height: Some(1080),
                refresh_hz: Some(144),
                scale_pct: Some(100),
            },
            system: SystemIdentity {
                manufacturer: "maker".into(),
                model: "model".into(),
                os_caption: "Windows".into(),
                os_release: "11".into(),
                directx: "12".into(),
            },
            ram_gb: 16.0,
            gpu_counters: true,
            powershell_available: true,
        },
    );
    put_struct(
        &mut structs,
        "TopProcess",
        TopProcess {
            name: "app".into(),
            pid: 1,
            pids: vec![1],
            ram_mb: 1.0,
            kind: "app".into(),
            display_key: Some("key".into()),
            display_name: "App".into(),
        },
    );
    put_struct(
        &mut structs,
        "TopProcesses",
        TopProcesses {
            processes: Vec::new(),
        },
    );
    put_struct(
        &mut structs,
        "ProcessIcon",
        ProcessIcon {
            pid: 1,
            url: "data:image/png;base64,AAAA".into(),
        },
    );
    put_struct(
        &mut structs,
        "StartupEntry",
        StartupEntry {
            id: "user:App".into(),
            name: "App".into(),
            enabled: true,
            locked: false,
            exe_path: Some(r"C:\Tools\App.exe".into()),
            icon_url: Some("data:image/png;base64,AAAA".into()),
        },
    );
    put_struct(
        &mut structs,
        "SystemChecks",
        SystemChecks {
            power_name: "High performance".into(),
            power_ok: true,
            pagefile_mode: "auto".into(),
            pagefile_mb: 0,
            pagefile_ok: true,
            pagefile_pending: false,
            laptop: false,
            on_ac: true,
            vt_enabled: true,
            game_dvr_enabled: false,
            memory_integrity_off: false,
            memory_integrity_pending: false,
            memory_integrity_supported: true,
            storage_sense: Some(true),
        },
    );
    put_struct(
        &mut structs,
        "TweakStates",
        TweakStates {
            game_dvr_enabled: false,
            storage_sense: Some(true),
            game_mode: true,
            gpu_high_perf: RowState::On,
            fso_disabled: RowState::Off,
            mouse_accel_off: false,
            windowed_game_opt: Some(true),
            power_high_perf: RowState::On,
            memory_integrity: RowState::Off,
            emulator_updated: false,
            emulator_version: "7.0.19.05".into(),
        },
    );
    put_struct(
        &mut structs,
        "PagefileDrive",
        PagefileDriveState {
            drive: "C:".into(),
            free_mb: Some(1000),
            mode: PagefileMode::System,
            min_mb: Some(16),
            max_mb: Some(64),
        },
    );
    put_struct(
        &mut structs,
        "PagefileSettings",
        PagefileSettings {
            automatic: false,
            drives: Vec::new(),
            pending: false,
            ram_total_mb: Some(16384),
            recommended_min_mb: Some(1024),
            recommended_max_mb: Some(4096),
        },
    );
    put_struct(
        &mut structs,
        "CleanupCategory",
        CleanupCategory {
            id: "user_temp".into(),
            bytes: Some(0),
            partial: false,
        },
    );
    put_struct(
        &mut structs,
        "CleanupResult",
        CleanupResult {
            id: "user_temp".into(),
            freed_bytes: Some(0),
        },
    );
    put_struct(
        &mut structs,
        "CleanupHistory",
        CleanupHistory {
            last_freed_bytes: 0,
            last_at: Some("2026-01-01T00:00:00.000Z".into()),
            last_30d_bytes: 0,
        },
    );
    put_struct(
        &mut structs,
        "CleanupScan",
        CleanupScan {
            categories: Vec::new(),
            history: CleanupHistory::default(),
        },
    );
    put_struct(&mut structs, "Settings", Settings::default());
    put_struct(
        &mut structs,
        "SessionEntry",
        SessionEntry {
            id: "2026-01-01_00-00-00".into(),
            date: "2026-01-01 00:00".into(),
            duration_sec: 0,
            samples: 0,
            lag_spikes: 0,
            outcome: "clean".into(),
        },
    );
    put_struct(
        &mut structs,
        "FriendlyFinding",
        FriendlyFinding {
            key: "key".into(),
            title: "title".into(),
            simple: "simple".into(),
            fix: "fix".into(),
            severity: "high".into(),
        },
    );
    put_struct(
        &mut structs,
        "HighlightEntry",
        HighlightEntry {
            kind: "spike".into(),
            clock: "00:00:00".into(),
            dur_sec: Some(1.0),
        },
    );
    put_struct(
        &mut structs,
        "MetricEntry",
        MetricEntry {
            key: "cpuPeak".into(),
            value: 1.0,
        },
    );
    put_struct(
        &mut structs,
        "FriendlyReport",
        FriendlyReport {
            id: "id".into(),
            date: "2026-01-01 00:00".into(),
            duration_sec: 0,
            samples: 0,
            lag_spikes: 0,
            outcome: "clean".into(),
            highlights: Vec::new(),
            metrics_summary: Vec::new(),
            findings: Vec::new(),
            raw_path: "report.md".into(),
        },
    );
    put_struct(
        &mut structs,
        "UpdateInfo",
        UpdateInfo {
            version: "1.0.0".into(),
            notes_en: Vec::new(),
            notes_ar: Vec::new(),
            notes_url: "https://example.invalid".into(),
            asset_url: "https://example.invalid/app.exe".into(),
            asset_name: "app.exe".into(),
            sums_url: "https://example.invalid/SHA256SUMS.txt".into(),
        },
    );
    put_struct(
        &mut structs,
        "TweakResult",
        TweakResult {
            id: "id".into(),
            previous: Some(0),
            value: 1,
            verified: true,
        },
    );

    structs
}

fn build_enums() -> Map<String, Value> {
    let mut enums = Map::new();
    enums.insert(
        "Severity".into(),
        enum_entry(&[Severity::Ok, Severity::Warn, Severity::Crit]),
    );
    enums.insert(
        "Overall".into(),
        enum_entry(&[Overall::Ok, Overall::Watch, Overall::Lag]),
    );
    enums.insert(
        "SessionStatus".into(),
        enum_entry(&[
            SessionStatus::Idle,
            SessionStatus::Running,
            SessionStatus::Stopping,
            SessionStatus::Finished,
        ]),
    );
    enums.insert(
        "StopReason".into(),
        enum_entry(&[
            StopReason::Manual,
            StopReason::AutoStop,
            StopReason::GameLoopClosed,
        ]),
    );
    enums.insert(
        "RowState".into(),
        enum_entry(&[
            RowState::On,
            RowState::Off,
            RowState::DisabledGameloopNotFound,
            RowState::LockedPolicy,
            RowState::Hidden,
            RowState::HiddenOldBuild,
            RowState::HiddenS0,
            RowState::HiddenUltimate,
        ]),
    );
    enums.insert(
        "PagefileMode".into(),
        enum_entry(&[
            PagefileMode::System,
            PagefileMode::Custom,
            PagefileMode::Off,
            PagefileMode::Unknown,
        ]),
    );
    enums.insert(
        "GameLoopInstallationStatus".into(),
        enum_entry(&[
            InstallationStatus::Installed,
            InstallationStatus::NotInstalled,
            InstallationStatus::Unknown,
        ]),
    );
    // The next three are plain strings on the Rust wire today rather than
    // enums. Their sets are still pinned here and in bridge.ts so a new
    // value cannot drift in on the UI side.
    enums.insert(
        "CardSeverity".into(),
        sorted_values(vec![json!("high"), json!("medium"), json!("low")]),
    );
    enums.insert(
        "Outcome".into(),
        sorted_values(vec![
            json!("clean"),
            json!("issues"),
            json!("laggy"),
            json!("partial"),
        ]),
    );
    enums.insert(
        "PagefileWarning".into(),
        sorted_values(vec![json!("off"), json!("small"), json!(null)]),
    );
    enums
}

fn build_tagged() -> Map<String, Value> {
    let mut tagged = Map::new();
    tagged.insert(
        "CleanupProgress".into(),
        tagged_entry(&[CleanupProgress::Category {
            id: "user_temp".into(),
            index: 0,
            total: 1,
        }]),
    );
    tagged.insert(
        "DownloadEvent".into(),
        tagged_entry(&[
            DownloadEvent::Progress {
                downloaded: 0,
                total: 1,
            },
            DownloadEvent::Done {
                path: "app.exe".into(),
            },
            DownloadEvent::Failed {
                reason: "reason".into(),
            },
        ]),
    );
    tagged
}

pub(crate) fn snapshot() -> Value {
    json!({
        "structs": build_structs(),
        "enums": build_enums(),
        "tagged": build_tagged(),
        "commands": command_names(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn snapshot_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("contract.json")
    }

    #[test]
    fn contract_snapshot_matches_rust_wire_types() {
        let expected = format!(
            "{}\n",
            serde_json::to_string_pretty(&snapshot()).expect("render contract")
        );
        let path = snapshot_path();
        if std::env::var_os("UPDATE_CONTRACT").is_some() {
            std::fs::write(&path, &expected).expect("write contract snapshot");
            return;
        }
        let actual = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert_eq!(
            actual, expected,
            "src-tauri/contract.json is stale; run `npm run contract` and update src/bridge.ts"
        );
    }
}
