// accent.ts - the app's primary green is the default Fluent accent, with the
// optional Windows system accent (DWM AccentColor). Pure logic: the App shell
// writes --accent / --on-accent on <html> for the system accent;
// tokens.css owns the green default on :root and the fallback Windows blue
// under [data-accent="system"]. On-accent ink is chosen by WCAG contrast so
// light accents (yellow, lime) stay legible with dark text.

const HEX = /^#([0-9a-f]{6})$/i;

/** Accept only #rrggbb (matches what the backend formats from ABGR); any
 *  other shape is rejected so a bad read never overwrites the fallback. */
export function normalizeAccentHex(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const match = HEX.exec(raw.trim());
  return match ? `#${match[1].toLowerCase()}` : null;
}

function channel(hex: string, index: number): number {
  return parseInt(hex.slice(1 + index * 2, 3 + index * 2), 16);
}

function linear(channelValue: number): number {
  const s = channelValue / 255;
  return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

/** WCAG relative luminance of a #rrggbb color. */
export function relativeLuminance(hex: string): number {
  const r = linear(channel(hex, 0));
  const g = linear(channel(hex, 1));
  const b = linear(channel(hex, 2));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Windows accent fills carry white ink by convention; switch to black only
 *  when white cannot hold readable contrast (light accent colors). */
export function accentInk(hex: string): "#ffffff" | "#000000" {
  const luminance = relativeLuminance(hex);
  const onWhite = 1.05 / (luminance + 0.05);
  const onBlack = (luminance + 0.05) / 0.05;
  if (onWhite >= 4.5) return "#ffffff";
  return onBlack > onWhite ? "#000000" : "#ffffff";
}

export type AccentSetting = "system" | "green";

/** Stored accent choice: only "system" is recognized, anything else means
 *  the primary green (same rule as Rust normalize_accent). */
export function normalizeAccentSetting(raw: unknown): AccentSetting {
  return raw === "system" ? "system" : "green";
}

export interface AccentTokens {
  accent: string;
  onAccent: string;
  /** hover/pressed steps mix the accent away from its ink side */
  hover: string;
  pressed: string;
}

function mixHex(accent: string, toward: string, accentPercent: number): string {
  const channels = [0, 1, 2].map((i) =>
    Math.round(
      channel(accent, i) * accentPercent +
        channel(toward, i) * (1 - accentPercent),
    ),
  );
  return `#${channels.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
}

export function accentTokens(raw: string | null | undefined): AccentTokens | null {
  const accent = normalizeAccentHex(raw);
  if (!accent) return null;
  const onAccent = accentInk(accent);
  const away = onAccent === "#000000" ? "#ffffff" : "#000000";
  return {
    accent,
    onAccent,
    hover: mixHex(accent, away, 0.88),
    pressed: mixHex(accent, away, 0.78),
  };
}
