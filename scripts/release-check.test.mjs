// release-check.test.mjs - pins the local release gate: every version
// source must match package.json and notes.json must stay inside the
// updater contract.
import { describe, expect, it } from "vitest";
import { validateRelease } from "./release-check.mjs";

function validInputs(overrides = {}) {
  return {
    packageJson: JSON.stringify({ version: "1.2.3" }),
    tauriConf: JSON.stringify({
      version: "1.2.3",
      mainBinaryName: "pubg-gameloop-lag-hunter-1.2.3",
    }),
    cargoToml: '[package]\nname = "x"\nversion = "1.2.3"\n\n[dependencies]\nfoo = "9"\n',
    changelogMd: "# Changelog\n\n## [Unreleased]\n\n## [1.2.3] - 2026-01-01\n",
    notesJson: JSON.stringify({ version: "1.2.3", en: ["one"], ar: ["واحد"] }),
    ...overrides,
  };
}

describe("release-check", () => {
  it("passes when every version source and notes.json agree", () => {
    expect(validateRelease(validInputs())).toEqual([]);
  });

  it("tolerates a leading v in notes.json the way the updater does", () => {
    const notesJson = JSON.stringify({ version: "v1.2.3", en: ["one"], ar: ["واحد"] });
    expect(validateRelease(validInputs({ notesJson }))).toEqual([]);
  });

  it("reads only the [package] version from Cargo.toml", () => {
    const cargoToml = '[package]\nname = "x"\nversion = "1.2.3"\n\n[dependencies]\nfoo = "9"\n';
    expect(validateRelease(validInputs({ cargoToml }))).toEqual([]);
    const wrong = '[package]\nname = "x"\nversion = "9.9.9"\n';
    expect(validateRelease(validInputs({ cargoToml: wrong }))).toContainEqual(
      expect.stringContaining("Cargo.toml"),
    );
  });

  it("fails on a tauri version or binary name mismatch", () => {
    const version = JSON.stringify({ version: "1.2.4", mainBinaryName: "pubg-gameloop-lag-hunter-1.2.4" });
    expect(validateRelease(validInputs({ tauriConf: version })).join("\n")).toContain(
      "tauri.conf.json",
    );
    const binary = JSON.stringify({ version: "1.2.3", mainBinaryName: "lag-hunter" });
    expect(validateRelease(validInputs({ tauriConf: binary })).join("\n")).toContain(
      "mainBinaryName",
    );
  });

  it("ignores Unreleased but checks the latest released changelog heading", () => {
    const stale = "# Changelog\n\n## [Unreleased]\n\n## [1.2.2] - 2026-01-01\n";
    expect(validateRelease(validInputs({ changelogMd: stale })).join("\n")).toContain(
      "CHANGELOG.md",
    );
  });

  it("fails when notes.json version, bullet count, or length breaks the contract", () => {
    const wrongVersion = JSON.stringify({ version: "1.2.2", en: ["one"], ar: ["واحد"] });
    expect(validateRelease(validInputs({ notesJson: wrongVersion })).join("\n")).toContain(
      "does not match package.json",
    );
    const tooMany = JSON.stringify({
      version: "1.2.3",
      en: ["a", "b", "c", "d", "e"],
      ar: ["a", "b", "c", "d", "e"],
    });
    expect(validateRelease(validInputs({ notesJson: tooMany })).join("\n")).toContain(
      "1 to 4 bullets",
    );
    const tooLong = JSON.stringify({ version: "1.2.3", en: ["x".repeat(141)], ar: ["واحد"] });
    expect(validateRelease(validInputs({ notesJson: tooLong })).join("\n")).toContain(
      "exceeds 140",
    );
  });

  it("reports malformed JSON and missing files instead of throwing", () => {
    const errors = validateRelease(validInputs({ packageJson: "{broken", notesJson: null }));
    expect(errors.join("\n")).toContain("package.json: invalid JSON");
    expect(errors.join("\n")).toContain("notes.json: missing or unreadable");
  });
});
