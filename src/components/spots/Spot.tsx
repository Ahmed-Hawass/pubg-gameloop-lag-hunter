// Spot.tsx - expressive card illustrations as inline SVG. The geometry and
// SMIL animations match the exported spot files; colors come from the
// .spot-* classes (pages.css) reading the live accent tokens, so the art
// follows dark/light and the chosen accent without swapping files, and
// reduced-motion users get the same scene frozen. Lucide/Feather notices
// live in THIRD_PARTY.md.

import { useEffect, useState, type ReactNode } from "react";
import { draw as drawGaming } from "./gaming";
import { draw as drawStorage } from "./storage";
import { draw as drawCleanTemp } from "./clean-temp";
import { draw as drawPageFile } from "./page-file";

export type SpotName = "gaming" | "storage" | "clean-temp" | "page-file";

const DRAW: Record<SpotName, (motion: boolean) => ReactNode> = {
  gaming: drawGaming,
  storage: drawStorage,
  "clean-temp": drawCleanTemp,
  "page-file": drawPageFile,
};

/** Tracks the OS reduced-motion preference live, so an inline spot drops
    or resumes its SMIL animations when the setting changes. */
export function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return false;
    }
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  });
  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduced(mq.matches);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, []);
  return reduced;
}

export function Spot({ name, className = "tool-spot" }: { name: SpotName; className?: string }) {
  const motion = !useReducedMotion();
  return (
    <svg
      className={className}
      viewBox="0 0 1024 1024"
      aria-hidden="true"
      focusable="false"
    >
      {DRAW[name](motion)}
    </svg>
  );
}
