// tests/toolsPagefile.test.tsx - the page file editor contract: a failed
// read shows an inline honest error (never a guessed editor), the strip
// names the committed sizes in manual mode (silent on automatic), and a
// custom request passes through validate (warning pauses on a confirm)
// before the write, which ends in a one-time reboot offer.

import { describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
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

vi.mock("../bridge", () => ({
  api: apiMock,
  notifyFeatureStateChanged: vi.fn(),
}));

vi.mock("../i18n", () => ({
  useLang: () => ({ t: en, lang: "en", setting: "en", setLanguage: vi.fn() }),
}));

async function openPagefile(user: ReturnType<typeof userEvent.setup>, dismissed: string[] = ["pagefile"]) {
  apiMock.tweakStates.mockResolvedValue(tweakStates());
  apiMock.cleanupHistory.mockResolvedValue(cleanupHistory());
  apiMock.getSettings.mockResolvedValue(settings({ dismissed_cards: dismissed }));
  apiMock.clockHour12.mockResolvedValue(false);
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
  await user.click(screen.getByText(en.tweakPfTitle));
}

describe("ToolsView page file editor", () => {
  it("a failed read shows an inline error, never a guessed editor", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockRejectedValue("PF_READ_FAILED");
    await openPagefile(user);
    await screen.findByText(en.errors.PF_READ_FAILED);
    // no drive rows, no apply button: nothing guessed
    expect(screen.queryByText(en.tweakPfApply)).toBeNull();
  });

  it("a structured read failure maps its code and hides technical detail", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockRejectedValue({
      code: "PF_READ_FAILED",
      detail: "registry read failed at RegistryOpen",
    });
    await openPagefile(user);
    await screen.findByText(en.errors.PF_READ_FAILED);
    expect(screen.queryByText(/RegistryOpen/)).toBeNull();
    expect(screen.queryByText(en.tweakPfApply)).toBeNull();
  });

  it("a structured write failure shows the translated copy", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.validatePagefileSettings.mockResolvedValue(null);
    apiMock.applyPagefileSettings.mockRejectedValue({
      code: "PF_WRITE_FAILED",
      detail: "elevated write exited 5",
    });
    await openPagefile(user);
    const box = await screen.findByRole("checkbox", { name: en.tweakPfAutoLabel });
    await user.click(box);
    await user.click(screen.getByRole("button", { name: en.tweakPfApply }));
    await screen.findByText(en.errors.PF_WRITE_FAILED);
    expect(screen.queryByText(/exited 5/)).toBeNull();
  });

  it("drives are one tab stop and arrow to the next drive", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(
      pagefileSettings({
        drives: [
          { drive: "C:", free_mb: 50000, mode: "system", min_mb: null, max_mb: null },
          { drive: "D:", free_mb: 120000, mode: "system", min_mb: null, max_mb: null },
        ],
      }),
    );
    await openPagefile(user);
    await user.click(await screen.findByText(en.tweakPfTitle));
    await screen.findByText(en.tweakPfAutoLabel);
    const drives = await screen.findByRole("radiogroup", { name: en.tweakPfDrivesLabel });
    const c = within(drives).getByRole("radio", { name: /^C:/ });
    const d = within(drives).getByRole("radio", { name: /^D:/ });
    expect(c.tabIndex).toBe(0);
    expect(d.tabIndex).toBe(-1);
    c.focus();
    await user.keyboard("{ArrowRight}");
    expect(d).toHaveAttribute("aria-checked", "true");
    expect(d).toHaveFocus();
  });

  it("custom sizes warn, confirm, write, then offer one reboot", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.validatePagefileSettings.mockResolvedValue("small");
    apiMock.applyPagefileSettings.mockResolvedValue({
      id: "pagefile-settings",
      previous: null,
      value: 1,
      verified: true,
    });
    await openPagefile(user);
    // expand the editor from its summary row (async read lands first)
    await user.click(await screen.findByText(en.tweakPfTitle));
    await screen.findByText(en.tweakPfAutoLabel);
    // switch the C: drive to custom sizes
    await user.click(screen.getByText(en.tweakPfModeCustom));
    const min = screen.getByLabelText(en.tweakPfMinLabel);
    const max = screen.getByLabelText(en.tweakPfMaxLabel);
    await user.clear(min);
    await user.type(min, "2048");
    await user.clear(max);
    await user.type(max, "4096");
    // the request changed: Apply arms, validate pauses on the warning
    await user.click(screen.getByText(en.tweakPfApply));
    await waitFor(() => {
      expect(apiMock.validatePagefileSettings).toHaveBeenCalledWith(
        false,
        "C:",
        "custom",
        "2048",
        "4096",
      );
    });
    await screen.findByText(en.tweakPfWarnSmallTitle);
    // confirming writes once, then offers exactly one reboot
    await user.click(
      within(screen.getByText(en.tweakPfWarnSmallTitle).closest(".dialog-box")!).getByText(
        en.tweakPfApply,
      ),
    );
    await waitFor(() => {
      expect(apiMock.applyPagefileSettings).toHaveBeenCalledOnce();
    });
    await screen.findByText(en.rebootTitle);
    await user.click(screen.getByText(en.rebootLater));
    expect(screen.queryByText(en.rebootTitle)).toBeNull();
    expect(apiMock.scheduleReboot).not.toHaveBeenCalled();
  });

  it("shows no status strip: drives and modes render without a committed-sizes line", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(
      pagefileSettings({
        automatic: false,
        drives: [{ drive: "C:", free_mb: 50000, mode: "custom", min_mb: 16384, max_mb: 49152 }],
      }),
    );
    await openPagefile(user);
    await screen.findByText(en.tweakPfTitle);
    // the strip is gone (its warnings live in the intro body now): no
    // committed-sizes line, no RAM line, the drive still lists
    expect(document.querySelector(".pf-status-strip")).toBeNull();
    expect(screen.getByText("C:")).toBeTruthy();
    expect(screen.getByText(en.tweakPfModeCustom)).toBeTruthy();
  });

  it("checking automatic enables Apply outside the dimmed block", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.dismissIntroCard.mockResolvedValue(undefined);
    apiMock.validatePagefileSettings.mockResolvedValue(null);
    apiMock.applyPagefileSettings.mockResolvedValue({
      id: "pagefile-settings",
      previous: null,
      value: 1,
      verified: true,
    });
    await openPagefile(user, []);
    // manual live state: the box starts unchecked
    const box = screen.getByRole("checkbox", { name: en.tweakPfAutoLabel });
    expect(box).not.toBeChecked();
    await user.click(box);
    expect(box).toBeChecked();
    // the manual block dims, but Apply rides below it (never dimmed):
    // enabled the moment anything differs from live
    const apply = screen.getByRole("button", { name: en.tweakPfApply });
    expect(apply).toBeEnabled();
    expect(apply.closest(".pf-manual")).toBeNull();
    // the write goes through with the flag on and ends in the
    // one-time reboot offer (automatic needs no confirm)
    await user.click(apply);
    await waitFor(() => {
      expect(apiMock.validatePagefileSettings).toHaveBeenCalledWith(true, "C:", "system", "", "");
    });
    await waitFor(() => {
      expect(apiMock.applyPagefileSettings).toHaveBeenCalled();
    });
    await screen.findByText(en.rebootTitle);
  });

  it("standing header stays while the intro card is dismissed", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.dismissIntroCard.mockResolvedValue(undefined);
    await openPagefile(user, []);
    // first visit: the header names the section and the card explains
    // it once below (short scope line above, full guidance in the card,
    // never the same sentence twice)
    const head = document.querySelector(".page-head");
    expect(head?.textContent).toContain(en.tweakPfTitle);
    expect(head?.textContent).toContain(en.toolPagefileDesc);
    await screen.findByText(en.introPagefileTitle);
    await user.click(screen.getByRole("button", { name: en.dialog.dismiss }));
    await waitFor(() => {
      expect(apiMock.dismissIntroCard).toHaveBeenCalledWith("pagefile");
    });
    // the card leaves, the standing header stays
    expect(document.querySelector(".intro-card")).toBeNull();
    expect(document.querySelector(".page-head")?.textContent).toContain(en.tweakPfTitle);
  });

  it("landing badge agrees with the editor verdict", async () => {
    const user = userEvent.setup();
    apiMock.tweakStates.mockResolvedValue(tweakStates());
    // C: system-managed reads healthy: the card says Good…
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    apiMock.cleanupHistory.mockResolvedValue(cleanupHistory());
    apiMock.getSettings.mockResolvedValue(settings({ dismissed_cards: ["pagefile"] }));
    apiMock.clockHour12.mockResolvedValue(false);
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
    await screen.findByText(en.checkOkBadge);
    // …and the editor behind it paints the same ok state (the page
    // opens straight onto the editor, no summary row in between)
    await user.click(screen.getByText(en.tweakPfTitle));
    await user.click(await screen.findByText(en.tweakPfTitle));
    await screen.findByText(en.tweakPfAutoLabel);
    // all-off reads warn on both faces (one shared rule, never drifted)
    apiMock.pagefileSettings.mockResolvedValue(
      pagefileSettings({
        automatic: false,
        drives: [{ drive: "C:", free_mb: 50000, mode: "off", min_mb: null, max_mb: null }],
      }),
    );
    apiMock.cleanupHistory.mockResolvedValue(cleanupHistory());
    apiMock.getSettings.mockResolvedValue(settings({ dismissed_cards: ["pagefile"] }));
    apiMock.clockHour12.mockResolvedValue(false);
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
    // tree one sits on the details page: the second landing card is
    // the pagefile face to read (same shared rule, never drifted)
    const card2 = screen.getAllByText(en.tweakPfTitle)[1].closest(".tool-card")!;
    await waitFor(() => {
      expect(card2.querySelector(".tool-badge.warn")).toBeTruthy();
    });
  });

  it("a failed background refresh keeps the user's unsaved edits", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    await openPagefile(user);
    await screen.findByText(en.tweakPfAutoLabel);
    const callsAtLoad = apiMock.pagefileSettings.mock.calls.length;
    await user.click(screen.getByText(en.tweakPfModeCustom));
    const min = screen.getByLabelText(en.tweakPfMinLabel);
    await user.clear(min);
    await user.type(min, "2048");
    expect(min).toHaveValue("2048");
    // a window focus triggers a background re-read; its failure must keep
    // the working copies instead of replacing them with an error panel
    apiMock.pagefileSettings.mockRejectedValueOnce("PF_REFRESH_BROKEN");
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => {
      expect(apiMock.pagefileSettings).toHaveBeenCalledTimes(callsAtLoad + 1);
    });
    await act(async () => {});
    expect(screen.getByLabelText(en.tweakPfMinLabel)).toHaveValue("2048");
    expect(screen.getByText(en.tweakPfModeCustom)).toHaveAttribute("aria-checked", "true");
    expect(screen.queryByText(en.dialog.somethingWrong)).toBeNull();
    expect(screen.queryByText(en.dialog.unknownErrorBody("PF_REFRESH_BROKEN"))).toBeNull();
  });

  it("a same-tick double click on Apply validates once and writes once", async () => {
    const user = userEvent.setup();
    apiMock.pagefileSettings.mockResolvedValue(pagefileSettings());
    let resolveValidate!: (v: string | null) => void;
    apiMock.validatePagefileSettings.mockReturnValue(
      new Promise<string | null>((r) => {
        resolveValidate = r;
      }),
    );
    let resolveApply!: (v: unknown) => void;
    apiMock.applyPagefileSettings.mockReturnValue(
      new Promise<unknown>((r) => {
        resolveApply = r;
      }),
    );
    await openPagefile(user);
    await screen.findByText(en.tweakPfAutoLabel);
    await user.click(screen.getByText(en.tweakPfModeCustom));
    const min = screen.getByLabelText(en.tweakPfMinLabel);
    await user.clear(min);
    await user.type(min, "2048");
    const apply = screen.getByRole("button", { name: en.tweakPfApply });
    expect(apply).toBeEnabled();
    // two native clicks inside one act: React has not re-rendered yet, so
    // only the synchronous write gate can refuse the second validation
    act(() => {
      apply.click();
      apply.click();
    });
    expect(apiMock.validatePagefileSettings).toHaveBeenCalledOnce();
    await waitFor(() => {
      expect(apply).toBeDisabled();
    });
    await act(async () => {
      resolveValidate(null);
    });
    await waitFor(() => {
      expect(apiMock.applyPagefileSettings).toHaveBeenCalledOnce();
    });
    await act(async () => {
      resolveApply({ id: "pagefile-settings", previous: null, value: 1, verified: true });
    });
    await screen.findByText(en.rebootTitle);
    expect(apiMock.applyPagefileSettings).toHaveBeenCalledOnce();
  });
});
