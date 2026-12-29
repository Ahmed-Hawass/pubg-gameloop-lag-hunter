// tests/appAdvice.test.tsx - the once-ever advice contracts: the
// pre-scan tip fires on the first real session start, the stay-in-game
// tip only on a visible-to-background transition (never on the starting
// state), and finishing welcome persists onboarding and raises the
// first-run advice.

import { describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import React from "react";
import { en } from "../locales/en";
import App from "../App";
import type { StatusPayload, UiState, UpdateInfo } from "../bridge";
import { settings, systemInfo } from "./fixtures";
import { INTRO_CARDS_EVENT } from "../useIntroCard";

const apiMock = vi.hoisted(() => ({
  getState: vi.fn(),
  getSettings: vi.fn(),
  gameLoopInstallationStatus: vi.fn(),
  psAvailable: vi.fn(),
  getVersion: vi.fn(),
  watchGameloop: vi.fn(),
  checkUpdate: vi.fn(),
  updateAlreadyAnnounced: vi.fn(),
  announceUpdate: vi.fn(),
  systemInfo: vi.fn(),
  topProcesses: vi.fn(),
  endProcesses: vi.fn(),
  processIcons: vi.fn(),
  systemChecks: vi.fn(),
  sessionEntries: vi.fn(),
  setAutoStop: vi.fn(),
  systemAccentColor: vi.fn(),
  setWindowBackdrop: vi.fn(),
  setTheme: vi.fn(),
  setAccent: vi.fn(),
  setLanguage: vi.fn(),
  finishOnboarding: vi.fn(),
  finishGameAdvice: vi.fn(),
  finishBackgroundAdvice: vi.fn(),
  logFrontendError: vi.fn(),
  clockHour12: vi.fn(),
  dismissIntroCard: vi.fn(),
  setUiZoom: vi.fn(),
  startupEntries: vi.fn().mockResolvedValue([]),
  setStartupEnabled: vi.fn(),
}));

const setWebviewZoomMock = vi.hoisted(() => vi.fn());

// native zoom applies through the WebView (always resolves in tests)
setWebviewZoomMock.mockResolvedValue(undefined);

let enginePush!: (ev: { payload: StatusPayload }) => void;

vi.mock("../bridge", () => ({
  api: apiMock,
  setWebviewZoom: setWebviewZoomMock,
  quitApp: vi.fn().mockResolvedValue(undefined),
  hideWindow: vi.fn().mockResolvedValue(undefined),
  revealWindow: vi.fn().mockResolvedValue(undefined),
  setTrayActive: vi.fn().mockResolvedValue(undefined),
  logFrontendInfo: vi.fn().mockResolvedValue(undefined),
  logFrontendError: vi.fn().mockResolvedValue(undefined),
  onEngineState: vi.fn((cb: (ev: { payload: StatusPayload }) => void) => {
    enginePush = cb;
    return Promise.resolve(() => {});
  }),
  isWindowMaximized: vi.fn().mockResolvedValue(false),
  minimizeWindow: vi.fn(),
  toggleMaximizeWindow: vi.fn(),
  onWindowResized: vi.fn().mockResolvedValue(() => {}),
  syncSnapOverlay: vi.fn().mockResolvedValue(undefined),
  onSnapOverlay: vi.fn().mockResolvedValue(() => {}),
  syncTrayLabels: vi.fn().mockResolvedValue(undefined),
  setTrayTooltip: vi.fn().mockResolvedValue(undefined),
  onTrayQuickScan: vi.fn().mockResolvedValue(() => {}),
  onTrayExit: vi.fn().mockResolvedValue(() => {}),
  isWindowVisible: vi.fn().mockResolvedValue(true),
  showMainWindow: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("../i18n", () => ({
  useLang: () => ({ t: en, lang: "en", setting: "en", setLanguage: vi.fn() }),
  LanguageProvider: ({ children }: { children: React.ReactNode }) =>
    React.createElement(React.Fragment, null, children),
}));

// 24-hour default file-wide (mounted views read the OS convention;
// 12-hour cases live in the view-level suites, never in App tests)
apiMock.clockHour12.mockResolvedValue(false);
apiMock.systemAccentColor.mockResolvedValue(null);
apiMock.setWindowBackdrop.mockResolvedValue(false);
// intro cards read the dismissal list on mount (always-mounted views)
apiMock.getSettings.mockResolvedValue(settings());

const idleUi: UiState = {
  v: 1,
  session: null,
  started_at: null,
  time: "00:00",
  game_running: false,
  game_visible: null,
  overall: "ok",
  lag_count: 0,
  issue_kinds: 0,
  bars: { cpu: 0, ram: 0, gpu: null, disk: 0 },
  history: { cpu: [], ram: [], gpu: [], disk: [] },
  spikes: [],
  elapsed_sec: 0,
  auto_stop_sec: null,
  feed: [],
  diagnoses: [],
  samples_count: 0,
  emulator: null,
};

function boot(options: {
  advice?: "game" | "background" | "done";
  onboarding?: boolean;
  dismissedCards?: string[];
  installCheck?: Promise<"installed" | "not_installed" | "unknown">;
  update?: UpdateInfo;
  announceAsk?: Promise<boolean>;
}) {
  const { advice = "done", onboarding = true, dismissedCards = [], installCheck, update, announceAsk } = options;
  apiMock.getState.mockResolvedValue({ status: "idle", ui: null });
  apiMock.gameLoopInstallationStatus.mockClear();
  if (installCheck) apiMock.gameLoopInstallationStatus.mockReturnValue(installCheck);
  else apiMock.gameLoopInstallationStatus.mockResolvedValue("installed");
  apiMock.getSettings.mockResolvedValue(
    settings({
      onboarding_done: onboarding,
      game_advice_done: advice !== "game",
      background_advice_done: advice !== "background",
      dismissed_cards: dismissedCards,
    }),
  );
  apiMock.psAvailable.mockResolvedValue(true);
  apiMock.getVersion.mockResolvedValue("1.6.0");
  apiMock.watchGameloop.mockResolvedValue(undefined);
  apiMock.checkUpdate.mockResolvedValue(update ?? null);
  if (announceAsk) apiMock.updateAlreadyAnnounced.mockReturnValue(announceAsk);
  else apiMock.updateAlreadyAnnounced.mockResolvedValue(false);
  apiMock.announceUpdate.mockResolvedValue(undefined);
  apiMock.systemInfo.mockResolvedValue(systemInfo());
  apiMock.topProcesses.mockResolvedValue({ processes: [] });
  apiMock.systemChecks.mockResolvedValue({
    power: "ok",
    pagefile: "ok",
    charger: "ok",
    vt: "ok",
    dvr: "ok",
  });
  apiMock.sessionEntries.mockResolvedValue([]);
  apiMock.finishGameAdvice.mockResolvedValue(undefined);
  apiMock.finishBackgroundAdvice.mockResolvedValue(undefined);
  apiMock.finishOnboarding.mockResolvedValue(undefined);
  apiMock.dismissIntroCard.mockResolvedValue(undefined);
  render(React.createElement(App));
}

const running = (ui: Partial<UiState>): StatusPayload => ({
  status: "running",
  ui: { ...idleUi, ...ui },
});

describe("App one-shot advice", () => {
  it("shows the GameLoop notice only after a negative install check", async () => {
    let resolveInstall!: (installation: "installed" | "not_installed" | "unknown") => void;
    const installCheck = new Promise<"installed" | "not_installed" | "unknown">((resolve) => {
      resolveInstall = resolve;
    });
    boot({ installCheck });
    await screen.findByText(en.scanIdleStart);
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();

    await act(async () => {
      resolveInstall("not_installed");
    });
    await screen.findByText(en.introGameLoopMissingTitle);
    expect(apiMock.gameLoopInstallationStatus).toHaveBeenCalledOnce();
  });

  it("does not claim GameLoop is absent when the install check is inconclusive", async () => {
    boot({ installCheck: Promise.resolve("unknown") });
    await screen.findByText(en.scanIdleStart);
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
  });

  it("keeps the notice hidden when GameLoop is installed", async () => {
    boot({});
    await screen.findByText(en.scanIdleStart);
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
  });

  it("keeps the notice hidden when it was dismissed earlier", async () => {
    boot({ dismissedCards: ["gameloop-not-installed"] });
    await screen.findByText(en.scanIdleStart);
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
  });

  it("persists dismissal and shows the notice again after intro cards are reset", async () => {
    const user = userEvent.setup();
    boot({ installCheck: Promise.resolve("not_installed") });
    await screen.findByText(en.introGameLoopMissingTitle);

    await user.click(screen.getByRole("button", { name: en.dialog.dismiss }));
    await waitFor(() => {
      expect(apiMock.dismissIntroCard).toHaveBeenCalledWith("gameloop-not-installed");
    });
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();

    act(() => {
      window.dispatchEvent(new Event(INTRO_CARDS_EVENT));
    });
    await screen.findByText(en.introGameLoopMissingTitle);
  });

  it("pre-scan tip fires on the first real start and persists at show", async () => {
    boot({ advice: "game" });
    await screen.findByText(en.scanIdleStart);
    // act() flushes the effect deterministically (a bare push raced the
    // React scheduler and the advice could be missed under load)
    act(() => {
      enginePush({ payload: running({ session: "s-1" }) });
    });
    await screen.findByText(en.dialog.gameAdviceTitle);
    // persisted at SHOW, not at close: already recorded while open
    expect(apiMock.finishGameAdvice).toHaveBeenCalledOnce();
  });

  it("stay-in-game tip needs a visible-to-background transition", async () => {
    boot({ advice: "background" });
    await screen.findByText(en.scanIdleStart);
    // starting minimized is expected, not nag-worthy: no dialog.
    // The pushes are wrapped in act(): it flushes the effects
    // deterministically, while a setTimeout(0) flush races the React
    // scheduler and failed under load (the transition was then missed
    // and the advice never fired).
    act(() => {
      enginePush({ payload: running({ session: "s-1", game_visible: false }) });
    });
    expect(screen.queryByText(en.dialog.backgroundAdviceTitle)).toBeNull();
    // the transition fires it once and persists it (pushes land on
    // separate ticks in production, so flush effects between them here)
    act(() => {
      enginePush({ payload: running({ session: "s-1", game_visible: true }) });
    });
    act(() => {
      enginePush({ payload: running({ session: "s-1", game_visible: false }) });
    });
    await screen.findByText(en.dialog.backgroundAdviceTitle);
    expect(apiMock.finishBackgroundAdvice).toHaveBeenCalledOnce();
  });

  it("finishing welcome persists onboarding and raises first-run advice", async () => {
    const user = userEvent.setup();
    boot({ onboarding: false });
    await screen.findByText(en.welcomeTitle);
    // two slides: finds, then how-it-works carrying Begin
    await user.click(screen.getByText(en.welcomeNextBtn));
    await screen.findByText(en.welcomeHowTitle);
    await user.click(screen.getByText(en.welcomeBegin));
    await waitFor(() => {
      expect(apiMock.finishOnboarding).toHaveBeenCalledOnce();
    });
    await screen.findByText(en.dialog.firstRunAdvice);
  });

  it("a stale dismissal rollback never resurrects the card or raises an error", async () => {
    const user = userEvent.setup();
    boot({ installCheck: Promise.resolve("not_installed") });
    let rejectFirst!: (e: unknown) => void;
    let resolveSecond!: () => void;
    apiMock.dismissIntroCard
      .mockReturnValueOnce(
        new Promise<void>((_, reject) => {
          rejectFirst = reject;
        }),
      )
      .mockReturnValueOnce(
        new Promise<void>((resolve) => {
          resolveSecond = resolve;
        }),
      );
    await screen.findByText(en.introGameLoopMissingTitle);
    const warning = document.querySelector(".game-loop-warning")!;
    await user.click(within(warning as HTMLElement).getByRole("button", { name: en.dialog.dismiss }));
    await waitFor(() => {
      expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
    });
    // a reset re-shows the card while the first dismissal is still pending
    act(() => {
      window.dispatchEvent(new Event(INTRO_CARDS_EVENT));
    });
    await screen.findByText(en.introGameLoopMissingTitle);
    const warning2 = document.querySelector(".game-loop-warning")!;
    await user.click(within(warning2 as HTMLElement).getByRole("button", { name: en.dialog.dismiss }));
    await act(async () => {
      resolveSecond();
    });
    await waitFor(() => {
      expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
    });
    // the older request now fails: it must not undo the newer dismissal
    await act(async () => {
      rejectFirst("DISMISS_STALE");
    });
    expect(screen.queryByText(en.introGameLoopMissingTitle)).toBeNull();
    expect(screen.queryByText(en.dialog.somethingWrong)).toBeNull();
  });

  it("the update modal is announced once per version, even after a manual re-check", async () => {
    const user = userEvent.setup();
    const info: UpdateInfo = {
      version: "9.9.9",
      notes_en: ["faster"],
      notes_ar: ["faster"],
      notes_url: "https://example.test/changelog",
      asset_url: "https://example.test/app.exe",
      asset_name: "app-9.9.9.exe",
      sums_url: "https://example.test/sums",
    };
    boot({ update: info });
    await screen.findByText(en.updateAvailableTitle);
    await waitFor(() => {
      expect(apiMock.announceUpdate).toHaveBeenCalledWith("9.9.9");
    });
    expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledWith("9.9.9");
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByText(en.updateAvailableTitle)).toBeNull();
    });
    // a manual About check returns a fresh object with the same version
    apiMock.checkUpdate.mockImplementation(() => Promise.resolve({ ...info }));
    await user.click(screen.getByRole("button", { name: new RegExp(en.about) }));
    await user.click(screen.getByRole("button", { name: en.aboutCheckUpdate }));
    await waitFor(() => {
      expect(apiMock.checkUpdate).toHaveBeenCalledTimes(2);
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledOnce();
    expect(apiMock.announceUpdate).toHaveBeenCalledOnce();
  });

  it("a manual check while the announcement ask is in flight does not ask twice", async () => {
    const user = userEvent.setup();
    const info: UpdateInfo = {
      version: "9.9.9",
      notes_en: ["faster"],
      notes_ar: ["faster"],
      notes_url: "https://example.test/changelog",
      asset_url: "https://example.test/app.exe",
      asset_name: "app-9.9.9.exe",
      sums_url: "https://example.test/sums",
    };
    let resolveAsk!: (announced: boolean) => void;
    const ask = new Promise<boolean>((r) => {
      resolveAsk = r;
    });
    boot({ update: info, announceAsk: ask });
    await waitFor(() => {
      expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledOnce();
    });
    apiMock.checkUpdate.mockImplementation(() => Promise.resolve({ ...info }));
    await user.click(screen.getByRole("button", { name: new RegExp(en.about) }));
    await user.click(screen.getByRole("button", { name: en.aboutCheckUpdate }));
    await waitFor(() => {
      expect(apiMock.checkUpdate).toHaveBeenCalledTimes(2);
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledOnce();
    await act(async () => {
      resolveAsk(false);
    });
    await screen.findByText(en.updateAvailableTitle);
    expect(apiMock.announceUpdate).toHaveBeenCalledOnce();
  });

  it("an older in-flight announcement answer never opens the previous version", async () => {
    const user = userEvent.setup();
    const infoA: UpdateInfo = {
      version: "9.9.9",
      notes_en: ["faster"],
      notes_ar: ["faster"],
      notes_url: "https://example.test/changelog",
      asset_url: "https://example.test/app.exe",
      asset_name: "app-9.9.9.exe",
      sums_url: "https://example.test/sums",
    };
    const infoB: UpdateInfo = { ...infoA, version: "9.9.10", asset_name: "app-9.9.10.exe" };
    let resolveA!: (announced: boolean) => void;
    let resolveB!: (announced: boolean) => void;
    const askA = new Promise<boolean>((r) => {
      resolveA = r;
    });
    const askB = new Promise<boolean>((r) => {
      resolveB = r;
    });
    boot({ update: infoA, announceAsk: askA });
    await waitFor(() => {
      expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledWith("9.9.9");
    });
    // a manual check finds a newer release while the first ask is pending
    apiMock.updateAlreadyAnnounced.mockReturnValueOnce(askB);
    apiMock.checkUpdate.mockResolvedValueOnce(infoB);
    await user.click(screen.getByRole("button", { name: new RegExp(en.about) }));
    await user.click(screen.getByRole("button", { name: en.aboutCheckUpdate }));
    await waitFor(() => {
      expect(apiMock.updateAlreadyAnnounced).toHaveBeenCalledWith("9.9.10");
    });
    // the old version's answer arrives first: it must not announce A
    await act(async () => {
      resolveA(false);
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(apiMock.announceUpdate).not.toHaveBeenCalled();
    // the modal on screen still belongs to the newer manual result
    expect(screen.getByText("v9.9.10")).toBeTruthy();
    // the current version's answer then opens/keeps B and announces B once
    await act(async () => {
      resolveB(false);
    });
    await screen.findByText("v9.9.10");
    expect(apiMock.announceUpdate).toHaveBeenCalledWith("9.9.10");
    expect(apiMock.announceUpdate).toHaveBeenCalledOnce();
  });
});
