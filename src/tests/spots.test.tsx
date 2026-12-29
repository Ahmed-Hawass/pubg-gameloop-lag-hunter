// tests/spots.test.tsx - the Tools spot illustrations are inline SVG that
// keep their SMIL motion by default and drop it live under reduced motion.

import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { Spot, useReducedMotion, type SpotName } from "../components/spots/Spot";

const SPOTS: SpotName[] = ["gaming", "storage", "clean-temp", "page-file"];

describe("Spot illustrations", () => {
  it("render every piece as an inline decorative SVG with motion", () => {
    for (const name of SPOTS) {
      const { container, unmount } = render(<Spot name={name} />);
      const svg = container.querySelector("svg.tool-spot");
      expect(svg).toBeTruthy();
      expect(svg).toHaveAttribute("viewBox", "0 0 1024 1024");
      expect(svg).toHaveAttribute("aria-hidden", "true");
      expect(container.querySelectorAll("animate, animateTransform").length).toBeGreaterThan(0);
      unmount();
    }
  });

  it("drops the SMIL motion when the OS asks for reduced motion, live", () => {
    const original = window.matchMedia;
    let matches = true;
    let listener: (() => void) | null = null;
    window.matchMedia = ((query: string) => ({
      get matches() {
        return query.includes("prefers-reduced-motion") ? matches : false;
      },
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: (_type: string, cb: () => void) => {
        listener = cb;
      },
      removeEventListener: () => {},
      dispatchEvent: () => false,
    })) as unknown as typeof window.matchMedia;
    try {
      render(<Spot name="gaming" />);
      expect(document.querySelector("animate")).toBeNull();
      expect(document.querySelector("animateTransform")).toBeNull();
      // turning the setting off resumes the ambient loop without a remount
      matches = false;
      act(() => listener?.());
      expect(document.querySelectorAll("animate").length).toBeGreaterThan(0);
    } finally {
      window.matchMedia = original;
    }
  });
});

describe("reduced motion hook", () => {
  it("reads the initial preference and stays false when matchMedia is missing", () => {
    const original = window.matchMedia;
    window.matchMedia = undefined as unknown as typeof window.matchMedia;
    try {
      function Probe() {
        return <span>{String(useReducedMotion())}</span>;
      }
      const { container } = render(<Probe />);
      expect(container.textContent).toBe("false");
    } finally {
      window.matchMedia = original;
    }
  });
});

// keep vi imported for the hoisted mock environment consistency
void vi;
