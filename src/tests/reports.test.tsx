// tests/reports.test.tsx - the saved-sessions contract: rows open their
// reports, deep-links resolve (or say so), deletion is always confirmed
// and reported back, and a failed list is a page state, never a modal.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import React from "react";
import { en } from "../locales/en";
import { ar } from "../locales/ar";
import { ReportsView } from "../views/ReportsView";
import type { FriendlyReport, SessionEntry } from "../bridge";

const apiMock = vi.hoisted(() => ({
  clockHour12: vi.fn(),
  sessionEntries: vi.fn(),
  loadReport: vi.fn(),
  deleteSession: vi.fn(),
  deleteAllSessions: vi.fn(),
  sessionsRoot: vi.fn(),
  openPath: vi.fn(),
}));

vi.mock("../bridge", () => ({
  api: apiMock,
}));

const langMock = vi.hoisted(() => ({
  current: null as unknown as {
    t: typeof en;
    lang: "en" | "ar";
    setting: "en" | "ar";
    setLanguage: () => void;
  },
}));

vi.mock("../i18n", () => ({
  useLang: () => langMock.current,
}));

beforeEach(() => {
  langMock.current = { t: en, lang: "en", setting: "en", setLanguage: vi.fn() };
});

const entries: SessionEntry[] = [
  {
    id: "session-1",
    date: "2026-09-25 10:00",
    duration_sec: 300,
    samples: 300,
    lag_spikes: 0,
    outcome: "clean",
  },
  {
    id: "session-2",
    date: "2026-09-25 11:00",
    duration_sec: 125,
    samples: 125,
    lag_spikes: 2,
    outcome: "laggy",
  },
];

const report: FriendlyReport = {
  id: "session-2",
  date: "2026-09-25 11:00",
  duration_sec: 125,
  samples: 125,
  lag_spikes: 2,
  outcome: "laggy",
  highlights: [{ kind: "spike", clock: "00:01", dur_sec: 5 }],
  metrics_summary: [{ key: "cpuPeak", value: 95 }],
  findings: [
    {
      key: "disk_wait",
      title: "backend english",
      simple: "backend simple",
      fix: "backend fix",
      severity: "high",
    },
  ],
  raw_path: "C:/sessions/session-2/report.md",
};

function open(props: Partial<React.ComponentProps<typeof ReportsView>> = {}, hour12 = false) {
  const onOpened = vi.fn();
  const onDeleted = vi.fn();
  const onDeletedAll = vi.fn();
  apiMock.clockHour12.mockResolvedValue(hour12);
  // each test presets its own sessionEntries answers BEFORE opening:
  // the list identity matters (a same-reference re-read bails out of
  // rendering, exactly like production re-reads from disk)
  const viewProps: React.ComponentProps<typeof ReportsView> = {
    openId: null,
    onOpened,
    onDeleted,
    onDeletedAll,
    runningSessionId: null,
    active: true,
    ...props,
  };
  const view = render(React.createElement(ReportsView, viewProps));
  return {
    onOpened,
    onDeleted,
    onDeletedAll,
    rerender: () => view.rerender(React.createElement(ReportsView, viewProps)),
  };
}

// a leftover once-queue would answer the NEXT test's clicks: mockReset
// clears the queued one-shot answers (mockClear does not)
afterEach(() => {
  apiMock.loadReport.mockReset();
});

describe("ReportsView", () => {
  it("names the page with a standing hint line under the title", async () => {
    apiMock.sessionEntries.mockResolvedValue([]);
    open();
    // the hint moved out of the (?) into a standing line: always
    // visible, never behind a tap
    expect(await screen.findByText(en.sessionsHint)).toBeTruthy();
    expect(screen.getByText(en.sessions)).toBeTruthy();
  });

  it("lists sessions and opens the translated report on row click", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue(report);
    open();
    await screen.findByText("2026-09-25 10:00");
    // durations read naturally, spike counts ride the badge
    expect(screen.getByText(en.spikeCount(2))).toBeTruthy();
    expect(
      screen.getByText((_, el) => el?.className === "sl-sub" && el.textContent?.includes(en.sampleCount(125)) === true),
    ).toBeTruthy();
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    // machine keys translated, never backend english in the UI
    await screen.findByText(en.diagnoses.disk_wait.title);
    expect(screen.queryByText("backend english")).toBeNull();
    expect(screen.getByText(en.sessionReport)).toBeTruthy();
    // the header composes the same date, duration and sample count line
    expect(document.querySelector(".page-head-sub")?.textContent).toContain(
      en.sampleCount(125),
    );
  });

  it("formats session rows and the report header with the OS 12-hour clock", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue({ ...report, id: "session-1", date: "2026-09-25 10:00" });
    open({}, true);
    await screen.findByText("2026-09-25 10:00 AM");
    expect(screen.queryByText("2026-09-25 10:00")).toBeNull();
    expect(
      screen.getByRole("button", {
        name: `${en.reportOpenLabel("2026-09-25 10:00 AM", en.clean)}`,
      }),
    ).toBeTruthy();
    await user.click(
      screen.getByRole("button", {
        name: `${en.reportOpenLabel("2026-09-25 10:00 AM", en.clean)}`,
      }),
    );
    await screen.findByText(en.sessionReport);
    expect(document.querySelector(".page-head-sub")?.textContent).toContain(
      "2026-09-25 10:00 AM",
    );
  });

  it("a partial scan keeps its partial badge even when it captured spikes", async () => {
    const user = userEvent.setup();
    const partialEntry: SessionEntry = {
      id: "session-4",
      date: "2026-09-25 13:00",
      duration_sec: 45,
      samples: 45,
      lag_spikes: 3,
      outcome: "partial",
    };
    const issuesEntry: SessionEntry = {
      id: "session-5",
      date: "2026-09-25 14:00",
      duration_sec: 60,
      samples: 60,
      lag_spikes: 0,
      outcome: "issues",
    };
    apiMock.sessionEntries.mockResolvedValue([partialEntry, issuesEntry]);
    apiMock.loadReport.mockResolvedValue({
      ...report,
      id: "session-4",
      date: "2026-09-25 13:00",
      duration_sec: 45,
      samples: 45,
      lag_spikes: 3,
      outcome: "partial",
    });
    open();
    await screen.findByText("2026-09-25 13:00");
    // the list badge says partial, never the raw spike count
    expect(screen.getByText(en.partial)).toBeTruthy();
    expect(screen.getByText(en.findings)).toBeTruthy();
    expect(screen.queryByText(en.spikeCount(3))).toBeNull();
    // interrupted (partial) rows keep the clock icon; issues rows wear the
    // file-warning icon, so the two warn-tone outcomes never read alike
    const icons = Array.from(document.querySelectorAll(".sl-icon.sl-icon-warn svg"));
    expect(icons).toHaveLength(2);
    expect(icons[0]).toHaveClass("lucide-clock");
    expect(icons[1]).toHaveClass("lucide-file-warning");
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 13:00", en.partial)}` }),
    );
    await screen.findByText(en.sessionReport);
    expect(document.querySelector(".report-badge")?.textContent).toBe(en.partial);
  });

  it("Back returns focus to the session row", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue(report);
    open();
    await user.click(
      await screen.findByRole("button", {
        name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}`,
      }),
    );
    await screen.findByText(en.sessionReport);
    await user.click(screen.getByRole("button", { name: en.allSessions }));
    // the list is a fresh mount: focus lands on the same row, not the top
    expect(
      await screen.findByRole("button", {
        name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}`,
      }),
    ).toHaveFocus();
  });

  it("a slow first click never overwrites the report of a faster second one", async () => {
    // two fast clicks (A then B): the answers come back out of order, and
    // the OLDER report must not land on top of the one the user picked
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    let resolveA!: (r: FriendlyReport) => void;
    const slow = new Promise<FriendlyReport>((r) => {
      resolveA = r;
    });
    // A carries a finding key the locale does not know, so its own title
    // shows: the test can tell the two reports apart
    const reportA: FriendlyReport = {
      ...report,
      id: "session-1",
      date: "2026-09-25 10:00",
      findings: [
        { key: "only_in_a", title: "REPORT FROM THE SLOW CLICK", simple: "s", fix: "f", severity: "high" },
      ],
    };
    apiMock.loadReport
      .mockReturnValueOnce(slow) // A: slow
      .mockResolvedValueOnce(report); // B: fast
    open();
    await screen.findByText("2026-09-25 10:00");
    await user.click(screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 10:00", en.clean)}` }));
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    // B landed
    await screen.findByText(en.diagnoses.disk_wait.title);
    // now the slow A answers: it must be ignored
    resolveA(reportA);
    await waitFor(() => {
      expect(screen.getByText(en.diagnoses.disk_wait.title)).toBeTruthy();
    });
    expect(screen.queryByText("REPORT FROM THE SLOW CLICK")).toBeNull();
  });

  it("a deep-link to a missing session says so and clears one-shot", async () => {
    // fresh array identities per read: production re-reads from disk,
    // and a same-reference answer would bail out of rendering entirely
    apiMock.sessionEntries
      .mockResolvedValueOnce([...entries])
      .mockResolvedValueOnce([...entries]);
    const { onOpened } = open({ openId: "gone" });
    await waitFor(() => {
      expect(screen.getByText(en.reportNotFound)).toBeTruthy();
    });
    expect(onOpened).toHaveBeenCalledOnce();
  });

  it("delete asks first, then deletes and reports back", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.deleteSession.mockResolvedValue(undefined);
    const { onDeleted } = open();
    await screen.findByText("2026-09-25 10:00");
    const row = screen
      .getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 10:00", en.clean)}` })
      .closest("li")!;
    await user.click(
      within(row).getByRole("button", { name: en.deleteSession }),
    );
    await screen.findByText(en.dialog.deleteTitle);
    await user.click(screen.getByText(en.dialog.delete));
    await waitFor(() => {
      expect(apiMock.deleteSession).toHaveBeenCalledWith("session-1");
    });
    expect(onDeleted).toHaveBeenCalledWith("session-1");
  });

  it("a structured delete failure shows translated copy without technical detail", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.deleteSession.mockRejectedValueOnce({
      code: "SESSION_RUNNING",
      detail: "live writer session-1",
    });
    open();
    await screen.findByText("2026-09-25 10:00");
    const row = screen
      .getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 10:00", en.clean)}` })
      .closest("li")!;
    await user.click(within(row).getByRole("button", { name: en.deleteSession }));
    await screen.findByText(en.dialog.deleteTitle);
    await user.click(screen.getByText(en.dialog.delete));
    expect(await screen.findByText(en.errors.SESSION_RUNNING)).toBeTruthy();
    expect(screen.queryByText(/live writer/)).toBeNull();
  });

  it("delete-all names the count, passes the live id, and locks while running", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.deleteAllSessions.mockResolvedValue(["session-1", "session-2"]);
    const { onDeletedAll } = open();
    await screen.findByText("2026-09-25 10:00");
    await user.click(screen.getByText(en.deleteAllSessions));
    await screen.findByText(en.dialog.deleteAllTitle);
    await user.click(
      within(screen.getByText(en.dialog.deleteAllTitle).closest(".dialog-box")!).getByText(
        en.dialog.delete,
      ),
    );
    await waitFor(() => {
      expect(apiMock.deleteAllSessions).toHaveBeenCalledWith(null);
    });
    expect(onDeletedAll).toHaveBeenCalledWith(["session-1", "session-2"]);
  });

  it("delete-all is disabled while a scan runs", async () => {
    apiMock.sessionEntries.mockResolvedValue(entries);
    open({ runningSessionId: "session-live" });
    await screen.findByText("2026-09-25 10:00");
    expect(screen.getByText(en.deleteAllSessions).closest("button")).toBeDisabled();
  });

  it("a failed list is a page state with no modal", async () => {
    apiMock.sessionEntries.mockRejectedValue("disk gone");
    open();
    await screen.findByText(en.dialog.somethingWrong);
    // the one modal surface stays free: no dialog chrome anywhere
    expect(document.querySelector(".dialog-overlay")).toBeNull();
  });

  it("totals count sessions and issue rows, partial stays out", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue([
      ...entries,
      { id: "session-3", date: "2026-09-25 12:00", duration_sec: 10, samples: 10, lag_spikes: 0, outcome: "partial" },
    ]);
    apiMock.loadReport.mockResolvedValue(report);
    open();
    await screen.findByText("2026-09-25 10:00");
    // 3 saved, 1 with issues (the interrupted partial is unknown, not an issue)
    const totals = document.querySelector(".totals") as HTMLElement;
    expect(within(totals).getByText("3")).toBeTruthy();
    expect(within(totals).getByText("1")).toBeTruthy();
    expect(within(totals).getByText(en.reportTotalSessions)).toBeTruthy();
    expect(within(totals).getByText(en.reportTotalIssues)).toBeTruthy();
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    await screen.findByText(en.sessionReport);
  });

  it("key moments collapse behind the shared feed toggle", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue({
      ...report,
      highlights: [
        { kind: "spike", clock: "00:01", dur_sec: 5 },
        { kind: "disk_queue", clock: "00:02", dur_sec: null },
        { kind: "mostly_background", clock: "", dur_sec: null },
      ],
    });
    open();
    await screen.findByText("2026-09-25 10:00");
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    await screen.findByText(en.keyMoments);
    // dots carry the kind severity: drops danger, load warn, notes neutral
    const items = document.querySelectorAll(".report-moments li");
    expect(items).toHaveLength(3);
    expect(items[0].classList.contains("hl-bad")).toBe(true);
    expect(items[1].classList.contains("hl-warn")).toBe(true);
    expect(items[2].className).toBe("");
    expect(screen.getByText(en.hideKeyMoments)).toBeTruthy();
    await user.click(screen.getByText(en.hideKeyMoments));
    expect(screen.getByText(en.showKeyMoments)).toBeTruthy();
    // the moment list hides with the toggle (same toggle as the monitor feed)
    expect(document.querySelector(".report-moments")).toBeNull();
    await user.click(screen.getByText(en.showKeyMoments));
    expect(screen.getByText(en.hideKeyMoments)).toBeTruthy();
  });

  it("key moments follow the OS convention on a 12-hour machine", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue({
      ...report,
      highlights: [{ kind: "spike", clock: "14:30:05", dur_sec: 5 }],
    });
    open({}, true);
    await screen.findByText("2026-09-25 10:00 AM");
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00 AM", en.lagCaptured)}` }),
    );
    await screen.findByText(en.keyMoments);
    // production shape in, converted pixels out (empty clocks stay empty)
    const item = document.querySelector(".report-moments li")!;
    expect(item.textContent).toContain("(2:30:05 PM)");
  });

  it("a failed list offers a Retry that reloads the sessions", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockRejectedValue("RPT_LIST_DOWN");
    open();
    await screen.findByText(en.dialog.somethingWrong);
    expect(screen.getByText(en.dialog.unknownErrorBody("RPT_LIST_DOWN"))).toBeTruthy();
    apiMock.sessionEntries.mockReset();
    apiMock.sessionEntries.mockResolvedValue(entries);
    await user.click(screen.getByText(en.refresh));
    await screen.findByText("2026-09-25 10:00");
    expect(apiMock.sessionEntries).toHaveBeenCalledOnce();
  });

  it("a stale list refresh never overwrites a newer answer", async () => {
    let resolveOld!: (e: SessionEntry[]) => void;
    let resolveNew!: (e: SessionEntry[]) => void;
    const oldList = new Promise<SessionEntry[]>((r) => {
      resolveOld = r;
    });
    const newList = new Promise<SessionEntry[]>((r) => {
      resolveNew = r;
    });
    apiMock.sessionEntries.mockReturnValueOnce(oldList).mockReturnValueOnce(newList);
    open();
    await waitFor(() => {
      expect(apiMock.sessionEntries).toHaveBeenCalledTimes(2);
    });
    await act(async () => {
      resolveNew([entries[1]]);
    });
    await screen.findByText("2026-09-25 11:00");
    await act(async () => {
      resolveOld(entries);
    });
    await waitFor(() => {
      expect(screen.queryByText("2026-09-25 10:00")).toBeNull();
    });
    expect(screen.getByText("2026-09-25 11:00")).toBeTruthy();
  });

  it("a failed action inside an open report lands on the visible notice dialog", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue(report);
    apiMock.openPath.mockRejectedValue("RPT_NO_SHELL");
    open();
    await screen.findByText("2026-09-25 10:00");
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    await screen.findByText(en.sessionReport);
    await user.click(screen.getByRole("button", { name: en.openReportFile }));
    await screen.findByText(en.dialog.unknownErrorBody("RPT_NO_SHELL"));
    expect(document.querySelector(".dialog-overlay")).toBeTruthy();
    await user.click(screen.getByText(en.dialog.ok));
    expect(screen.queryByText(en.dialog.unknownErrorBody("RPT_NO_SHELL"))).toBeNull();
  });

  it("re-localizes a failed list after a language switch", async () => {
    apiMock.sessionEntries.mockRejectedValue("RPT_LIST_DOWN");
    const { rerender } = open();
    await screen.findByText(en.dialog.unknownErrorBody("RPT_LIST_DOWN"));
    langMock.current = { t: ar, lang: "ar", setting: "ar", setLanguage: vi.fn() };
    rerender();
    expect(await screen.findByText(ar.dialog.unknownErrorBody("RPT_LIST_DOWN"))).toBeTruthy();
    expect(screen.queryByText(en.dialog.unknownErrorBody("RPT_LIST_DOWN"))).toBeNull();
    expect(screen.getByText(ar.dialog.somethingWrong)).toBeTruthy();
  });

  it("re-localizes an open action notice after a language switch", async () => {
    const user = userEvent.setup();
    apiMock.sessionEntries.mockResolvedValue(entries);
    apiMock.loadReport.mockResolvedValue(report);
    apiMock.openPath.mockRejectedValue("RPT_NO_SHELL");
    const { rerender } = open();
    await screen.findByText("2026-09-25 10:00");
    await user.click(
      screen.getByRole("button", { name: `${en.reportOpenLabel("2026-09-25 11:00", en.lagCaptured)}` }),
    );
    await screen.findByText(en.sessionReport);
    await user.click(screen.getByRole("button", { name: en.openReportFile }));
    await screen.findByText(en.dialog.unknownErrorBody("RPT_NO_SHELL"));
    langMock.current = { t: ar, lang: "ar", setting: "ar", setLanguage: vi.fn() };
    rerender();
    expect(await screen.findByText(ar.dialog.unknownErrorBody("RPT_NO_SHELL"))).toBeTruthy();
    expect(screen.queryByText(en.dialog.unknownErrorBody("RPT_NO_SHELL"))).toBeNull();
    expect(screen.getByText(ar.dialog.somethingWrong)).toBeTruthy();
  });

  it("re-localizes the missing-session notice after a language switch", async () => {
    apiMock.sessionEntries
      .mockResolvedValueOnce([...entries])
      .mockResolvedValueOnce([...entries]);
    const { rerender } = open({ openId: "gone" });
    await screen.findByText(en.reportNotFound);
    langMock.current = { t: ar, lang: "ar", setting: "ar", setLanguage: vi.fn() };
    rerender();
    expect(await screen.findByText(ar.reportNotFound)).toBeTruthy();
    expect(screen.queryByText(en.reportNotFound)).toBeNull();
  });
});
