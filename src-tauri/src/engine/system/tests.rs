use super::pagefile::{pagefile_health_from_parts, pagefile_ok};
use super::*;

/// The cleanup EMPTIES the temp folder, so the folder the engine
/// resolves must be the one Windows reports for this user. The kernel
/// answer and the environment answer must name one folder: a mismatch
/// would mean the cleanup empties a different folder than the one the
/// app measured.
#[test]
#[cfg(windows)]
fn the_kernel_temp_dir_names_the_same_folder_as_the_environment() {
    let from_kernel = user_temp_dir().expect("the temp dir must resolve");
    assert!(from_kernel.is_absolute(), "the temp dir must be absolute");
    assert!(from_kernel.is_dir(), "the temp dir must exist");
    if let Some(env) = std::env::var_os("TEMP") {
        assert_eq!(
            from_kernel,
            std::path::PathBuf::from(env),
            "the kernel and the environment must name one folder"
        );
    }
}

/// The thumbnail cache lives under LocalAppData: the engine resolves
/// that folder from the kernel, so it must be the real one.
#[test]
#[cfg(windows)]
fn the_kernel_local_app_data_resolves_to_the_real_folder() {
    let dir = local_app_data_dir().expect("LocalAppData must resolve");
    assert!(dir.is_absolute(), "LocalAppData must be absolute");
    assert!(dir.is_dir(), "LocalAppData must exist");
    // the canonical shape: <profile>\AppData\Local
    assert!(
        dir.ends_with("AppData\\Local") || dir.ends_with("AppData/Local"),
        "unexpected LocalAppData shape: {}",
        dir.display()
    );
}

/// The app runs in the user's own session, never in session 0 (the
/// services session): the kill path refuses session 0, so the app
/// itself must not be there.
#[test]
#[cfg(windows)]
fn our_own_session_is_never_the_services_session() {
    let session = process_session_id(std::process::id()).expect("our own session reads");
    assert_ne!(session, 0, "the app never runs in session 0");
}

#[test]
fn shared_webview_runtime_is_hidden_in_any_case() {
    assert!(is_shared_webview_runtime("msedgewebview2.exe"));
    assert!(is_shared_webview_runtime("MSEDGEWEBVIEW2.EXE"));
    assert!(is_shared_webview_runtime("MsEdgeWebView2.Exe"));
    assert!(is_shared_webview_runtime("msedgewebview2"));
    assert!(!is_shared_webview_runtime("msedgewebview2helper.exe"));
    assert!(!is_shared_webview_runtime("chrome.exe"));
}

#[test]
fn recommended_pagefile_is_half_to_one_and_a_half_ram() {
    // the worked example behind the UI line (32 GB installs read
    // 16,384–49,152 MB next to the inputs)
    assert_eq!(recommended_pagefile_mb(32768), Some((16384, 49152)));
    assert_eq!(recommended_pagefile_mb(16384), Some((8192, 24576)));
    assert_eq!(recommended_pagefile_mb(8192), Some((4096, 12288)));
    // unknown RAM recommends nothing, never zeros
    assert_eq!(recommended_pagefile_mb(0), None);
    // saturating, never wrapping, on absurd inputs
    let (mn, mx) = recommended_pagefile_mb(u64::MAX).unwrap();
    assert!(mx >= mn);
}

#[test]
fn s_time_format_reads_12h_only_from_live_markers() {
    // the dev machine's own shape plus the stock variants
    assert!(s_time_format_is_12h("h:mm:ss tt"));
    assert!(s_time_format_is_12h("h:mm tt"));
    assert!(s_time_format_is_12h("hh:mm tt"));
    assert!(!s_time_format_is_12h("HH:mm:ss"));
    assert!(!s_time_format_is_12h("H:mm"));
    assert!(!s_time_format_is_12h("HH:mm"));
    // quoted literals never decide, however shouty
    assert!(s_time_format_is_12h("h:mm 'H'"));
    assert!(!s_time_format_is_12h("'h' HH:mm"));
    // escaped quote stays inside its literal: the H:mm rides along
    assert!(!s_time_format_is_12h("'don''t' H:mm"));
    // empty or marker-less reads 24-hour (today's behavior exactly)
    assert!(!s_time_format_is_12h(""));
    assert!(!s_time_format_is_12h("mm:ss tt"));
}

#[test]
#[cfg(windows)]
fn primary_monitor_reports_a_live_dpi() {
    // the dev machine has a real display: the call must succeed with
    // a positive DPI (headless CI has no monitor, hence windows-only)
    let dpi = primary_monitor_dpi().expect("primary monitor answers on this machine");
    assert!(dpi > 0);
}

#[test]
fn disk_free_blank_reads_unknown_but_zero_is_a_full_disk() {
    // a present zero is real (a full disk reports 0 free, not unknown)
    assert_eq!(parse_optional_gb(Some("286")), Some(286.0));
    assert_eq!(parse_optional_gb(Some("0")), Some(0.0));
    assert_eq!(parse_optional_gb(Some("")), None);
    assert_eq!(parse_optional_gb(None), None);
    assert_eq!(parse_optional_gb(Some("plenty")), None);
}

#[test]
fn memory_type_names_cover_common_modules() {
    // live-proven DDR3 on the dev machine, plus the modern standards
    assert_eq!(memory_type_name(24), Some("DDR3"));
    assert_eq!(memory_type_name(26), Some("DDR4"));
    assert_eq!(memory_type_name(34), Some("DDR5"));
    assert_eq!(memory_type_name(31), Some("LPDDR4"));
    // unknown codes read as unknown, never a guessed generation
    assert_eq!(memory_type_name(0), None);
    assert_eq!(memory_type_name(99), None);
}

#[test]
fn os_release_prefers_marketing_name() {
    // DisplayVersion comes from the real registry here: either way the
    // result is never blank and never invented
    let named = os_release_name("22631");
    assert!(!named.is_empty());
    assert!(named.contains("build") || named.chars().any(|c| c == 'H'));
}

#[test]
fn os_display_name_repairs_stale_win10_caption() {
    // the upgraded-box case from a real log: ProductName still says 10
    // while the build is 11-only - the edition tail survives the repair
    assert_eq!(
        os_display_name("Microsoft Windows 10 Pro", "26200"),
        "Windows 11 Pro"
    );
    assert_eq!(
        os_display_name("Windows 10 Enterprise", "26100"),
        "Windows 11 Enterprise"
    );
    // already-11 and genuine-10 names pass through untouched
    assert_eq!(
        os_display_name("Microsoft Windows 11 Pro", "22631"),
        "Microsoft Windows 11 Pro"
    );
    assert_eq!(
        os_display_name("Microsoft Windows 10 Pro", "19045"),
        "Microsoft Windows 10 Pro"
    );
    // empty and unparsable inputs never invent a name
    assert_eq!(os_display_name("", "26200"), "");
    assert_eq!(
        os_display_name("Microsoft Windows 10 Pro", "not-a-build"),
        "Microsoft Windows 10 Pro"
    );
}

#[test]
fn directx_level_is_one_of_two() {
    assert!(matches!(directx_level(), "DirectX 12" | "DirectX 11"));
}

#[test]
fn disk_inventory_parses_known_and_unknown_free_space() {
    let disks = parse_disk_inventory(
        "disk|NVMe Drive|SSD|NVMe|500|286\ndisk|Offline|Unspecified|SATA|100|\nnoise|ignored",
    );
    assert_eq!(disks.len(), 2);
    assert_eq!(disks[0].name, "NVMe Drive");
    assert_eq!(disks[0].free_gb, Some(286.0));
    assert_eq!(disks[1].free_gb, None);
}

#[test]
fn singleflight_shares_result_and_allows_retry_after_failure() {
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;

    let flight = Arc::new(SingleFlight::<u32>::new());
    let query_count = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let leader_flight = Arc::clone(&flight);
    let leader_count = Arc::clone(&query_count);
    let leader = std::thread::spawn(move || {
        leader_flight.run(|| {
            leader_count.fetch_add(1, Ordering::Relaxed);
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            Err("inventory failed".into())
        })
    });
    started_rx.recv().unwrap();

    let follower_flight = Arc::clone(&flight);
    let follower_count = Arc::clone(&query_count);
    let follower = std::thread::spawn(move || {
        follower_flight.run(|| {
            follower_count.fetch_add(1, Ordering::Relaxed);
            Ok(99)
        })
    });
    let active = flight
        .current
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .cloned()
        .expect("leader flight must remain active");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while active.waiters.load(Ordering::Relaxed) == 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "follower did not join"
        );
        std::thread::yield_now();
    }
    release_tx.send(()).unwrap();

    let leader = leader.join().unwrap();
    let follower = follower.join().unwrap();
    assert_eq!(leader.id, follower.id);
    assert!(!leader.shared);
    assert!(follower.shared);
    assert_eq!(leader.result, Err("inventory failed".into()));
    assert_eq!(follower.result, Err("inventory failed".into()));
    assert_eq!(query_count.load(Ordering::Relaxed), 1);

    let retry = flight.run(|| {
        query_count.fetch_add(1, Ordering::Relaxed);
        Ok(7)
    });
    assert_eq!(retry.result, Ok(7));
    assert_eq!(query_count.load(Ordering::Relaxed), 2);
}

#[cfg(windows)]
#[test]
fn live_system_info_shapes() {
    let info = query_system_info().expect("core system inventory must succeed on Windows");
    assert!(!info.cpu.name.is_empty());
    assert!(info.ram.total_gb > 0.0);
    assert_eq!(info.ram_gb, info.ram.total_gb);
    assert!(info.disks.is_empty());
    assert!(matches!(
        info.system.directx.as_str(),
        "DirectX 12" | "DirectX 11"
    ));
}

#[cfg(windows)]
#[test]
#[ignore = "requires live Windows storage providers"]
fn live_system_disk_inventory_returns_rows() {
    let disks = query_system_disks().expect("disk inventory must succeed on Windows");
    assert!(!disks.is_empty());
    assert!(disks.iter().all(|disk| !disk.name.is_empty()));
}

#[test]
fn classify_process_fails_safe_toward_system() {
    let win = r"C:\Windows";
    // services and OS-owned paths: leave running
    assert_eq!(classify_process(Some(0), None, win), "system");
    assert_eq!(
        classify_process(Some(1), Some(r"C:\Windows\System32\dwm.exe"), win),
        "system"
    );
    // case-insensitive drive prefix
    assert_eq!(
        classify_process(Some(1), Some(r"c:\windows\explorer.exe"), win),
        "system"
    );
    // a path that merely STARTS with the windir text is not inside it
    assert_eq!(
        classify_process(Some(1), Some(r"C:\Windows.old\explorer.exe"), win),
        "app"
    );
    assert_eq!(
        classify_process(Some(1), Some(r"C:\WindowsApps\app.exe"), win),
        "app"
    );
    assert_eq!(
        classify_process(
            Some(1),
            Some(r"C:\Windows\System32\cmd.exe"),
            r"C:\Windows\"
        ),
        "system"
    );
    // protected processes hide their path: unknown reads as system,
    // never a close suggestion
    assert_eq!(classify_process(Some(1), None, win), "system");
    assert_eq!(classify_process(Some(1), Some(""), win), "system");
    assert_eq!(classify_process(None, None, win), "system");
    // only a known non-system path earns the app label
    assert_eq!(
        classify_process(
            Some(1),
            Some(r"C:\Program Files\BraveSoftware\brave.exe"),
            win
        ),
        "app"
    );
    assert_eq!(
        classify_process(None, Some(r"D:\games\game.exe"), win),
        "app"
    );
}

fn grouped_row(name: &str, pid: u32, ram: f64, kind: &str) -> (TopProcess, Option<String>) {
    (
        TopProcess {
            name: name.into(),
            pid,
            pids: vec![pid],
            ram_mb: ram,
            kind: kind.into(),
            display_key: None,
            display_name: name.into(),
        },
        None,
    )
}

#[test]
fn group_by_exe_sums_one_program_into_one_row() {
    let rows = vec![
        grouped_row("brave", 10, 100.0, "app"),
        grouped_row("BRAVE", 11, 640.0, "app"),
        grouped_row("chrome", 20, 50.0, "app"),
    ];
    let mut out = group_by_exe(rows);
    out.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    assert_eq!(out.len(), 2);
    let brave = &out[0].0;
    // sums, biggest member lends pid and face, its PID rides first
    assert!((brave.ram_mb - 740.0).abs() < 1e-9);
    assert_eq!(brave.pid, 11);
    assert_eq!(brave.pids, vec![11, 10]);
    assert_eq!(brave.kind, "app");
    assert_eq!(out[1].0.pids, vec![20]);
}

#[test]
fn group_kind_fails_safe_on_any_system_member() {
    let rows = vec![
        grouped_row("svchost", 30, 10.0, "system"),
        grouped_row("svchost", 31, 20.0, "app"),
    ];
    let out = group_by_exe(rows);
    assert_eq!(out.len(), 1);
    // a shared worker pool is never a close suggestion
    assert_eq!(out[0].0.kind, "system");
    assert_eq!(out[0].0.pids.len(), 2);
}

#[cfg(windows)]
#[test]
fn native_snapshot_lists_the_test_itself() {
    // the enumerator must see its own process with identity intact
    // (name non-empty, memory positive, session known)
    let me = std::process::id();
    let hit = native_snapshot()
        .expect("snapshot runs on this machine")
        .into_iter()
        .find(|r| r.pid == me)
        .expect("own PID enumerated");
    assert!(!hit.name.is_empty());
    assert!(hit.ram_mb > 0.0);
    assert!(hit.session.is_some());
}

#[test]
fn rank_groups_holds_ram_order_and_bounds() {
    // the order is memory, and only memory: a level holds still,
    // a delta would reshuffle every poll
    let rows = vec![
        grouped_row("light", 1, 10.0, "app"),
        grouped_row("heavy", 2, 900.0, "app"),
        grouped_row("mid", 3, 100.0, "app"),
    ];
    let out = rank_groups(rows);
    assert_eq!(out[0].0.name, "heavy");
    assert_eq!(out[1].0.name, "mid");
    assert_eq!(out[2].0.name, "light");
}

#[test]
fn rank_groups_bounds_the_list() {
    let rows: Vec<(TopProcess, Option<String>)> = (0..40)
        .map(|i| {
            (
                TopProcess {
                    name: format!("p{i}"),
                    pid: i + 1,
                    pids: vec![i + 1],
                    ram_mb: i as f64,
                    kind: "app".into(),
                    display_key: None,
                    display_name: format!("p{i}"),
                },
                None,
            )
        })
        .collect();
    let out = rank_groups(rows);
    assert_eq!(out.len(), MAX_TOP_ROWS);
    // the bound keeps the biggest, never the first arrivals
    assert_eq!(out[0].0.name, "p39");
}

#[test]
fn system_exe_paths_come_from_the_os_itself() {
    // absolute, kernel-resolved, never through any search order
    let p = system32_exe("powercfg.exe");
    assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("powercfg.exe"));
    let parent = p.parent().expect("system tool has a parent dir");
    assert_eq!(
        parent
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase()),
        Some("system32".to_string())
    );
    assert!(windows_dir().is_absolute());
}

#[test]
fn ps_timeout_maps_to_machine_key() {
    let timeout = map_ps_timeout("powershell timed out".into());
    assert_eq!(timeout.code, POWERSHELL_TIMEOUT);
    assert_eq!(timeout.detail.as_deref(), Some("powershell timed out"));
    let other = map_ps_timeout("powershell spawn failed: boom".into());
    assert_eq!(other.code, "powershell spawn failed: boom");
    assert_eq!(other.detail, None);
}

#[test]
fn inventory_errors_use_localizable_keys_except_timeouts() {
    let timeout = map_inventory_error("powershell timed out".into(), SYSTEM_DISKS_FAILED);
    assert_eq!(timeout.code, POWERSHELL_TIMEOUT);
    assert_eq!(timeout.detail.as_deref(), Some("powershell timed out"));
    let failed = map_inventory_error("powershell exited nonzero".into(), SYSTEM_DISKS_FAILED);
    assert_eq!(failed.code, SYSTEM_DISKS_FAILED);
    assert_eq!(failed.detail.as_deref(), Some("powershell exited nonzero"));
}

#[test]
fn powershell_probe_matches_availability() {
    // the probe itself runs on this machine - availability is whatever it
    // says, and the cached flag must agree with a fresh probe result.
    // (On dev machines PS exists; the point is the two paths agree.)
    assert_eq!(powershell_available(), probe_powershell());
}

#[test]
fn live_resolver_stays_consistent() {
    // runs everywhere (CI included): with no GameLoop installed the
    // resolver returns nothing without touching anything scary; on a
    // real install every resolved path exists and is unique. Either
    // way the all-or-nothing row contract below holds.
    let paths = gameloop_exe_paths();
    for p in &paths {
        assert!(p.is_file(), "resolved non-file: {}", p.display());
    }
    let mut seen = Vec::new();
    for p in &paths {
        let n = p.to_string_lossy().to_lowercase();
        assert!(!seen.contains(&n), "duplicate resolved exe");
        seen.push(n);
    }
    // on a v7 machine the new home resolves (live-proven 7.0.19.05)
    let reg = super::super::emulator::read_snapshot();
    if reg.v7_install.is_some() {
        assert!(
            !paths.is_empty(),
            "v7 installed but no renderer exe resolved"
        );
    }
}

#[test]
fn unknown_panel_refused_without_spawning() {
    // the whitelist rejects before any process spawns - safe to assert
    // in CI (no window ever opens). Case-sensitive: no fuzzy match.
    assert_eq!(
        open_windows_panel("nope").unwrap_err().code,
        "unknown panel"
    );
    assert_eq!(open_windows_panel("").unwrap_err().code, "unknown panel");
    assert_eq!(
        open_windows_panel("System").unwrap_err().code,
        "unknown panel"
    );
    assert_eq!(
        open_windows_panel("powercfg.cpl").unwrap_err().code,
        "unknown panel"
    );
}

#[test]
fn power_name_extracted() {
    assert_eq!(
        extract_power_name(
            "Power Scheme GUID: e72c17b6-94d2-4509-adfc-8f2302229d1a  (High performance)"
        ),
        "High performance"
    );
    // a plan name that itself contains parentheses keeps its full name
    assert_eq!(
        extract_power_name(
            "Power Scheme GUID: e72c17b6-94d2-4509-adfc-8f2302229d1a  (My Plan (Gaming))"
        ),
        "My Plan (Gaming)"
    );
    assert_eq!(
        extract_power_name("Power Scheme GUID: e72c17b6-94d2-4509-adfc-8f2302229d1a  (Work)"),
        "Work"
    );
    assert_eq!(extract_power_name("garbage"), "Unknown");
}

#[test]
fn power_guid_extracted() {
    assert_eq!(
        extract_power_guid(
            "Power Scheme GUID: e72c17b6-94d2-4509-adfc-8f2302229d1a  (High performance)"
        ),
        "e72c17b6-94d2-4509-adfc-8f2302229d1a"
    );
    // Arabic Windows: same GUID, translated name - GUID must still parse
    assert_eq!(
        extract_power_guid("Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (أقصى أداء)"),
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
    );
    assert_eq!(extract_power_guid("garbage"), "");
}

#[test]
fn performance_plan_detected() {
    // by display name (English)
    assert!(is_performance_plan("High performance", ""));
    assert!(is_performance_plan("Ultimate Performance", ""));
    assert!(!is_performance_plan("Power saver", ""));
    assert!(!is_performance_plan("Balanced", ""));
    // by GUID - locale-independent truth (Arabic Windows shows the
    // translated name; the GUID is what must match)
    assert!(is_performance_plan(
        "أقصى أداء",
        POWER_GUID_HIGH_PERFORMANCE
    ));
    assert!(is_performance_plan(
        "whatever",
        POWER_GUID_ULTIMATE_PERFORMANCE
    ));
    assert!(!is_performance_plan(
        "",
        "381b4226-f694-41f0-9685-ff5bb260df2e"
    )); // Balanced GUID
        // by Arabic display name (custom OEM schemes carry unknown GUIDs)
    assert!(is_performance_plan("أقصى أداء", ""));
    assert!(is_performance_plan("الأداء العالي", ""));
    assert!(!is_performance_plan("موفر الطاقة", "")); // Power saver (Arabic)
    assert!(!is_performance_plan("متوازن", "")); // Balanced (Arabic)
}

#[test]
fn ultimate_guid_is_microsofts_documented_one() {
    // a transposed variant lived here and could never match, so
    // Ultimate machines fell through to name matching (and Arabic
    // Ultimates to a false warn). Pinned against the documented
    // duplicatescheme GUID.
    assert_eq!(
        POWER_GUID_ULTIMATE_PERFORMANCE,
        "e9a42b02-d5df-448d-aa00-03f14749eb61"
    );
    assert!(is_performance_plan("", POWER_GUID_ULTIMATE_PERFORMANCE));
}

#[test]
fn s0_detected_only_in_the_available_section() {
    // the dev box shape: S3 machine whose UNAVAILABLE list still names
    // S0 - a naive substring would hide the row on a working machine
    let s3 = "The following sleep states are available on this system:\n    Standby (S3)\n    Hibernate\n\nThe following sleep states are not available on this system:\n    Standby (S0 Low Power Idle)\n\tThe system firmware does not support this standby state.\n";
    assert!(!s0_available_in(s3));
    let s0 = "The following sleep states are available on this system:\n    Standby (S0 Low Power Idle) Network Connected\n    Hibernate\n\nThe following sleep states are not available on this system:\n    Standby (S3)\n\tThe system firmware does not support this standby state.\n";
    assert!(s0_available_in(s0));
    assert!(!s0_available_in("garbage"));
    assert!(!s0_available_in(""));
    // non-English output with no marker: S0 may sit in the unavailable
    // section in another language - unknown means NOT S0 (show the row)
    assert!(!s0_available_in("Standby (S0 Low Power Idle)"));
}

#[test]
fn hvci_state_shapes() {
    // the row and the card paint the REQUEST (second element = off
    // requested), live feeds pending only. Off requested: recommended.
    assert_eq!(
        hvci_state(None, None, false, Some(26200)),
        (RowState::On, true, false)
    );
    assert_eq!(
        hvci_state(Some(0), Some(0), false, Some(22631)),
        (RowState::On, true, false)
    );
    // on requested: game-costly, the card warns
    assert_eq!(
        hvci_state(Some(1), Some(1), false, Some(26200)),
        (RowState::Off, false, false)
    );
    // flipped, reboot pending: request says on, live still off. The
    // row holds the request (never bounces back by itself).
    assert_eq!(
        hvci_state(Some(1), Some(0), false, Some(26200)),
        (RowState::Off, false, true)
    );
    // locked: greyed either way, truth still reported
    assert_eq!(
        hvci_state(Some(1), Some(1), true, Some(26200)),
        (RowState::LockedPolicy, false, false)
    );
    assert_eq!(
        hvci_state(Some(0), Some(0), true, Some(26200)),
        (RowState::LockedPolicy, true, false)
    );
    // pre-1803: hidden, never a dead row
    assert_eq!(
        hvci_state(None, None, false, Some(15063)),
        (RowState::HiddenOldBuild, true, false)
    );
    // unreadable build fails open (shows)
    assert_eq!(
        hvci_state(None, None, false, None),
        (RowState::On, true, false)
    );
}

#[test]
fn power_row_state_matrix() {
    let high = POWER_GUID_HIGH_PERFORMANCE.to_string();
    let balanced = POWER_GUID_BALANCED.to_string();
    let pair = |g: &str, n: &str| (g.to_string(), n.to_string());
    let list = vec![pair(&balanced, "Balanced"), pair(&high, "High performance")];
    // on High Performance (built-in or custom duplicate by name)
    assert_eq!(
        power_row_state(&high, "High performance", &list, false),
        RowState::On
    );
    assert_eq!(
        power_row_state(
            "e72c17b6-94d2-4509-adfc-8f2302229d1a",
            "High performance",
            &list,
            false
        ),
        RowState::On
    );
    // Ultimate active (GUID or duplicate by name): hide, nothing above it
    assert_eq!(
        power_row_state(
            POWER_GUID_ULTIMATE_PERFORMANCE,
            "Ultimate Performance",
            &list,
            false
        ),
        RowState::HiddenUltimate
    );
    assert_eq!(
        power_row_state(
            "223d3f55-7a5e-4b4f-9518-861f628282ba",
            "Ultimate Performance",
            &list,
            false
        ),
        RowState::HiddenUltimate
    );
    // Balanced, performance present or restorable: plain toggle
    assert_eq!(
        power_row_state(&balanced, "Balanced", &list, false),
        RowState::Off
    );
    assert_eq!(
        power_row_state(&balanced, "Balanced", &[pair(&balanced, "Balanced")], false),
        RowState::Off
    );
    // Balanced-only on S0 firmware: hide, forcing fights the design
    assert_eq!(
        power_row_state(
            &balanced,
            "Balanced",
            std::slice::from_ref(&pair(&balanced, "Balanced")),
            true
        ),
        RowState::HiddenS0
    );
}

#[test]
fn pagefile_drive_modes_parsed_like_the_dialog() {
    use super::PagefileMode;
    let sys = PagefileMode::System;
    let off = PagefileMode::Off;
    let unknown = PagefileMode::Unknown;
    // bare and 0 0 both mean system-managed on that drive
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys".into()], "C:"),
        (PagefileMode::System, None, None)
    );
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys 0 0".into()], "C:"),
        (sys, None, None)
    );
    // custom sizes ride along
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys 1024 4096".into()], "C:"),
        (PagefileMode::Custom, Some(1024), Some(4096))
    );
    // other drives never decide this one; missing = off
    assert_eq!(
        parse_drive_mode(&["D:\\pagefile.sys 512 1024".into()], "C:"),
        (off, None, None)
    );
    assert_eq!(parse_drive_mode(&[], "C:"), (off, None, None));
    // the legacy no-drive marker reads as system-managed
    assert_eq!(
        parse_drive_mode(&[r"?:\pagefile.sys".into()], "C:"),
        (sys, None, None)
    );
    // an explicit entry beats the marker
    assert_eq!(
        parse_drive_mode(
            &[
                r"?:\pagefile.sys".into(),
                "C:\\pagefile.sys 512 2048".into()
            ],
            "C:"
        ),
        (PagefileMode::Custom, Some(512), Some(2048))
    );
    // malformed shapes are unknown, never guessed into another mode
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys 1024".into()], "C:"),
        (unknown, None, None)
    );
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys a b".into()], "C:"),
        (unknown, None, None)
    );
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys 1 2 3".into()], "C:"),
        (unknown, None, None)
    );
    // drive matching is case-insensitive on the letter
    assert_eq!(
        parse_drive_mode(&["c:\\pagefile.sys 16 16".into()], "C:"),
        (PagefileMode::Custom, Some(16), Some(16))
    );
    // garbage lines never match a drive
    assert_eq!(
        parse_drive_mode(&["garbage".into(), "D:\\pagefile.sys 1 2".into()], "C:"),
        (off, None, None)
    );
    // an empty line ENDS the list (REG_MULTI_SZ terminator semantics,
    // exactly like Windows): a valid entry after it is invisible, so
    // the drive reads as off - never as the entry Windows will not
    // activate
    assert_eq!(
        parse_drive_mode(&["".into(), "C:\\pagefile.sys 1024 4096".into()], "C:"),
        (off, None, None)
    );
    // ...while an entry before the terminator still counts
    assert_eq!(
        parse_drive_mode(&["C:\\pagefile.sys 1024 4096".into(), "".into()], "C:"),
        (PagefileMode::Custom, Some(1024), Some(4096))
    );
}

#[test]
fn pagefile_health_rules() {
    assert!(pagefile_ok("auto", 0));
    assert!(pagefile_ok("manual", 16384));
    assert!(!pagefile_ok("manual", 4096)); // the original real-world bug
    assert!(!pagefile_ok("off", 0));
}

#[test]
fn pagefile_health_reads_the_same_registry_as_the_editor() {
    use super::PagefileMode;
    // explicit custom sizes summed for the 8GB floor (the user's own
    // 16-48GB machine reads manual/49152, never auto)
    assert_eq!(
        pagefile_health_from_parts(&[(PagefileMode::Custom, Some(49152))]),
        ("manual".into(), 49152)
    );
    // system-managed entries read as auto (Windows chose the sizes)
    assert_eq!(
        pagefile_health_from_parts(&[(PagefileMode::System, None)]),
        ("auto".into(), 0)
    );
    // unparseable entries read manual with unknown sizes (warns)
    assert_eq!(
        pagefile_health_from_parts(&[(PagefileMode::Unknown, None)]),
        ("manual".into(), 0)
    );
    assert!(!pagefile_ok("manual", 0));
    // no entries at all reads off
    assert_eq!(
        pagefile_health_from_parts(&[(PagefileMode::Off, None)]),
        ("off".into(), 0)
    );
}

#[test]
fn gamedvr_armed_only_on_background_toggle() {
    // the winreg contract: Option<u32> straight from the registry API
    // factory default (toggle missing) = quiet
    assert!(!gamedvr_armed_winreg(None, None));
    // toggle explicitly off = quiet
    assert!(!gamedvr_armed_winreg(Some(0), None));
    // background toggle explicitly on = armed (the real background cost)
    assert!(gamedvr_armed_winreg(Some(1), None));
    // machine policy forces off over everything
    assert!(!gamedvr_armed_winreg(Some(1), Some(0)));
    // policy present and permissive = armed stays
    assert!(gamedvr_armed_winreg(Some(1), Some(1)));
}

#[test]
fn storagesense_field_contract() {
    // the winreg-era contract, now a real shared function (not a
    // test-local closure): key-exists decides visibility, the DWORD
    // value decides the state, and they are never conflated
    // (a key at 0 is a live OFF, a missing key hides the row)
    // key present, value 1 = ON
    assert_eq!(storage_sense_state(true, Some(1)), Some(true));
    // key present, value 0 = OFF (Settings zeroes the value, never
    // deletes the key - verified live)
    assert_eq!(storage_sense_state(true, Some(0)), Some(false));
    // key present, value missing (never touched) = OFF
    assert_eq!(storage_sense_state(true, None), Some(false));
    // key absent on this build = row hides
    assert_eq!(storage_sense_state(false, None), None);
    assert_eq!(storage_sense_state(false, Some(1)), None);
}

#[test]
fn game_mode_on_needs_both_toggles() {
    // the Settings toggle writes the pair together: ON means both
    // read 1, and a missing value is the OS default (on) - never a
    // false "off" that would flip a user's switch on first sight
    assert!(game_mode_on(Some(1), Some(1)));
    assert!(game_mode_on(None, None));
    assert!(game_mode_on(None, Some(1)));
    assert!(game_mode_on(Some(1), None));
    assert!(!game_mode_on(Some(0), Some(1)));
    assert!(!game_mode_on(Some(1), Some(0)));
    assert!(!game_mode_on(Some(0), Some(0)));
}

#[test]
fn gpu_pref_parses_only_its_own_token() {
    assert_eq!(parse_gpu_pref("GpuPreference=2;"), Some(2));
    assert_eq!(parse_gpu_pref("AutoHDREnable=0;GpuPreference=1;"), Some(1));
    assert_eq!(parse_gpu_pref("GpuPreference=0;"), Some(0));
    // sibling tokens alone carry no preference
    assert_eq!(parse_gpu_pref("AutoHDREnable=1;"), None);
    assert_eq!(parse_gpu_pref(""), None);
    // malformed values are dropped, never guessed
    assert_eq!(parse_gpu_pref("GpuPreference=x;"), None);
    assert_eq!(parse_gpu_pref("GpuPreference=;"), None);
    // case-tolerant key (Windows writes it capitalized; be liberal)
    assert_eq!(parse_gpu_pref("gpupreference=2;"), Some(2));
}

#[test]
fn gpu_pref_build_preserves_other_tokens() {
    // ON sets exactly our token, keeping the rest byte-identical
    assert_eq!(
        with_gpu_pref(None, true).as_deref(),
        Some("GpuPreference=2;")
    );
    assert_eq!(
        with_gpu_pref(Some(""), true).as_deref(),
        Some("GpuPreference=2;")
    );
    assert_eq!(
        with_gpu_pref(Some("AutoHDREnable=0;GpuPreference=1;"), true).as_deref(),
        Some("AutoHDREnable=0;GpuPreference=2;")
    );
    assert_eq!(
        with_gpu_pref(Some("GpuPreference=2;"), true).as_deref(),
        Some("GpuPreference=2;")
    );
    // OFF removes only our token; an emptied value means "delete the
    // value" (revert to Windows decides)
    assert_eq!(with_gpu_pref(Some("GpuPreference=2;"), false), None);
    assert_eq!(
        with_gpu_pref(Some("AutoHDREnable=0;GpuPreference=2;"), false).as_deref(),
        Some("AutoHDREnable=0;")
    );
    assert_eq!(with_gpu_pref(None, false), None);
}

#[test]
fn gpu_state_needs_every_exe() {
    // nothing resolved (GameLoop absent) = row hides, never a guess
    assert_eq!(unanimous_state(&[]), None);
    assert_eq!(unanimous_state(&[true]), Some(true));
    assert_eq!(unanimous_state(&[true, true]), Some(true));
    // partial coverage reads as OFF so the switch never claims
    // coverage it does not have
    assert_eq!(unanimous_state(&[true, false]), Some(false));
    assert_eq!(unanimous_state(&[false]), Some(false));
}

#[test]
fn gpu_pref_supported_needs_win10_1803() {
    // per-app GPU preferences arrived in 1803 (build 17134): older
    // builds ignore the value while our re-read would still verify -
    // fail OPEN on unreadable (match current behavior everywhere),
    // hide only on a positively-identified old build
    assert!(gpu_pref_supported(None));
    assert!(!gpu_pref_supported(Some(10240))); // 1507
    assert!(!gpu_pref_supported(Some(17133)));
    assert!(gpu_pref_supported(Some(17134))); // 1803, the floor
    assert!(gpu_pref_supported(Some(22631)));
}

#[test]
fn exe_dedup_ignores_case() {
    // Windows paths compare case-insensitively, PathBuf equality
    // does not: `UI\aow_exe.exe` and `ui\aow_exe.exe` are the same
    // file (live-proven: exes=4 for 2 files), and counting both
    // doubles every write/verify with a lying count
    use std::path::PathBuf;
    let have = vec![PathBuf::from(r"C:\G\ui\aow_exe.exe")];
    assert!(contains_case_insensitive(
        &have,
        &PathBuf::from(r"C:\G\UI\AOW_EXE.EXE")
    ));
    assert!(!contains_case_insensitive(
        &have,
        &PathBuf::from(r"C:\G\ui\other.exe")
    ));
    assert!(!contains_case_insensitive(
        &[],
        &PathBuf::from(r"C:\G\ui\aow_exe.exe")
    ));
}

#[test]
fn fso_flag_matches_whole_tokens() {
    assert!(fso_has_flag(Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE")));
    assert!(!fso_has_flag(Some("~ HIGHDPIAWARE")));
    assert!(!fso_has_flag(None));
    assert!(!fso_has_flag(Some("")));
}

#[test]
fn fso_build_preserves_other_flags() {
    assert_eq!(
        fso_with_flag(None, true).as_deref(),
        Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE")
    );
    assert_eq!(
        fso_with_flag(Some("~ HIGHDPIAWARE"), true).as_deref(),
        Some("~ HIGHDPIAWARE DISABLEDXMAXIMIZEDWINDOWEDMODE")
    );
    // already set: byte-identical, no duplicate token
    assert_eq!(
        fso_with_flag(Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"), true).as_deref(),
        Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE")
    );
    // OFF removes only our flag; an emptied value means "delete it"
    assert_eq!(
        fso_with_flag(Some("~ DISABLEDXMAXIMIZEDWINDOWEDMODE"), false),
        None
    );
    assert_eq!(
        fso_with_flag(Some("~ HIGHDPIAWARE DISABLEDXMAXIMIZEDWINDOWEDMODE"), false).as_deref(),
        Some("~ HIGHDPIAWARE")
    );
    assert_eq!(fso_with_flag(None, false), None);
}

#[test]
fn mouse_accel_off_needs_all_three_zero() {
    assert!(mouse_accel_off(Some(0), Some(0), Some(0)));
    // anything missing is the OS default (precision on), so the
    // switch reads off - never a false "already off"
    assert!(!mouse_accel_off(None, None, None));
    assert!(!mouse_accel_off(Some(0), Some(0), Some(6)));
    assert!(!mouse_accel_off(Some(1), Some(6), Some(10)));
}

#[test]
fn mouse_mode_registry_values_read_as_numbers_from_both_types() {
    use winreg::enums::{REG_BINARY, REG_DWORD, REG_SZ};
    use winreg::RegValue;
    let dword = RegValue {
        bytes: 0u32.to_ne_bytes().to_vec(),
        vtype: REG_DWORD,
    };
    let text = RegValue {
        bytes: [b'0' as u16, 0u16]
            .iter()
            .flat_map(|w| w.to_ne_bytes())
            .collect(),
        vtype: REG_SZ,
    };
    assert_eq!(reg_value_as_u32(&dword), Some(0));
    assert_eq!(reg_value_as_u32(&text), Some(0));
    assert_eq!(parse_reg_number_text(" 10 "), Some(10));
    assert_eq!(parse_reg_number_text("1"), Some(1));
    assert_eq!(parse_reg_number_text(""), None);
    assert_eq!(parse_reg_number_text("-1"), None);
    assert_eq!(parse_reg_number_text("1.5"), None);
    assert_eq!(parse_reg_number_text("abc"), None);
    let binary = RegValue {
        bytes: vec![0, 0, 0, 0],
        vtype: REG_BINARY,
    };
    assert_eq!(reg_value_as_u32(&binary), None);
}

#[test]
fn windowed_opt_reads_exactly_one() {
    // ON is exactly `=1`; anything else (absent, 0, garbage) is off -
    // the verified-live OFF state is a present `=0`, not absence
    assert!(wgc_opt_on(Some("SwapEffectUpgradeEnable=1;")));
    assert!(!wgc_opt_on(Some("SwapEffectUpgradeEnable=0;")));
    assert!(!wgc_opt_on(None));
    assert!(!wgc_opt_on(Some("")));
    assert!(!wgc_opt_on(Some("GpuPreference=2;")));
}

#[test]
fn windowed_opt_build_writes_zero_on_off() {
    // unlike the per-exe GPU preference (whose off DELETES the token),
    // off here writes `=0`: byte-for-byte what the Settings toggle
    // itself does (verified live - off leaves the value present)
    assert_eq!(with_wgc_token(None, true), "SwapEffectUpgradeEnable=1;");
    assert_eq!(
        with_wgc_token(Some("SwapEffectUpgradeEnable=0;"), true),
        "SwapEffectUpgradeEnable=1;"
    );
    assert_eq!(
        with_wgc_token(Some("SwapEffectUpgradeEnable=1;"), false),
        "SwapEffectUpgradeEnable=0;"
    );
    assert_eq!(with_wgc_token(None, false), "SwapEffectUpgradeEnable=0;");
    // sibling tokens survive both directions
    assert_eq!(
        with_wgc_token(Some("GpuPreference=2;"), true),
        "GpuPreference=2;SwapEffectUpgradeEnable=1;"
    );
    assert_eq!(
        with_wgc_token(Some("GpuPreference=2;SwapEffectUpgradeEnable=1;"), false),
        "GpuPreference=2;SwapEffectUpgradeEnable=0;"
    );
}

#[test]
fn windowed_opt_supported_needs_win11() {
    // the Settings toggle does not exist before Win11 (RTM 22000):
    // unreadable build fails OPEN like every other gate here, only a
    // positively-identified old build hides the row
    assert!(windowed_opt_supported(None));
    assert!(!windowed_opt_supported(Some(19045))); // Win10 22H2
    assert!(!windowed_opt_supported(Some(21999)));
    assert!(windowed_opt_supported(Some(22000))); // Win11 RTM, the floor
    assert!(windowed_opt_supported(Some(26200)));
}

#[test]
fn pref_token_parser_is_generic() {
    // the shared parser behind both GPU and windowed prefs: exact key,
    // tolerant key case, strict value
    assert_eq!(
        parse_pref_token("SwapEffectUpgradeEnable=1;", "SwapEffectUpgradeEnable"),
        Some(1)
    );
    assert_eq!(
        parse_pref_token("swapeffectupgradeenable=0;", "SwapEffectUpgradeEnable"),
        Some(0)
    );
    assert_eq!(
        parse_pref_token("GpuPreference=2;", "SwapEffectUpgradeEnable"),
        None
    );
    assert_eq!(
        parse_pref_token("SwapEffectUpgradeEnable=x;", "SwapEffectUpgradeEnable"),
        None
    );
    assert_eq!(parse_pref_token("", "SwapEffectUpgradeEnable"), None);
}
