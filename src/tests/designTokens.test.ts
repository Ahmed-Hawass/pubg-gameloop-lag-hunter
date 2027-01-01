// tests/designTokens.test.ts - design-system contracts for the dynamic
// spots, the update dots, the boot splash, the modal scrim, cleanup
// category hues, and tokenized radii.

import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { relativeLuminance } from "../accent";

const read = (rel: string) => readFileSync(path.resolve(process.cwd(), rel), "utf8");

const tokens = read("src/styles/tokens.css");
const base = read("src/styles/base.css");
const shell = read("src/styles/shell.css");
const components = read("src/styles/components.css");
const pages = read("src/styles/pages.css");
const pagefile = read("src/views/tools/PagefileEditor.tsx");
const welcome = read("src/styles/welcome.css");
const indexHtml = read("index.html");
const sweep = read("src/views/tools/SweepSection.tsx");

describe("soft-fill surface contract", () => {
  it("renders cards and inset lists without outer outlines or card shadows", () => {
    expect(components).toMatch(
      /\.card\s*\{[^}]*background: var\(--elev-1\);[^}]*border: none;/,
    );
    expect(components).toMatch(
      /\.card-sm\s*\{[^}]*background: var\(--elev-1\);[^}]*border: none;/,
    );
    expect(components).toMatch(
      /\.inset-list\s*\{[^}]*background: var\(--bg-2\);[^}]*border: none;/,
    );
  });
});

describe("page-file control surfaces", () => {
  it("uses a soft selected-drive fill and preserves input focus rings", () => {
    expect(pages).toMatch(
      /\.pf-drive\.is-selected\s*\{[^}]*background: var\(--primary-dim\);[^}]*border-color: transparent;/,
    );
    expect(pages).not.toMatch(
      /\.pf-drive\.is-selected\s*\{[^}]*box-shadow:/,
    );
    expect(pages).toMatch(
      /\.pf-field input\s*\{[^}]*border: 1px solid var\(--border\);/,
    );
    expect(pagefile.match(/className="focus-ring"/g)).toHaveLength(2);
  });
});

describe("dynamic spot tokens", () => {
  it("derive the artwork palette from the live accent and keep one yellow highlight", () => {
    expect(tokens).toContain("--spot-primary: var(--accent);");
    expect(tokens).toContain(
      "--spot-stage: color-mix(in srgb, var(--accent) 16%, var(--bg));",
    );
    expect(tokens).toContain(
      "--spot-body: color-mix(in srgb, var(--accent) 56%, var(--bg));",
    );
    expect(tokens).toContain(
      "--spot-body: color-mix(in srgb, var(--accent) 62%, var(--bg));",
    );
    expect(tokens).toContain("--spot-accent: #f5c518;");
    expect(pages).toMatch(/\.spot-stage\s*\{\s*fill: var\(--spot-stage\);\s*stroke: none;/);
    expect(pages).toMatch(/\.spot-stage-line\s*\{\s*fill: none;\s*stroke: var\(--spot-stage\);/);
    expect(pages).toMatch(/\.spot-body\s*\{\s*fill: var\(--spot-body\);\s*stroke: none;/);
    expect(pages).toMatch(/\.spot-body-line\s*\{\s*fill: none;\s*stroke: var\(--spot-body\);/);
    expect(pages).toMatch(/\.spot-primary\s*\{\s*fill: var\(--spot-primary\);\s*stroke: none;/);
    expect(pages).toMatch(/\.spot-accent\s*\{\s*fill: var\(--spot-accent\);\s*stroke: none;/);
  });

  it("keeps the spot modules free of hardcoded colors", () => {
    const dir = path.resolve(process.cwd(), "src/components/spots");
    for (const file of readdirSync(dir)) {
      const src = readFileSync(path.join(dir, file), "utf8");
      expect(src, file).not.toMatch(/#[0-9a-f]{3,8}\b/i);
    }
  });
});

describe("update dot and shell surface", () => {
  it("rings the sidebar dot with the shell surface and matches the About dot", () => {
    expect(shell).toMatch(
      /\.sb-dot\s*\{[^}]*background: var\(--fill-warning\);[^}]*border: 2px solid var\(--shell-surface\);/,
    );
    expect(shell).toMatch(
      /\.sb-item\.is-active \.sb-dot\s*\{\s*border-color: var\(--shell-surface\);/,
    );
    expect(shell).not.toContain("--bg-1");
    expect(tokens).not.toContain("--bg-1:");
    expect(pages).toMatch(/\.about-dot\s*\{[^}]*background: var\(--fill-warning\);/);
  });
});

describe("boot splash", () => {
  it("uses the primary green in both splash themes and settles under reduced motion", () => {
    expect(indexHtml).toContain("background: #6ccb5f;");
    expect(indexHtml).toContain(
      'html[data-splash="light"] .boot-fill { background: #107c10; }',
    );
    expect(indexHtml).not.toContain("#0078d4");
    expect(indexHtml).toMatch(
      /@media \(prefers-reduced-motion: reduce\)\s*\{\s*\.boot-icon,\s*\.boot-fill\s*\{\s*animation: none;\s*\}\s*\}/,
    );
  });
});

describe("modal scrim and cleanup categories", () => {
  it("paints the dialog scrim from one token and honors reduced motion", () => {
    expect(tokens).toContain("--scrim: rgba(0, 0, 0, 0.42);");
    expect(tokens).toContain("--scrim: rgba(0, 0, 0, 0.3);");
    expect(components).toMatch(
      /\.dialog-overlay\s*\{[^}]*background: var\(--scrim\);/,
    );
    expect(components).not.toContain("rgba(0, 0, 0, 0.42)");
    expect(components).not.toContain("rgba(0, 0, 0, 0.3)");
    expect(base).toMatch(
      /@media \(prefers-reduced-motion: reduce\)\s*\{[^}]*\.dialog-overlay,/,
    );
  });

  it("moves cleanup category hues into tokens", () => {
    for (const token of [
      "--cat-user-temp",
      "--cat-system-temp",
      "--cat-muted",
      "--cat-delivery",
      "--cat-thumb",
      "--cat-reports",
      "--cat-dumps",
      "--cat-download",
      "--cat-logs",
    ]) {
      expect(tokens).toContain(`${token}:`);
    }
    expect(sweep).toContain("var(--cat-user-temp)");
    expect(sweep).toContain("var(--cat-muted)");
    expect(sweep).not.toMatch(/#[0-9a-f]{6}/i);
  });
});

describe("cleanup colors", () => {
  const contrast = (a: string, b: string) => {
    const la = relativeLuminance(a);
    const lb = relativeLuminance(b);
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
  };
  const lightBlock = tokens.slice(
    tokens.indexOf('[data-theme="light"]'),
    tokens.indexOf(':root[data-accent="system"]'),
  );
  const rootBlock = tokens.slice(0, tokens.indexOf('[data-theme="light"]'));
  const colorOf = (block: string, token: string) =>
    block.match(new RegExp(`--${token}:\\s*(#[0-9a-f]{6});`))?.[1] ?? "";
  const catTokens = [
    "cat-user-temp",
    "cat-system-temp",
    "cat-muted",
    "cat-delivery",
    "cat-thumb",
    "cat-reports",
    "cat-dumps",
    "cat-download",
    "cat-logs",
  ];

  it("keeps every category hue at 3:1 or better on both theme surfaces", () => {
    for (const token of catTokens) {
      const dark = colorOf(rootBlock, token);
      const light = colorOf(lightBlock, token);
      expect(dark, `${token} dark`).toMatch(/^#[0-9a-f]{6}$/);
      expect(light, `${token} light`).toMatch(/^#[0-9a-f]{6}$/);
      expect(light, token).not.toBe(dark);
      expect(contrast(dark, "#1b1b1b"), `${token} dark`).toBeGreaterThanOrEqual(3);
      expect(contrast(light, "#eaeaea"), `${token} light`).toBeGreaterThanOrEqual(3);
    }
  });

  it("fills the summary with accent instead of outlining it, and keeps checkbox hover on accent", () => {
    expect(pages).toMatch(
      /\.cleanup-summary\s*\{[^}]*border: none;[^}]*background: color-mix\(in srgb, var\(--accent\) 12%, var\(--elev-1\)\);/,
    );
    expect(pages).toMatch(
      /\.cleanup-check\s*\{[^}]*border: 1\.5px solid var\(--text-3\);/,
    );
    expect(pages).toMatch(
      /\.cleanup-check:hover:not\(:disabled\):not\(:checked\)\s*\{[^}]*border-color: var\(--text-2\);/,
    );
    expect(pages).toMatch(
      /\.cleanup-check:checked:hover:not\(:disabled\)\s*\{[^}]*background: var\(--primary-hover\);[^}]*border-color: var\(--primary-hover\);/,
    );
  });

  it("renders the sweep memory as a filled borderless chip with a quiet clock icon", () => {
    const rule = pages.match(/\.cleanup-memory\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toContain("background: var(--elev-3);");
    expect(rule).toContain("border: none;");
    expect(pages).toMatch(
      /\.cleanup-memory-ico\s*\{[^}]*color: var\(--text-3\);/,
    );
  });
});

describe("cleanup sweep motion", () => {
  it("settles every sweep entrance and payoff animation under reduced motion", () => {
    for (const selector of [
      ".cleanup-summary",
      ".cleanup-row",
      ".cleanup-progress",
      ".cleanup-cleaned",
      ".cleanup-done",
    ]) {
      expect(base).toContain(`${selector},`);
    }
    expect(pages).toMatch(/\.cleanup-summary\s*\{[^}]*animation: rise-in/);
    expect(pages).toMatch(/\.cleanup-row\s*\{[^}]*animation: rise-in/);
    expect(pages).toMatch(/\.cleanup-progress\s*\{[^}]*animation: rise-in/);
    expect(pages).toMatch(/\.cleanup-cleaned\s*\{[^}]*animation: settle-in/);
    expect(pages).toMatch(/\.cleanup-done\s*\{[^}]*animation: cleanup-pop/);
    expect(pages).toContain("@keyframes cleanup-pop");
  });
});

describe("state ink contrast", () => {
  const contrast = (a: string, b: string) => {
    const la = relativeLuminance(a);
    const lb = relativeLuminance(b);
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
  };
  const lightBlock = tokens.slice(
    tokens.indexOf('[data-theme="light"]'),
    tokens.indexOf(':root[data-accent="system"]'),
  );
  const rootBlock = tokens.slice(0, tokens.indexOf('[data-theme="light"]'));
  const colorOf = (block: string, token: string) =>
    block.match(new RegExp(`--${token}:\\s*(#[0-9a-f]{6});`))?.[1] ?? "";

  it("pairs the filled-danger ink with its rest and hover fills at 4.5:1 or better", () => {
    for (const [name, block] of [
      ["dark", rootBlock],
      ["light", lightBlock],
    ] as const) {
      const ink = colorOf(block, "on-danger");
      const fill = colorOf(block, "fill-danger");
      const hover = colorOf(block, "danger-hover");
      expect(ink, `${name} on-danger`).toMatch(/^#[0-9a-f]{6}$/);
      expect(contrast(ink, fill), `${name} rest`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(ink, hover), `${name} hover`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("reads state ink on plain surfaces at 4.5:1 or better in both themes", () => {
    for (const [name, block] of [
      ["dark", rootBlock],
      ["light", lightBlock],
    ] as const) {
      const bg = colorOf(block, "bg");
      const danger = colorOf(block, "text-danger");
      const warning = colorOf(block, "text-warning");
      expect(bg, `${name} bg`).toMatch(/^#[0-9a-f]{6}$/);
      expect(contrast(danger, bg), `${name} text-danger`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(warning, bg), `${name} text-warning`).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("settings layout", () => {
  it("lets the settings page and its card span the shared page container", () => {
    expect(pages).not.toMatch(/\.settings-page\s*\{[^}]*max-width:/);
    expect(pages).not.toMatch(/\.settings-card\s*\{[^}]*max-width:/);
    expect(pages).not.toMatch(/\.lang-segment\s*\{[^}]*max-width:/);
    expect(pages).not.toMatch(/\.settings-group\s*>\s*\.btn\s*\{[^}]*max-width:/);
  });
});

describe("radius tokens", () => {
  it("uses the shared corner scale instead of literal radii on the named controls", () => {
    expect(welcome).toMatch(
      /\.welcome-lang-btn\s*\{[^}]*border-radius: var\(--radius-sm\);/,
    );
    expect(welcome).toMatch(/\.welcome-icon\s*\{\s*border-radius: var\(--radius\);/);
    expect(pages).toMatch(/\.check-open\s*\{[^}]*border-radius: var\(--radius-sm\);/);
  });
});
