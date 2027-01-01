// tests/fixtures.ts - canned backend answers shared by component tests.
// Every value mirrors a bridge.ts contract; the mocks below only feed the
// UI, they never reimplement engine logic.

import type {
  CleanupHistory,
  CleanupScan,
  PagefileSettings,
  Settings,
  SystemInfo,
  TweakStates,
} from "../bridge";

export function settings(over: Partial<Settings> = {}): Settings {
  return {
    version: 3,
    auto_stop_minutes: 5,
    language: "en",
    theme: "dark",
    accent: "green",
    onboarding_done: true,
    game_advice_done: true,
    background_advice_done: true,
    dismissed_cards: [],
    ui_zoom_pct: 100,
    show_unsupported: false,
    ...over,
  };
}

export function tweakStates(over: Partial<TweakStates> = {}): TweakStates {
  return {
    game_dvr_enabled: true,
    storage_sense: false,
    game_mode: false,
    gpu_high_perf: "hidden",
    fso_disabled: "hidden",
    mouse_accel_off: false,
    windowed_game_opt: null,
    power_high_perf: "hidden",
    memory_integrity: "hidden",
    emulator_updated: false,
    emulator_version: "",
    ...over,
  };
}

export function pagefileSettings(
  over: Partial<PagefileSettings> = {},
): PagefileSettings {
  return {
    automatic: false,
    drives: [
      { drive: "C:", free_mb: 50000, mode: "system", min_mb: null, max_mb: null },
    ],
    pending: false,
    ram_total_mb: 32768,
    recommended_min_mb: 16384,
    recommended_max_mb: 49152,
    ...over,
  };
}

export function cleanupScan(): CleanupScan {
  return {
    categories: [
      { id: "user_temp", bytes: 10485760, partial: false },
      { id: "system_temp", bytes: 0, partial: false },
      { id: "recycle_bin", bytes: null, partial: false },
    ],
    history: { last_freed_bytes: 0, last_at: null, last_30d_bytes: 0 },
  };
}

/** persisted sweep memory without a scan (the cleanup_history answer):
    the landing card and the sweep page read this, measuring stays manual */
export function cleanupHistory(over: Partial<CleanupHistory> = {}): CleanupHistory {
  return {
    last_freed_bytes: 0,
    last_at: null,
    last_30d_bytes: 0,
    ...over,
  };
}

export function systemInfo(over: Partial<SystemInfo> = {}): SystemInfo {
  return {
    cpu: { name: "Core i7", max_mhz: 2700, cores: 4, threads: 8 },
    gpus: [],
    ram: { total_gb: 16, mem_type: "DDR4", speed_mhz: 3200 },
    disks: [],
    display: { width: 1920, height: 1080, refresh_hz: 60, scale_pct: 100 },
    system: {
      manufacturer: "Dell",
      model: "Precision",
      os_caption: "Windows 11 Pro",
      os_release: "25H2",
      directx: "DirectX 12",
    },
    ram_gb: 16,
    gpu_counters: false,
    powershell_available: true,
    ...over,
  };
}
