// tests/toolsTweaksHealth.test.tsx - the gaming rows follow the health
// pattern: one-glance banner derived from the rendered rows, off-rows
// featured once above the remaining options, row copy is the name alone
// with the definition behind the (?) button.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import React from "react";
import { en } from "../locales/en";
import { ToolsView } from "../views/ToolsView";
import { cleanupHistory, pagefileSettings, settings, tweakStates } from "./fixtures";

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

// page intros read settings on mount: default to a fresh machine (every
// card shows) unless a test overrides the dismissed list below
apiMock.getSettings.mockResolvedValue(settings());
apiMock.dismissIntroCard.mockResolvedValue(undefined);

vi.mock("../bridge", () => ({
  api: apiMock,
  notifyFeatureStateChanged: vi.fn(),
}));

vi.mock("../i18n", () => ({
  useLang: () => ({ t: en, lang: "en", setting: "en", setLanguage: vi.fn() }),
}));

/** every rendered row on: power/gpu/fso hidden stays hidden, the rest on */
const allOn = tweakStates({
  game_dvr_enabled: false,
  game_mode: true,
  mouse_accel_off: true,
  windowed_game_opt: true,
  power_high_perf: "on",
});

async function openGamingWith(states: ReturnType<typeof tweakStates>) {
  const user = userEvent.setup();
  apiMock.tweakStates.mockResolvedValue(states);
  apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
  apiMock.cleanupHistory.mockResolvedValue(cleanupHistory());
  apiMock.clockHour12.mockResolvedValue(false);
  render(
    React.createElement(ToolsView, {
      active: true,
      toolOpenId: null,
      onToolOpened: vi.fn(),
      showUnsupported: false,
      onShowUnsupported: vi.fn(),
    }),
  );
  await user.click(screen.getByText(en.toolGamingTweaks));
  // an off DVR renders once (featured): wait for it
  await screen.findByText(en.tweakDvrTitle);
  return { user };
}

describe("ToolsView gaming summary", () => {
  it("all on shows the good banner and no attention section", async () => {
    await openGamingWith(allOn);
    expect(screen.getByText(en.tweakBannerGood)).toBeTruthy();
    expect(screen.getByText(en.tweakBannerGoodSub)).toBeTruthy();
    expect(screen.getByText(en.tweakOtherTweaks)).toBeTruthy();
    expect(screen.queryByText(en.checkWarnBadge)).toBeNull();
  });

  it("an off row shows a counted banner and appears featured once", async () => {
    await openGamingWith({ ...allOn, game_dvr_enabled: true });
    expect(screen.getByText(en.tweakBannerNeeds(1))).toBeTruthy();
    expect(screen.getByText(en.tweakBannerNeedsSub)).toBeTruthy();
    // featured section holds the off row once; the archive holds the rest
    const warn = screen.getByRole("heading", { name: en.checkWarnBadge }).closest("section")!;
    const other = screen.getByRole("heading", { name: en.tweakOtherTweaks }).closest("section")!;
    expect(screen.getAllByText(en.tweakDvrTitle)).toHaveLength(1);
    expect(warn.textContent).toContain(en.tweakDvrTitle);
    expect(other.textContent).not.toContain(en.tweakDvrTitle);
    expect(screen.getAllByText(en.tweakGameModeTitle)).toHaveLength(1);
    expect(other.textContent).toContain(en.tweakGameModeTitle);
  });

  it("the definition lives behind the (?) button, not on the row", async () => {
    const { user } = await openGamingWith(allOn);
    // the verified effect timing rides the card now (was fused in the hint)
    const row = screen.getByText(en.tweakDvrTitle);
    expect(
      row.closest(".switch-row")!.querySelector(".switch-state"),
    ).toHaveTextContent(en.tweakEffectNow);
    // rows without a verified timing show no line rather than a guess
    const gmRow = screen.getByText(en.tweakGameModeTitle);
    expect(
      gmRow.closest(".switch-row")!.querySelector(".switch-state"),
    ).toBeNull();
    const hintBtn = row
      .closest(".switch-row")!
      .querySelector("button.switch-hint")!;
    await user.click(hintBtn);
    // the dialog carries the definition with no duplicated timing line
    expect(screen.getByText(en.tweakDvrHint)).toBeTruthy();
  });

  it("the landing badge agrees with the details banner", async () => {
    const user = userEvent.setup();
    apiMock.tweakStates.mockResolvedValue({ ...allOn, game_dvr_enabled: true });
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.cleanupHistory.mockResolvedValue(cleanupHistory());
    apiMock.clockHour12.mockResolvedValue(false);
    render(
      React.createElement(ToolsView, {
        active: true,
        toolOpenId: null,
        onToolOpened: vi.fn(),
        showUnsupported: false,
        onShowUnsupported: vi.fn(),
      }),
    );
    // 4 of 5 rendered rows on (power/gpu/fso hidden in the fixture)
    expect(await screen.findByText(en.toolBadgeOptimized(4, 5))).toBeTruthy();
    await user.click(screen.getByText(en.toolGamingTweaks));
    // the same single off-row drives the banner count inside
    expect(await screen.findByText(en.tweakBannerNeeds(1))).toBeTruthy();
  });
});
