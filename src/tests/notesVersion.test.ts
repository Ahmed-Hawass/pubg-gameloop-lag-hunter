// notes.json ships as a release asset and feeds the in-app update window.
// The engine falls back silently (site link only) when the version does
// not match the running app, so a drifted bump would ship unnoticed.
// This test pins the release contract before it ships.
import { describe, it, expect } from "vitest";
import pkg from "../../package.json";
import notes from "../../notes.json";

describe("notes.json release contract", () => {
  it("version matches package.json (leading v tolerated, as the updater)", () => {
    const bare = notes.version.replace(/^v/i, "");
    expect(bare).toBe(pkg.version);
  });

  it("English and Arabic carry the same number of bullets", () => {
    expect(notes.en.length).toBe(notes.ar.length);
    expect(notes.en.length).toBeGreaterThan(0);
    expect(notes.en.length).toBeLessThanOrEqual(4);
  });

  it("no bullet exceeds the 140 the engine shows (aim 90)", () => {
    for (const line of [...notes.en, ...notes.ar]) {
      expect(line.length).toBeLessThanOrEqual(140);
    }
  });

  it("bullets carry no links or markdown", () => {
    for (const line of [...notes.en, ...notes.ar]) {
      expect(line).not.toMatch(/https?:\/\//);
      expect(line).not.toMatch(/[*_[\]]/);
    }
  });
});
