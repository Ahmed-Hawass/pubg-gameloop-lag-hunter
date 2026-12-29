// tests/accent.test.ts - the Windows accent read becomes Fluent accent
// tokens: strict hex normalization and a legible white/black on-accent ink.
// Also pins the token-level green accent and the full-window backdrop chain
// (including the transparent title bar).

import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  accentInk,
  accentTokens,
  normalizeAccentHex,
  normalizeAccentSetting,
  relativeLuminance,
} from "../accent";

describe("system accent tokens", () => {
  it("accepts only #rrggbb and lowercases it", () => {
    expect(normalizeAccentHex("#681081")).toBe("#681081");
    expect(normalizeAccentHex(" #0078D4 ")).toBe("#0078d4");
    expect(normalizeAccentHex("#abc")).toBeNull();
    expect(normalizeAccentHex("0078d4")).toBeNull();
    expect(normalizeAccentHex(null)).toBeNull();
    expect(normalizeAccentHex("")).toBeNull();
  });

  it("picks white ink on a dark accent and black ink on a light one", () => {
    // the default Windows blue and the tested purple both hold white well
    expect(accentInk("#0078d4")).toBe("#ffffff");
    expect(accentInk("#681081")).toBe("#ffffff");
    // a pale yellow accent needs dark ink to stay readable
    expect(accentInk("#fff200")).toBe("#000000");
    expect(accentInk("#c8c800")).toBe("#000000");
  });

  it("orders luminance along the WCAG scale", () => {
    expect(relativeLuminance("#000000")).toBe(0);
    expect(relativeLuminance("#ffffff")).toBeCloseTo(1, 6);
    expect(relativeLuminance("#0078d4")).toBeGreaterThan(relativeLuminance("#681081"));
  });

  it("returns null token set for an unreadable accent", () => {
    expect(accentTokens(null)).toBeNull();
    expect(accentTokens("nonsense")).toBeNull();
    expect(accentTokens("#0078d4")).toEqual({
      accent: "#0078d4",
      onAccent: "#ffffff",
      hover: "#006abb",
      pressed: "#005ea5",
    });
  });

  it("steps hover and pressed away from the ink side so labels stay readable", () => {
    const contrast = (a: string, b: string) => {
      const la = relativeLuminance(a);
      const lb = relativeLuminance(b);
      return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
    };
    const blue = accentTokens("#0078d4")!;
    expect(blue.onAccent).toBe("#ffffff");
    // dark accent with white ink: hover/pressed darken toward black
    expect(blue.hover).toBe("#006abb");
    expect(blue.pressed).toBe("#005ea5");
    expect(contrast(blue.onAccent, blue.hover)).toBeGreaterThan(
      contrast(blue.onAccent, blue.accent),
    );
    expect(contrast(blue.onAccent, blue.pressed)).toBeGreaterThan(
      contrast(blue.onAccent, blue.hover),
    );
    // pale accent with black ink: hover/pressed lift toward white
    const yellow = accentTokens("#fff200")!;
    expect(yellow.onAccent).toBe("#000000");
    expect(yellow.hover).toBe("#fff41f");
    expect(yellow.pressed).toBe("#fff538");
    expect(contrast(yellow.onAccent, yellow.hover)).toBeGreaterThan(
      contrast(yellow.onAccent, yellow.accent),
    );
  });

  it("normalizes the stored accent choice to green (default) or system", () => {
    expect(normalizeAccentSetting("green")).toBe("green");
    expect(normalizeAccentSetting("system")).toBe("system");
    expect(normalizeAccentSetting("purple")).toBe("green");
    expect(normalizeAccentSetting(undefined)).toBe("green");
    expect(normalizeAccentSetting(null)).toBe("green");
  });
});

describe("accent and backdrop tokens", () => {
  const read = (file: string) =>
    readFileSync(path.resolve(process.cwd(), "src/styles", file), "utf8");
  const tokens = read("tokens.css");
  const base = read("base.css");
  const shell = read("shell.css");

  it("defaults to the theme-aware green pair and maps system to the Windows fallback", () => {
    expect(tokens).toMatch(/:root\s*\{[^}]*--accent: var\(--brand-green\);/);
    expect(tokens).toMatch(/:root\s*\{[^}]*--on-accent: var\(--brand-green-ink\);/);
    expect(tokens).toContain(":root[data-accent=\"system\"] {");
    expect(tokens).toContain("--accent: #0078d4;");
    expect(tokens).toContain("--on-accent: #ffffff;");
    expect(tokens).toContain("--brand-green: #6ccb5f;");
    expect(tokens).toContain("--brand-green: #107c10;");
    // dark green carries black ink so hover lightens; light green carries
    // white ink so hover darkens; the fallback blue carries white ink too
    expect(tokens).toMatch(
      /:root\s*\{[^}]*--accent-hover: color-mix\(in srgb, var\(--accent\) 88%, #ffffff\);/,
    );
    expect(tokens).toMatch(
      /:root\s*\{[^}]*--accent-pressed: color-mix\(in srgb, var\(--accent\) 78%, #ffffff\);/,
    );
    expect(tokens).toContain("--accent-hover: color-mix(in srgb, var(--accent) 88%, #000000);");
    expect(tokens).toContain("--accent-pressed: color-mix(in srgb, var(--accent) 78%, #000000);");
    expect(tokens.match(/--accent-hover: color-mix\(in srgb, var\(--accent\) 88%, #000000\);/g)).toHaveLength(2);
  });

  it("lets the OS backdrop reach the shell without an extra tint layer", () => {
    expect(base).toMatch(
      /html\[data-backdrop="on"\],\s*html\[data-backdrop="on"\] body\s*\{\s*background: transparent;/,
    );
    expect(tokens).toMatch(
      /html\[data-backdrop="on"\]\s*\{\s*--shell-surface: transparent;/,
    );
    expect(tokens).not.toContain("--mica-fill");
    expect(shell).toMatch(/\.shell\s*\{[^}]*background: var\(--shell-surface\);/);
    expect(shell).toMatch(/\.titlebar\s*\{[^}]*background: transparent;/);
  });

  it("reserves semantic success/danger while progress and healthy card icons follow accent", () => {
    const pages = read("pages.css");
    const reports = read("reports.css");
    const components = read("components.css");
    const welcome = read("welcome.css");
    // normal disk usage is progress (accent); critical full stays danger
    expect(pages).toMatch(/\.disk-meter-fill\s*\{[^}]*background: var\(--primary\);/);
    expect(pages).toMatch(/\.disk-meter-fill\.crit\s*\{\s*background: var\(--fill-danger\);/);
    // healthy card icons follow the chosen accent instead of a fixed green
    expect(pages).toMatch(
      /\.check-row\.verdict-ok \.icon-tile,\s*\.switch-row\.verdict-ok \.icon-tile\s*\{\s*background: var\(--primary-dim\);\s*color: var\(--primary\);/,
    );
    // completed/success states keep semantic success
    expect(pages).toMatch(
      /\.cleanup-done\s*\{[^}]*background: var\(--bg-success\);[^}]*color: var\(--fill-success\);/,
    );
    expect(reports).toMatch(/\.sl-icon-ok\s*\{\s*color: var\(--fill-success\);\s*\}/);
    expect(components).toMatch(/\.um-success\s*\{[^}]*color: var\(--fill-success\);/);
    // update version title is neutral; progress and link actions stay accent
    expect(components).toMatch(/\.um-version\s*\{[^}]*color: var\(--text-1\);/);
    expect(components).toMatch(/\.um-notes-link\s*\{[^}]*color: var\(--primary\);/);
    expect(components).toMatch(/\.progress-fill\s*\{[^}]*background: var\(--primary\);/);
    // welcome cost icons are informational (neutral); slide dots are progress (accent)
    expect(welcome).toMatch(/\.welcome-cost-tile svg\s*\{[^}]*color: var\(--text-3\);/);
    expect(welcome).toMatch(/\.welcome-dots \.dot\.on\s*\{\s*background: var\(--primary\);/);
    // row actions: end-task is soft danger with readable state ink,
    // enabling a startup item is soft warning
    expect(pages).toMatch(
      /\.proc-end\s*\{[^}]*background: var\(--danger-dim\);[^}]*color: var\(--text-danger\);/,
    );
    expect(pages).toMatch(
      /\.proc-end:hover:not\(:disabled\)\s*\{[^}]*color: var\(--text-danger\);/,
    );
    expect(pages).toMatch(
      /\.startup-act\s*\{\s*background: color-mix\(in srgb, var\(--fill-warning\) 14%, transparent\);\s*color: var\(--text-warning\);/,
    );
    // running moments pill keeps warning ink on the warning fill
    const views = read("views.css");
    expect(views).toMatch(
      /\.run-moments\s*\{[^}]*background: var\(--warn-dim\);[^}]*color: var\(--text-warning\);/,
    );
    expect(views).toMatch(
      /\.run-moments::before\s*\{[^}]*background: var\(--fill-warning\);/,
    );
    // delete-all hover ink is the readable state red
    expect(reports).toContain("color: var(--text-danger);");
    // filled danger takes the theme-aware on-danger ink, ring included
    expect(components).toMatch(
      /\.btn-danger-filled\s*\{[^}]*background: var\(--fill-danger\);[^}]*color: var\(--on-danger\);/,
    );
    expect(components).toMatch(
      /\.btn-danger-filled:focus-visible\s*\{[^}]*box-shadow: inset 0 0 0 2px var\(--on-danger\);/,
    );
  });
});
