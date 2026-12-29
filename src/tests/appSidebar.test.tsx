// tests/appSidebar.test.tsx - the fixed rail contract: tabs report clicks
// back, the active tab announces itself, and there is no collapse control.

import { describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import React from "react";
import { Cpu } from "lucide-react";
import { en } from "../locales/en";
import { AppSidebar } from "../components/AppSidebar";

const tabs = [
  { id: "monitor" as const, icon: <Cpu size={17} />, label: en.monitor },
  { id: "tools" as const, icon: <Cpu size={17} />, label: en.tools },
];

function open(over: Partial<React.ComponentProps<typeof AppSidebar>> = {}) {
  const onSelect = vi.fn();
  const onAbout = vi.fn();
  render(
    React.createElement(AppSidebar, {
      t: en,
      tabs,
      view: "monitor",
      updateInfo: null,
      onSelect,
      onAbout,
      ...over,
    }),
  );
  return { onSelect, onAbout };
}

describe("AppSidebar", () => {
  it("reports tab clicks and marks the active tab current", async () => {
    const user = userEvent.setup();
    const { onSelect } = open();
    await user.click(screen.getByText(en.tools));
    expect(onSelect).toHaveBeenCalledWith("tools");
    expect(screen.getByText(en.monitor).closest("button")!.getAttribute("aria-current")).toBe(
      "page",
    );
  });

  it("opens About and marks it current", async () => {
    const user = userEvent.setup();
    const { onAbout } = open();
    await user.click(screen.getByText(en.about));
    expect(onAbout).toHaveBeenCalledOnce();
    cleanup();
    open({ view: "about" });
    expect(screen.getByText(en.about).closest("button")!.getAttribute("aria-current")).toBe(
      "page",
    );
  });

  it("always shows labels and never renders a collapse control", () => {
    open();
    expect(screen.getByText(en.monitor)).toBeTruthy();
    expect(screen.getByText(en.tools)).toBeTruthy();
    expect(screen.getByText(en.about)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /collapse|expand/i })).toBeNull();
    expect(document.querySelector(".sb-collapse, .sb-spacer, .is-collapsed")).toBeNull();
  });

  it("shows the update dot everywhere except About itself", () => {
    const info = {
      version: "9.9.9",
      notes_en: [],
      notes_ar: [],
      notes_url: "",
      asset_url: "",
      asset_name: "",
      sums_url: "",
    };
    open({ updateInfo: info });
    expect(document.querySelector(".sb-dot")).toBeTruthy();
    cleanup();
    open({ updateInfo: info, view: "about" });
    expect(document.querySelector(".sb-dot")).toBeNull();
  });
});
