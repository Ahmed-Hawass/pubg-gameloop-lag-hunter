# Release Process

Releases are cut by tag on `main`. `npm run release-check` verifies the
version sources and `notes.json` before anything is built or published.

## Version sources

All of these must agree before a tag:

- `package.json` `version`
- `src-tauri/tauri.conf.json` `version`
- `src-tauri/tauri.conf.json` `mainBinaryName`, which must equal
  `pubg-gameloop-lag-hunter-<version>`
- `src-tauri/Cargo.toml` `[package]` `version`
- the latest released `## [x.y.z]` heading in `CHANGELOG.md`
- `notes.json` `version` (a leading `v` is tolerated)

## Changelog rules

- `## [Unreleased]` is a living draft. Rewrite it freely so it always shows
  the latest state. Released headings, dates, and shipped facts stay intact;
  rewrite a released section only to enforce the inclusion rule or correct a
  fact that repo history proves.
- Record only shipped changes a user can notice or rely on: features,
  behavior, UI or copy, performance, compatibility, fixes, removals, and
  settings, file, CLI, or update contracts, plus security hardening of the
  shipped app or update path.
- Omit pure internals: test counts, new tests, CI or workflow edits,
  lint and warning cleanup, internal refactors, dead-code removal, renames
  with no visible effect, dependency bumps with no shipped behavior, docs
  typos, and release mechanics. Those belong in commit bodies.
- Section order in every release is `Added`, `Changed`, `Fixed`, `Removed`.
  Each heading appears once per release; fold later items into the existing
  heading.
- One bullet is one fact on one line. Never wrap a bullet across lines and
  never merge two changes into one bullet.
- No em dash (U+2014) in headings or bullets.
- Write the entry in the same commit as the change. Fixes to unreleased work
  fold into the feature entry instead of adding a standalone `Fixed` line.
- A version heading date is the verified ship date. The release commit date
  and GitHub `publishedAt` must agree with it.

## Release day

1. Bump the version in `package.json`, `src-tauri/tauri.conf.json` (version
   and `mainBinaryName`), and `src-tauri/Cargo.toml` in one commit.
2. Rename `## [Unreleased]` to `## [x.y.z] - YYYY-MM-DD` using the ship date.
3. Update `notes.json` for the release and keep its `version` equal to the
   release version.
4. Run `npm run verify`. It includes `release-check` and all test gates.
5. Build the release exes with `npx tauri build --no-bundle`. Never ship a
   bare `cargo build` output: without the `custom-protocol` feature the CLI
   enables, the binary points at the dev-server URL and the app cannot load.
   Build the CLI companion as the release workflow does:
   `cargo build --release --bin laghunter-cli --manifest-path src-tauri/Cargo.toml`.
6. Generate `src-tauri/target/release/SHA256SUMS.txt` with
   `npm run checksum`.
7. Commit the release tree, create tag `vX.Y.Z` on that commit, and push the
   commit and tag.
8. Publish the GitHub release. The title is `vX.Y.Z: <the biggest things>`.
9. Upload the release assets: the versioned GUI exe, `laghunter-cli.exe`,
   `laghunter.cmd`, `SHA256SUMS.txt`, and `notes.json`.
10. Confirm the release is published, not a draft, and is marked Latest.
    A draft drops out of the in-app update check, which reads published
    releases only. When editing a release, pass `--draft=false` and re-list
    it afterwards.
11. Add the website card in the same session. See Site sync below.

## notes.json

`notes.json` is tracked at the repo root and uploaded as a release asset. It
feeds the in-app update window.

- 2 to 4 bullets per language, one fact each, same facts and order in both
  languages.
- Benefit first, plain words. No engine nouns, implementation names, links,
  Markdown, or em dash.
- Every bullet maps to a player-visible fact in the release notes. Never
  invent.
- Impact times likelihood decides what gets a slot; a tie breaks toward
  what concerns the player's own machine while the game runs.
- Target under 90 characters per bullet. The engine shows at most 4 bullets
  and trims past 140 characters.
- `version` must equal the release version. A mismatch, missing file, or
  empty list makes the update window fall back to the site link alone.

## GitHub release notes

The GitHub release body is the player-facing summary between the website
card and the technical changelog.

- Open with 1 to 2 sentences naming the biggest items in player terms. No
  developer metrics such as commit or file counts, build internals, or
  maintenance details.
- Sections in order, each only when it has a player-facing fact:
  `### What's new`, `### Improvements`, `### Fixes`. Omit an empty heading.
- One bullet is one player outcome, one or two short sentences, with a bold
  lead phrase. Cover the release highlights and major fixes, grouped by
  theme when the release is large. Minor edge cases and internal mechanics
  stay in the technical changelog.
- Target 6 to 12 bullets total, never more than 15, ordered by what the
  player notices first.
- Maintenance, CI, tests, dependency churn, and internal names stay out.
- Fixed footer:

  ```text
  ### Verification
  <the SHA256SUMS.txt line>

  ### Full Changelog
  https://github.com/Ahmed-Hawass/pubg-gameloop-lag-hunter/blob/vX.Y.Z/CHANGELOG.md
  ```

- The changelog link points at the release tag, never `main`.
- Every release ships `SHA256SUMS.txt` and `notes.json` as assets so the
  Verification line and the in-app update window are true.

## Site sync

The project website (`laghunter-website`) carries one card per released
version, built from this repo's release notes, never from the technical
changelog.

- Add the card right after publishing, in the same session: the tag, the
  date, and a short title distilled from the biggest release note items and
  the intro.
- `points` holds up to 5 highlights from the intro, `What's new`, and
  `Improvements`. A big release takes 3 to 5; a small patch takes only the
  1 or 2 it has; empty means fix-only. Never pad.
- `fixes` holds at most 6 player-felt fixes. Group related fixes under one
  theme line when there are more; keep the most noticeable ones and drop
  technical or minor items.
- A card line is one short sentence in a player's voice, plain words,
  roughly 80 to 110 characters, never two sentences. Facts may be condensed,
  grouped, or reordered by impact and minor items may be omitted, but no
  claim may be invented or changed in strength.
- Maintenance, CI, tests, and tooling never reach the card.
- When a date, count, or feature name is in question, this repo wins because
  it holds the commits, and the site follows it.
