// errors.ts - map a backend error to the dialog the user should see.
// Extracted verbatim from App.tsx's toggle() so the decision is testable:
// a known code gets its copy; GAMELOOP_NOT_RUNNING gets the friendly dialog;
// anything else shows the raw message under the generic title.
//
// Commands migrate to structured { code, detail } errors domain by domain;
// legacy raw strings stay supported through normalizeError.

/** structured backend error shape: machine code plus optional technical detail */
interface StructuredError {
  code: string;
  detail?: unknown;
}

function structuredError(raw: unknown): StructuredError | null {
  if (typeof raw !== "object" || raw === null) return null;
  const candidate = raw as { code?: unknown };
  return typeof candidate.code === "string" ? (raw as StructuredError) : null;
}

/**
 * One-line backend error text. Legacy strings pass through unchanged; a
 * structured error becomes "CODE: detail" (or just "CODE" when no detail
 * is present) so known-code lookup and the unknown-error fallback keep
 * showing the technical context.
 */
export function normalizeError(raw: unknown): string {
  const structured = structuredError(raw);
  if (!structured) return typeof raw === "string" ? raw : String(raw);
  const { code, detail } = structured;
  return typeof detail === "string" && detail !== "" ? `${code}: ${detail}` : code;
}

/**
 * True only for an explicit cancellation: the exact legacy sentinel or a
 * structured error whose code is exactly "cancelled". A message that merely
 * contains the word stays a real failure.
 */
export function isCancelled(raw: unknown): boolean {
  if (raw === "cancelled") return true;
  return structuredError(raw)?.code === "cancelled";
}

export interface ErrorDialog {
  /** dialog title */
  title: string;
  /** dialog body */
  body: string;
  /** dialog identity key (single modal surface, never a toast) */
  key: string;
}

/** an informational or failure notice on the single modal surface */
export interface Notice {
  title: string;
  body: string;
}

/**
 * Find the backend's error code inside a raw message.
 *
 * The backend's own error strings ARE the machine keys, so an exact match
 * comes first. After that the key must stand ALONE in the message: a plain
 * substring match would let a message that merely MENTIONS a code pick the
 * wrong advice, and any future key that is a prefix of another would
 * shadow it.
 */
export function findErrorCode(raw: string, errors: Record<string, string>): string | undefined {
  const keys = Object.keys(errors);
  const exact = keys.find((c) => raw === c);
  if (exact) return exact;
  return keys.find((c) => hasWholeToken(raw, c));
}

/** true when `code` appears in `text` as a whole token (not glued to
    another word character) */
function hasWholeToken(text: string, code: string): boolean {
  const isWord = (c: string) => /[A-Za-z0-9_]/.test(c);
  let from = 0;
  for (;;) {
    const at = text.indexOf(code, from);
    if (at < 0) return false;
    const before = at > 0 ? text[at - 1] : "";
    const after = text[at + code.length] ?? "";
    if (!isWord(before) && !isWord(after)) return true;
    from = at + 1;
  }
}

/**
 * Decide which dialog a thrown backend error maps to.
 * `raw` is the error as string; `errors` is the locale's error-code table;
 * `copy` carries the locale's titles (somethingWrong / scanNeedsGame pair
 * plus the unknown-error body: a novel Rust message must never ship raw
 * English into an Arabic dialog - the locale explains, the raw string
 * rides along as a technical line).
 */
export function errorDialog(
  raw: string,
  errors: Record<string, string>,
  copy: {
    somethingWrong: string;
    scanNeedsGame: string;
    scanNeedsGameBody: string;
    unknownErrorBody: (raw: string) => string;
  },
): ErrorDialog {
  const code = findErrorCode(raw, errors);
  if (code === "GAMELOOP_NOT_RUNNING") {
    return { title: copy.scanNeedsGame, body: copy.scanNeedsGameBody, key: code };
  }
  if (code) {
    return { title: copy.somethingWrong, body: errors[code], key: code };
  }
  return {
    title: copy.somethingWrong,
    body: copy.unknownErrorBody(raw),
    key: raw,
  };
}

/** locale slice needed to map a backend error to its dialog body */
export interface ErrorLocale {
  errors: Record<string, string>;
  dialog: {
    somethingWrong: string;
    scanNeedsGame: string;
    scanNeedsGameBody: string;
    unknownErrorBody: (raw: string) => string;
  };
}

/**
 * One-line backend error to dialog body: known codes get their locale copy,
 * novel failures get the localized unknown-error body with the raw message
 * as the technical line. Replaces the repeated raw/errorDialog block in
 * ChecksView, SystemView, ProcessesView, and PagefileEditor.
 */
export function toErrorBody(raw: unknown, t: ErrorLocale): string {
  const msg = normalizeError(raw);
  return errorDialog(msg, t.errors, {
    somethingWrong: t.dialog.somethingWrong,
    scanNeedsGame: t.dialog.scanNeedsGame,
    scanNeedsGameBody: t.dialog.scanNeedsGameBody,
    unknownErrorBody: t.dialog.unknownErrorBody,
  }).body;
}
