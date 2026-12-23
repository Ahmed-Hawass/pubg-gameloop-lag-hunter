// tests/toolsPoll.test.tsx - the Tools backstop contract: an external
// change while a details page sits open (GameLoop update, another tool,
// policy) surfaces within a minute via a cheap re-read, skipped
// mid-flip, off-tab, and while the document is hidden.
//
// Timing style follows welcome.test.tsx: fake timers plus sync act
// flushes, never waitFor (which deadlocks under fake timers and hung
// this whole file once).
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { en } from "../locales/en";
import { GamingSection } from "../views/tools/GamingSection";
import { StorageSection } from "../views/tools/StorageSection";
import { settings, tweakStates } from "./fixtures";

const apiMock = vi.hoisted(() => ({
  tweakStates: vi.fn(),
  setTweak: vi.fn(),
  // the bridge contract is a promise for every command: the mock must
  // honor it, or a `.catch()` on the result throws
  openWindowsPanel: vi.fn(() => Promise.resolve()),
  getSettings: vi.fn(),
  dismissIntroCard: vi.fn(),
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

function setVisibility(v: string) {
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    get: () => v,
  });
}

afterEach(() => {
  vi.useRealTimers();
  setVisibility("visible");
});

function gamingCalls() {
  return apiMock.tweakStates.mock.calls.length;
}

describe("Tools backstop poll", () => {
  it("gaming re-reads within a minute while visible", async () => {
    vi.useFakeTimers();
    try {
      setVisibility("visible");
      apiMock.tweakStates.mockResolvedValue(tweakStates());
      render(
        <GamingSection
          active
          linkTarget={null}
          onLinkDone={vi.fn()}
          showHint={vi.fn()}
          failNotice={vi.fn()}
          showUnsupported={false}
          onShowUnsupported={vi.fn()}
        />,
      );
      await act(async () => {});
      expect(gamingCalls()).toBe(1);
      await act(async () => {
        vi.advanceTimersByTime(60000);
      });
      await act(async () => {});
      expect(gamingCalls()).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("gaming skips the tick while hidden", async () => {
    vi.useFakeTimers();
    try {
      setVisibility("visible");
      apiMock.tweakStates.mockResolvedValue(tweakStates());
      render(
        <GamingSection
          active
          linkTarget={null}
          onLinkDone={vi.fn()}
          showHint={vi.fn()}
          failNotice={vi.fn()}
          showUnsupported={false}
          onShowUnsupported={vi.fn()}
        />,
      );
      await act(async () => {});
      expect(gamingCalls()).toBe(1);
      setVisibility("hidden");
      await act(async () => {
        vi.advanceTimersByTime(120000);
      });
      await act(async () => {});
      expect(gamingCalls()).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("storage re-reads within a minute while visible", async () => {
    vi.useFakeTimers();
    try {
      setVisibility("visible");
      apiMock.tweakStates.mockResolvedValue(tweakStates());
      render(
        <StorageSection active showHint={vi.fn()} failNotice={vi.fn()} />,
      );
      await act(async () => {});
      expect(gamingCalls()).toBe(1);
      await act(async () => {
        vi.advanceTimersByTime(60000);
      });
      await act(async () => {});
      expect(gamingCalls()).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a failed first read shows an honest Retry that lands the live rows", async () => {
    const user = userEvent.setup();
    apiMock.tweakStates
      .mockRejectedValueOnce("T_READ_FAILED")
      .mockResolvedValueOnce(tweakStates({ storage_sense: true }));
    render(<StorageSection active showHint={vi.fn()} failNotice={vi.fn()} />);
    await screen.findByText(en.dialog.unknownErrorBody("T_READ_FAILED"));
    await user.click(screen.getByText(en.refresh));
    await screen.findByText(en.tweakSsTitle);
    expect(apiMock.tweakStates).toHaveBeenCalledTimes(2);
    expect(screen.queryByText(en.refresh)).toBeNull();
  });

  it("a failed background refresh keeps the rows already on screen", async () => {
    apiMock.tweakStates.mockResolvedValueOnce(tweakStates({ storage_sense: true }));
    render(<StorageSection active showHint={vi.fn()} failNotice={vi.fn()} />);
    await screen.findByText(en.tweakSsTitle);
    apiMock.tweakStates.mockRejectedValueOnce("T_REFRESH_FAILED");
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await act(async () => {});
    expect(apiMock.tweakStates).toHaveBeenCalledTimes(2);
    expect(screen.getByText(en.tweakSsTitle)).toBeTruthy();
    expect(screen.queryByText(en.refresh)).toBeNull();
    expect(screen.queryByText(en.dialog.unknownErrorBody("T_REFRESH_FAILED"))).toBeNull();
  });
});
