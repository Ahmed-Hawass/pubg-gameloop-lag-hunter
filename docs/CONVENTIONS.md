# Engineering Conventions

These are the standing rules for changing the project. They describe how the
code stays diagnosable, honest, and safe to modify as it grows.

## Architecture

- **One brain, one face.** Decisions live in the Rust engine under
  `src-tauri/src/engine`. The UI displays state and sends commands. If logic
  appears in a component, move it to the engine.
- `src/bridge.ts` is the only frontend file that talks to Tauri: commands,
  events, window chrome, and dialogs all go through it.
- The Rust and TypeScript wire shapes are pinned by `src-tauri/contract.json`:
  the Rust test proves the snapshot matches what the serializers emit, and
  `src/tests/contract.test.ts` proves `bridge.ts` matches the snapshot. When a
  wire field, enum value, event, or command changes, run `npm run contract`
  and update `bridge.ts` in the same change.
- The backend sends machine keys, never human sentences. Every user-facing
  string lives in `src/locales/en.ts` and `src/locales/ar.ts` in 1:1 parity,
  written in the same edit.
- Slow commands are `async` and move blocking work to `spawn_blocking`. A
  synchronous Tauri command runs on the IPC dispatcher and can freeze the
  window.
- A setting changes only from an explicit user action through a whitelisted
  command: scoped writes, validated values, verified by re-read, and logged.
  Monitoring and diagnosis paths never write.

## UI and localization

- RTL uses logical CSS properties (`inline-start`, `inset-...`). Physical
  `left` and `right` are bugs.
- Keyboard focus has one home: the focus block in `src/styles/components.css`.
  Tag focusables with `.focus-ring` or `.focus-ring-inset`; do not add another
  `:focus-visible` rule.
- One modal surface, no toasts anywhere.
- Key names carry area plus purpose (`introSystemBody`, `tweakDvrHint`). To
  change copy, change the value. To change meaning, delete the key in both
  locales and add a new one after checking its consumers.
- Dynamic text interpolates inside the key function, never by concatenation
  in components. Counts and plurals live in MSA-safe functions. Units (MB,
  GB, MHz, %, min) stay Latin in both languages and are rounded at the key
  site.
- Tests compose expectations from locale keys, never hardcoded copy. A pure
  reword must stay green.
- Contract comments above keys are guardrails. Review them like code before
  deleting or changing them.
- Arabic is Modern Standard, never dialect. An Arabic line never carries a
  foreign word glued into it. Latin is allowed only where the product says it
  (GameLoop, GitHub, dmon, registry key names, percentages, GB / MHz), never
  as a substitute for a word Arabic owns.
- Player-facing Arabic in release notes and site cards is written for meaning
  in plain Modern Standard Arabic, not word for word from English. English
  and Arabic carry the same facts and order.

## Bounded resources

Anything that samples, caches, stores, or reads has a cap. Sessions cap at
1 hour, the RAM window at 300 ticks, logs rotate at 7 days, process lists
truncate at 15, and file reads and downloads use explicit byte limits. New
caches and persisted stores need their own bound.

## Testing

- Every user-facing behavior ships with its test in the same change:
  - Pure logic: `src/tests/*.test.ts`.
  - Component behavior: `src/tests/*.test.tsx` with a mocked `bridge`
    following `fixtures.ts` and the existing component test patterns.
  - Rust: `#[cfg(test)]` inside the owning module or its test file.
- Critical contracts (silent UAC refusal, one modal surface, deep links,
  once-ever advice) get a test named after the contract.
- Coverage thresholds in `vite.config.ts` fail the suite on any drop. Grow
  them; never lower them to make a pass.
- Deliberately manual and never claimed as covered: real UAC prompts, the
  real backend, live GameLoop, and visual appearance. List the manual
  checklist in the change description instead of claiming coverage.
- Stopping line: pure display branches carry no tests; everything behavioral
  does.

## Logging and diagnostics

If it matters for diagnosing a user machine, it gets a log line: boot
timings, panics, IPC durations, sampler spawn results, session lifecycle
events, and privileged action outcomes. The log is a flight recorder with a
7-day rotation.

## Documentation and icons

- Never use an em dash (U+2014) in any Markdown file. Use a comma, colon, or
  parentheses instead.
- Artwork refreshes in one script:
  `powershell -File scripts/icons.ps1 -Master <1024 PNG> -TrayIdle <32 PNG> -TrayBusy <32 PNG>`.
  Never hand-edit files under `src-tauri/icons/` or `src/assets/`.
- See `docs/RELEASE.md` for version bumps, release notes, and publishing.

## Verification

Run `npm run verify` before every push. It runs lint, tests, build, version
and notes check, Rust tests, clippy, rustfmt, npm audit, and cargo audit when
`cargo-audit` is installed. `npm run release-check` can be run alone to check
the version sources and `notes.json`.
