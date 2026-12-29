// tests/toolsSweep.test.tsx - the storage sweep contract: the page opens
// under a plain header (title plus desc, like virtual memory) with the
// sweep memory lined below it (last run plus last-30-days, or the never
// line), the landing card shows the last run without a badge, scan runs
// first (never on open), category names come from machine-key records,
// only non-empty places auto-tick, zero/unreadable rows are muted and
// never cleaned, partial rows wear "~" with one shared legend, and Clean
// deletes exactly the ticked ids.

import { describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import React from "react";
import { en } from "../locales/en";
import { ToolsView } from "../views/ToolsView";
import { cleanupHistory, cleanupScan, pagefileSettings, settings, tweakStates } from "./fixtures";

const apiMock = vi.hoisted(() => ({
  tweakStates: vi.fn(),
  pagefileSettings: vi.fn(),
  cleanupHistory: vi.fn(),
  clockHour12: vi.fn(),
  getSettings: vi.fn(),
  dismissIntroCard: vi.fn(),
  setTweak: vi.fn(),
  storageScan: vi.fn(),
  storageDeepScan: vi.fn(),
  storageClean: vi.fn(),
  validatePagefileSettings: vi.fn(),
  applyPagefileSettings: vi.fn(),
  scheduleReboot: vi.fn(),
}));

vi.mock("../bridge", () => ({
  api: apiMock,
  notifyFeatureStateChanged: vi.fn(),
}));

vi.mock("../i18n", () => ({
  useLang: () => ({ t: en, lang: "en", setting: "en", setLanguage: vi.fn() }),
}));

async function openSweep(
  user: ReturnType<typeof userEvent.setup>,
  history = cleanupHistory(),
  dismissed: string[] = [],
) {
  apiMock.tweakStates.mockResolvedValue(tweakStates());
  apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
  apiMock.cleanupHistory.mockResolvedValue(history);
  apiMock.clockHour12.mockResolvedValue(false);
  apiMock.getSettings.mockResolvedValue(settings({ dismissed_cards: dismissed }));
  render(
    React.createElement(ToolsView, {
      active: true,
      toolOpenId: null,
      onToolOpened: vi.fn(),
      onCleaningChange: vi.fn(),
      showUnsupported: false,
      onShowUnsupported: vi.fn(),
    }),
  );
  await user.click(screen.getByText(en.toolCleanup));
  // the page opens on the idle hero (spot art, no collapse, no read
  // to wait for - the standing header is always up, the intro card
  // below it until dismissed, so assert structure, not either text)
  await waitFor(() => {
    expect(document.querySelector(".page-head")).toBeTruthy();
  });
  expect(document.querySelector(".cleanup-idle svg.tool-spot")).toBeTruthy();
  expect(apiMock.storageScan).not.toHaveBeenCalled();
}

describe("ToolsView storage sweep", () => {
  it("the mode pills are one tab stop and arrow to deep", async () => {
    const user = userEvent.setup();
    await openSweep(user);
    const group = screen.getByRole("radiogroup", { name: en.cleanupTitle });
    const quick = within(group).getByRole("radio", { name: en.cleanupModeQuick });
    const deep = within(group).getByRole("radio", { name: en.cleanupModeDeep });
    expect(quick.tabIndex).toBe(0);
    expect(deep.tabIndex).toBe(-1);
    quick.focus();
    await user.keyboard("{ArrowRight}");
    expect(deep).toHaveAttribute("aria-checked", "true");
    expect(deep).toHaveFocus();
  });

  it("scans on demand and auto-ticks only measured places", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    await openSweep(user);
    const scanBtn = screen.getByRole("button", { name: en.cleanupScan });
    expect(scanBtn.className).toContain("btn-primary");
    await user.click(scanBtn);
    // machine keys translated, never raw ids
    await screen.findByText(en.cleanupCatUserTemp);
    // once the scan exists, Scan steps back to ghost so Clean is the primary
    expect(
      screen.getByRole("button", { name: en.cleanupRescan }).className,
    ).toContain("btn-ghost");
    expect(screen.queryByText("user_temp")).toBeNull();
    const ticked = screen.getByRole("checkbox", { name: en.cleanupCatUserTemp });
    expect(ticked).toBeChecked();
    // zero and unreadable rows stay visible but muted and unticked
    const zero = screen.getByRole("checkbox", { name: en.cleanupCatSystemTemp });
    expect(zero).not.toBeChecked();
    expect(zero).toBeDisabled();
    const unknown = screen.getByRole("checkbox", { name: en.cleanupCatRecycle });
    expect(unknown).not.toBeChecked();
    expect(unknown).toBeDisabled();
  });

  it("partial rows show ~, stay ticked, and explain the mark once", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue({
      categories: [
        { id: "user_temp", bytes: 10485760, partial: true },
        { id: "system_temp", bytes: null, partial: false },
        { id: "recycle_bin", bytes: null, partial: false },
      ],
      history: cleanupHistory(),
    });
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    // the partial sum wears its mark but the row stays actionable
    // (the clean path skips what it cannot touch, like the measure)
    await screen.findByText("~10.0 MB");
    const ticked = screen.getByRole("checkbox", { name: en.cleanupCatUserTemp });
    expect(ticked).toBeChecked();
    expect(ticked).toBeEnabled();
    // one shared legend under the list, never one per row
    expect(screen.getByText(en.cleanupPartialNote)).toBeTruthy();
  });

  it("cleans exactly the ticked ids after confirming", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    apiMock.storageClean.mockResolvedValue([
      { id: "user_temp", freed_bytes: 10485760 },
    ]);
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    await screen.findByText(en.cleanupCatUserTemp);
    await user.click(screen.getByText(en.cleanupClean));
    // the confirm names the ticked places, like a delete confirm
    await screen.findByText(en.cleanupConfirmTitle);
    await user.click(
      within(screen.getByText(en.cleanupConfirmTitle).closest(".dialog-box")!).getByText(
        en.cleanupClean,
      ),
    );
    await waitFor(() => {
      expect(apiMock.storageClean).toHaveBeenCalledOnce();
    });
    expect(apiMock.storageClean.mock.calls[0][0]).toEqual(["user_temp"]);
    // the payoff is a measured number, never an estimate
    expect(await screen.findByText(en.cleanupFreed(10))).toBeTruthy();
    // and the cleaned payoff names what each cleaned place freed
    expect(screen.getByText(en.cleanupFreedByPlace)).toBeTruthy();
    const freedRow = document.querySelector(".cleanup-freed-row")!;
    expect(within(freedRow as HTMLElement).getByText(en.cleanupCatUserTemp)).toBeTruthy();
    expect(within(freedRow as HTMLElement).getByText("10.0 MB")).toBeTruthy();
  });

  it("shows each scanning category as it arrives, then swaps to results", async () => {
    const user = userEvent.setup();
    let resolveScan!: (v: ReturnType<typeof cleanupScan>) => void;
    let progress!: (ev: { event: "category"; id: string; index: number; total: number }) => void;
    apiMock.storageScan.mockImplementation(
      (cb: (ev: { event: "category"; id: string; index: number; total: number }) => void) =>
        new Promise<ReturnType<typeof cleanupScan>>((r) => {
          progress = cb;
          resolveScan = r;
        }),
    );
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    await waitFor(() => {
      expect(apiMock.storageScan).toHaveBeenCalledOnce();
    });
    expect(document.querySelector(".cleanup-progress")).toBeTruthy();
    expect(document.querySelector(".cleanup-working-spot")).toBeTruthy();
    act(() => progress({ event: "category", id: "user_temp", index: 0, total: 3 }));
    expect(document.querySelector(".cleanup-step.is-active")?.textContent).toContain(
      en.cleanupCatUserTemp,
    );
    expect(document.querySelectorAll(".cleanup-step")).toHaveLength(3);
    expect(screen.getByText("1 / 3")).toBeTruthy();
    act(() => progress({ event: "category", id: "system_temp", index: 1, total: 3 }));
    const steps = document.querySelectorAll(".cleanup-step");
    expect(steps[0].className).toContain("is-done");
    expect(steps[1].className).toContain("is-active");
    expect(steps[2].className).toContain("is-pending");
    expect(
      (document.querySelector(".cleanup-progress-track .progress-fill") as HTMLElement)
        .style.width,
    ).toMatch(/^66\.6/);
    await act(async () => {
      resolveScan(cleanupScan());
    });
    await screen.findByText(en.cleanupReadyToFree);
    expect(document.querySelector(".cleanup-progress")).toBeNull();
    expect(document.querySelector(".cleanup-list .cleanup-row")).toBeTruthy();
  });

  it("rows toggle from their label, their body, and carry a share meter", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    await screen.findByText(en.cleanupReadyToFree);
    const checkbox = screen.getByRole("checkbox", { name: en.cleanupCatUserTemp });
    const row = checkbox.closest(".cleanup-row")!;
    expect(checkbox.className).toContain("focus-ring");
    expect(row.className).toContain("is-selected");
    expect(row.querySelector(".cleanup-share > span")).toBeTruthy();
    // clicking the name label unticks it through the real input
    await user.click(screen.getByText(en.cleanupCatUserTemp));
    expect(checkbox).not.toBeChecked();
    expect(row.className).not.toContain("is-selected");
    // clicking the row body (the size cell) ticks it again
    await user.click(row.querySelector(".cleanup-size")!);
    expect(checkbox).toBeChecked();
    expect(row.className).toContain("is-selected");
  });

  it("cleaning shows each selected place as a live step until the payoff", async () => {
    const user = userEvent.setup();
    let resolveClean!: (v: { id: string; freed_bytes: number | null }[]) => void;
    let progress!: (ev: { event: "category"; id: string; index: number; total: number }) => void;
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    apiMock.storageClean.mockImplementation(
      (
        _ids: string[],
        cb: (ev: { event: "category"; id: string; index: number; total: number }) => void,
      ) =>
        new Promise<{ id: string; freed_bytes: number | null }[]>((r) => {
          progress = cb;
          resolveClean = r;
        }),
    );
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    await screen.findByText(en.cleanupReadyToFree);
    await user.click(screen.getByText(en.cleanupClean));
    await user.click(
      within(screen.getByText(en.cleanupConfirmTitle).closest(".dialog-box")!).getByText(
        en.cleanupClean,
      ),
    );
    await waitFor(() => {
      expect(apiMock.storageClean).toHaveBeenCalledOnce();
    });
    expect(document.querySelector(".cleanup-progress")).toBeTruthy();
    expect(document.querySelector(".cleanup-step.is-pending")?.textContent).toContain(
      en.cleanupCatUserTemp,
    );
    act(() => progress({ event: "category", id: "user_temp", index: 0, total: 1 }));
    expect(document.querySelector(".cleanup-step.is-active")?.textContent).toContain(
      en.cleanupCatUserTemp,
    );
    expect(document.querySelector(".cleanup-working-title")?.textContent).toContain(
      en.cleanupCleaning,
    );
    await act(async () => {
      resolveClean([{ id: "user_temp", freed_bytes: 10485760 }]);
    });
    await screen.findByText(en.cleanupCleanedTag);
    expect(document.querySelector(".cleanup-progress")).toBeNull();
  });

  it("idle invites, scanned shows hero plus breakdown, cleaned celebrates", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    apiMock.storageClean.mockResolvedValue([
      { id: "user_temp", freed_bytes: 10485760 },
    ]);
    await openSweep(user);
    // idle: spot hero with the mode pills, no list yet
    expect(document.querySelector(".cleanup-idle svg.tool-spot")).toBeTruthy();
    expect(document.querySelector(".cleanup-list")).toBeNull();
    // scanned: selected hero plus one bar segment per measured place
    await user.click(screen.getByText(en.cleanupScan));
    await screen.findByText(en.cleanupReadyToFree);
    const bars = document.querySelectorAll(".cleanup-bars > span");
    expect(bars).toHaveLength(1);
    expect(
      document.querySelector(".cleanup-row .cleanup-dot"),
    ).toBeTruthy();
    // cleaned: payoff hero with a way back, list gone until rescan
    await user.click(screen.getByText(en.cleanupClean));
    await user.click(
      within(screen.getByText(en.cleanupConfirmTitle).closest(".dialog-box")!).getByText(
        en.cleanupClean,
      ),
    );
    await screen.findByText(en.cleanupCleanedTag);
    expect(document.querySelector(".cleanup-list")).toBeNull();
    await user.click(screen.getByText(en.cleanupRescan));
    await screen.findByText(en.cleanupReadyToFree);
  });

  it("standing header stays while the intro card is dismissed", async () => {
    const user = userEvent.setup();
    await openSweep(user, cleanupHistory(), ["cleanup"]);
    // dismissed card: the standing header (title plus short scope
    // line) stays, the intro is gone
    const head = document.querySelector(".page-head")!;
    expect(head.querySelector(".page-head-title")?.textContent).toBe(
      en.toolCleanup,
    );
    expect(head.querySelector(".page-head-sub")?.textContent).toBe(
      en.toolCleanupDesc,
    );
    expect(screen.queryByText(en.introCleanupTitle)).toBeNull();
    // the history line still shows under the header
    expect(screen.getByText(en.cleanupLastNever)).toBeTruthy();
  });

  it("landing card shows the last run, never a badge", async () => {
    apiMock.tweakStates.mockResolvedValue(tweakStates());
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.clockHour12.mockResolvedValue(false);
    apiMock.getSettings.mockResolvedValue(settings());
    apiMock.cleanupHistory.mockResolvedValue(
      cleanupHistory({
        last_freed_bytes: 10485760,
        last_at: "2026-09-20T14:30:00",
        last_30d_bytes: 20971520,
      }),
    );
    render(
      React.createElement(ToolsView, {
        active: true,
        toolOpenId: null,
        onToolOpened: vi.fn(),
        onCleaningChange: vi.fn(),
      showUnsupported: false,
      onShowUnsupported: vi.fn(),
      }),
    );
    // past measured truth on the card face (badge-less: cleanup is not
    // a health state, a color would invent one)
    await screen.findByText(en.cleanupLast(10, "2026-09-20 14:30"));
    const card = screen.getByText(en.toolCleanup).closest(".tool-card")!;
    expect(card.querySelector(".tool-badge")).toBeNull();
  });

  it("sweep page lines the full memory under its header", async () => {
    const user = userEvent.setup();
    apiMock.storageScan.mockResolvedValue(cleanupScan());
    await openSweep(
      user,
      cleanupHistory({
        last_freed_bytes: 10485760,
        last_at: "2026-09-20T14:30:00",
        last_30d_bytes: 20971520,
      }),
    );
    // last run plus last-30-days, the same shapes the old summary used
    await screen.findByText(
      `${en.cleanupLast(10, "2026-09-20 14:30")} · ${en.cleanup30d(20)}`,
    );
    const memory = document.querySelector(".cleanup-memory")!;
    expect(memory.querySelector("svg.cleanup-memory-ico")).toBeTruthy();
  });

  it("a 12-hour machine reads its own convention on the sweep page", async () => {
    const user = userEvent.setup();
    apiMock.tweakStates.mockResolvedValue(tweakStates());
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.clockHour12.mockResolvedValue(true);
    apiMock.getSettings.mockResolvedValue(settings());
    apiMock.cleanupHistory.mockResolvedValue(
      cleanupHistory({
        last_freed_bytes: 10485760,
        last_at: "2026-09-20T14:30:00",
        last_30d_bytes: 20971520,
      }),
    );
    render(
      React.createElement(ToolsView, {
        active: true,
        toolOpenId: null,
        onToolOpened: vi.fn(),
        onCleaningChange: vi.fn(),
      showUnsupported: false,
      onShowUnsupported: vi.fn(),
      }),
    );
    await user.click(screen.getByText(en.toolCleanup));
    // first visit: the standing header names the section and the card
    // explains it once below (short scope line above, full guidance
    // in the card, never the same sentence twice)
    const head = document.querySelector(".page-head");
    expect(head?.textContent).toContain(en.toolCleanup);
    expect(head?.textContent).toContain(en.toolCleanupDesc);
    await screen.findByText(en.introCleanupTitle);
    // same shapes, converted pixels (the date stays locale-free)
    await screen.findByText(
      `${en.cleanupLast(10, "2026-09-20 2:30 PM")} · ${en.cleanup30d(20)}`,
    );
  });

  it("Back stays pinned while a sweep scan is in flight, then returns", async () => {
    const user = userEvent.setup();
    let resolveScan!: (v: ReturnType<typeof cleanupScan>) => void;
    apiMock.storageScan.mockReturnValue(
      new Promise<ReturnType<typeof cleanupScan>>((r) => {
        resolveScan = r;
      }),
    );
    await openSweep(user);
    await user.click(screen.getByText(en.cleanupScan));
    await waitFor(() => {
      expect(apiMock.storageScan).toHaveBeenCalledOnce();
    });
    const back = screen.getByRole("button", { name: en.toolsBack });
    expect(back).toBeDisabled();
    // the disabled control cannot leave the page mid-scan
    await user.click(back);
    expect(screen.getByText(en.cleanupScan)).toBeTruthy();
    await act(async () => {
      resolveScan(cleanupScan());
    });
    await waitFor(() => {
      expect(back).toBeEnabled();
    });
    await user.click(back);
    // back on the landing: the cards are shown again
    await screen.findByText(en.toolGamingTweaks);
    expect(screen.queryByText(en.cleanupScan)).toBeNull();
  });
});
