// tray.test.ts - the tray's two decisions, as tests.
// The native surface is Rust's (tray.rs); this pins the frontend-owned part:
// WHEN the tooltip changes, and whether Quick scan starts or only shows.

import { describe, expect, it } from "vitest";
import {
  hasLiveResult,
  quickScanIntent,
  scanPercent,
  stepScanPercent,
  trayTooltipState,
  TOOLTIP_STEP_PCT,
} from "../tray";
import type { StatusPayload, UiState } from "../bridge";

function ui(over: Partial<UiState> = {}): UiState {
  return {
    v: 1,
    session: "session-1",
    started_at: null,
    time: "00:00",
    game_running: true,
    game_visible: true,
    overall: "ok",
    lag_count: 0,
    issue_kinds: 0,
    bars: { cpu: 0, ram: 0, gpu: null, disk: 0 },
    history: { cpu: [], ram: [], gpu: [], disk: [] },
    spikes: [],
    elapsed_sec: 0,
    auto_stop_sec: 300,
    feed: [],
    diagnoses: [],
    samples_count: 10,
    emulator: null,
    ...over,
  };
}

describe("stepScanPercent", () => {
  it("steps down to 5% bands and keeps 100 exact", () => {
    expect(TOOLTIP_STEP_PCT).toBe(5);
    expect(stepScanPercent(0)).toBe(0);
    expect(stepScanPercent(4.9)).toBe(0);
    expect(stepScanPercent(5)).toBe(5);
    expect(stepScanPercent(9)).toBe(5);
    expect(stepScanPercent(99)).toBe(95);
    expect(stepScanPercent(99.9)).toBe(95);
    expect(stepScanPercent(100)).toBe(100);
  });

  it("clamps out-of-range values before stepping", () => {
    expect(stepScanPercent(-10)).toBe(0);
    expect(stepScanPercent(150)).toBe(100);
  });
});

describe("trayTooltipState", () => {
  it("reads a running scan at 0% as scanning, never idle", () => {
    const payload: StatusPayload = {
      status: "running",
      ui: ui({ elapsed_sec: 0, auto_stop_sec: 300 }),
    };
    expect(trayTooltipState(payload, null)).toEqual({ kind: "scanning", percent: 0 });
  });

  it("moves in 5% steps while measuring and keeps a stopping scan live", () => {
    const a: StatusPayload = {
      status: "running",
      ui: ui({ elapsed_sec: 15, auto_stop_sec: 300 }),
    };
    const b: StatusPayload = {
      status: "running",
      ui: ui({ elapsed_sec: 21, auto_stop_sec: 300 }),
    };
    expect(trayTooltipState(a, null)).toEqual({ kind: "scanning", percent: 5 });
    // 7% rounds down to the same 5% step: the composed text stays equal,
    // so App skips the duplicate IPC push
    expect(trayTooltipState(b, null)).toEqual({ kind: "scanning", percent: 5 });
    const stopping: StatusPayload = {
      status: "stopping",
      ui: ui({ elapsed_sec: 150, auto_stop_sec: 300 }),
    };
    expect(trayTooltipState(stopping, null)).toEqual({ kind: "scanning", percent: 50 });
  });

  it("shows scanning 100 at the end of a plan", () => {
    const payload: StatusPayload = {
      status: "running",
      ui: ui({ elapsed_sec: 300, auto_stop_sec: 300 }),
    };
    expect(trayTooltipState(payload, null)).toEqual({ kind: "scanning", percent: 100 });
  });

  it("falls back to done for an unread verdict and idle otherwise", () => {
    expect(
      trayTooltipState({ status: "finished", ui: ui({ samples_count: 10 }) }, null),
    ).toEqual({ kind: "done" });
    expect(trayTooltipState({ status: "idle", ui: null }, null)).toEqual({ kind: "idle" });
    expect(
      trayTooltipState({ status: "finished", ui: ui({ samples_count: 10 }) }, "session-1"),
    ).toEqual({ kind: "idle" });
  });

  it("falls back to idle when a running scan carries no stop plan", () => {
    expect(
      trayTooltipState({ status: "running", ui: ui({ auto_stop_sec: null }) }, null),
    ).toEqual({ kind: "idle" });
    expect(trayTooltipState({ status: "running", ui: ui({ auto_stop_sec: 0 }) }, null)).toEqual({
      kind: "idle",
    });
  });
});

describe("quickScanIntent", () => {
  it("stops while a scan is running (the item reads Stop then)", () => {
    expect(quickScanIntent({ status: "running", ui: null })).toBe("stop");
  });

  it("only shows the window while a scan is winding down", () => {
    expect(quickScanIntent({ status: "stopping", ui: null })).toBe("show");
  });

  it("starts over an unread verdict (an explicit press means a new scan)", () => {
    // the old verdict stays saved in Reports; the new run replaces the card
    const payload: StatusPayload = { status: "finished", ui: ui({ samples_count: 10 }) };
    expect(quickScanIntent(payload)).toBe("start");
  });

  it("starts on idle and on empty finishes (nothing running)", () => {
    expect(quickScanIntent({ status: "idle", ui: null })).toBe("start");
    const empty: StatusPayload = { status: "finished", ui: ui({ samples_count: 0 }) };
    expect(quickScanIntent(empty)).toBe("start");
    const noSession: StatusPayload = { status: "finished", ui: ui({ session: null }) };
    expect(quickScanIntent(noSession)).toBe("start");
  });
});

describe("scanPercent", () => {
  it("reads elapsed over auto-stop while measuring, clamped 0 to 100", () => {
    expect(scanPercent({ status: "running", ui: ui({ elapsed_sec: 150, auto_stop_sec: 300 }) })).toBe(
      50,
    );
    expect(scanPercent({ status: "stopping", ui: ui({ elapsed_sec: 150, auto_stop_sec: 300 }) })).toBe(
      50,
    );
    expect(scanPercent({ status: "running", ui: ui({ elapsed_sec: 999, auto_stop_sec: 300 }) })).toBe(
      100,
    );
  });

  it("is null whenever nothing is measuring", () => {
    expect(scanPercent({ status: "idle", ui: null })).toBeNull();
    expect(scanPercent({ status: "finished", ui: ui() })).toBeNull();
    expect(scanPercent({ status: "running", ui: null })).toBeNull();
    expect(scanPercent({ status: "running", ui: ui({ auto_stop_sec: null }) })).toBeNull();
    expect(scanPercent({ status: "running", ui: ui({ auto_stop_sec: 0 }) })).toBeNull();
  });
});

describe("hasLiveResult", () => {
  it("is true for an unread verdict with samples", () => {
    expect(hasLiveResult({ status: "finished", ui: ui({ samples_count: 10 }) }, null)).toBe(true);
  });

  it("is false once dismissed, empty, session-less, or not finished", () => {
    const done: StatusPayload = {
      status: "finished",
      ui: ui({ session: "session-1", samples_count: 10 }),
    };
    expect(hasLiveResult(done, "session-1")).toBe(false);
    expect(hasLiveResult({ status: "finished", ui: ui({ samples_count: 0 }) }, null)).toBe(false);
    expect(hasLiveResult({ status: "finished", ui: ui({ session: null }) }, null)).toBe(false);
    expect(hasLiveResult({ status: "running", ui: ui() }, null)).toBe(false);
    expect(hasLiveResult({ status: "idle", ui: null }, null)).toBe(false);
  });
});
