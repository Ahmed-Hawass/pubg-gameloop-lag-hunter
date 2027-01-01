// release-check.mjs - verify every version source and notes.json agree.
// Mirrors the CI version-sync gate locally: a drifted bump publishes an
// updater that looks for an asset name no release carries.
// Run with: npm run release-check

import { readFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const EXPECTED_PREFIX = "pubg-gameloop-lag-hunter-";
const NOTES_MAX_BULLETS = 4;
const NOTES_MAX_CHARS = 140;

function parseJson(text, label, errors) {
  if (text === null || text === undefined) {
    errors.push(`${label}: missing or unreadable`);
    return null;
  }
  try {
    return JSON.parse(text);
  } catch (error) {
    errors.push(`${label}: invalid JSON (${error.message})`);
    return null;
  }
}

function cargoPackageVersion(cargoToml, errors) {
  if (cargoToml === null || cargoToml === undefined) {
    errors.push("src-tauri/Cargo.toml: missing or unreadable");
    return null;
  }
  let inPackage = false;
  for (const rawLine of cargoToml.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (line.startsWith("[")) {
      inPackage = line === "[package]";
      continue;
    }
    if (!inPackage) continue;
    const match = rawLine.match(/^\s*version\s*=\s*"([^"]+)"/);
    if (match) return match[1];
  }
  errors.push("src-tauri/Cargo.toml: no version in [package]");
  return null;
}

function latestReleasedChangelogVersion(changelogMd, errors) {
  if (changelogMd === null || changelogMd === undefined) {
    errors.push("CHANGELOG.md: missing or unreadable");
    return null;
  }
  const match = changelogMd.match(/^## \[(\d+\.\d+\.\d+)\]/m);
  if (!match) {
    errors.push("CHANGELOG.md: no released [x.y.z] heading");
    return null;
  }
  return match[1];
}

function checkNotes(notes, packageVersion, errors) {
  if (!notes) return;
  const notesVersion = String(notes.version ?? "").replace(/^v/i, "");
  if (notesVersion !== packageVersion) {
    errors.push(
      `notes.json: version ${JSON.stringify(notes.version ?? null)} does not match package.json (${packageVersion})`,
    );
  }
  for (const lang of ["en", "ar"]) {
    const lines = notes[lang];
    if (!Array.isArray(lines)) {
      errors.push(`notes.json: ${lang} must be an array`);
      continue;
    }
    if (lines.length === 0 || lines.length > NOTES_MAX_BULLETS) {
      errors.push(
        `notes.json: ${lang} must carry 1 to ${NOTES_MAX_BULLETS} bullets (got ${lines.length})`,
      );
    }
    for (const [index, line] of lines.entries()) {
      if (typeof line !== "string") {
        errors.push(`notes.json: ${lang}[${index}] must be a string`);
        continue;
      }
      if (line.length > NOTES_MAX_CHARS) {
        errors.push(
          `notes.json: ${lang}[${index}] exceeds ${NOTES_MAX_CHARS} characters (got ${line.length})`,
        );
      }
      if (/https?:\/\//.test(line)) {
        errors.push(`notes.json: ${lang}[${index}] must not contain links`);
      }
    }
  }
  if (Array.isArray(notes.en) && Array.isArray(notes.ar) && notes.en.length !== notes.ar.length) {
    errors.push("notes.json: en and ar must carry the same number of bullets");
  }
}

/**
 * Validate the release sources from their raw file contents.
 * Missing or malformed inputs become errors, never exceptions.
 */
export function validateRelease({
  packageJson,
  tauriConf,
  cargoToml,
  changelogMd,
  notesJson,
} = {}) {
  const errors = [];
  const pkg = parseJson(packageJson, "package.json", errors);
  const tauri = parseJson(tauriConf, "src-tauri/tauri.conf.json", errors);
  const notes = parseJson(notesJson, "notes.json", errors);
  const cargoVersion = cargoPackageVersion(cargoToml, errors);
  const changelogVersion = latestReleasedChangelogVersion(changelogMd, errors);

  const packageVersion = pkg && typeof pkg.version === "string" ? pkg.version : "";
  if (!packageVersion) {
    if (pkg) errors.push("package.json: missing version");
    return errors;
  }

  if (tauri) {
    if (tauri.version !== packageVersion) {
      errors.push(
        `src-tauri/tauri.conf.json: version ${JSON.stringify(tauri.version ?? null)} does not match package.json (${packageVersion})`,
      );
    }
    const expectedBinary = `${EXPECTED_PREFIX}${packageVersion}`;
    if (tauri.mainBinaryName !== expectedBinary) {
      errors.push(
        `src-tauri/tauri.conf.json: mainBinaryName must be ${expectedBinary} (got ${JSON.stringify(tauri.mainBinaryName ?? null)})`,
      );
    }
  }
  if (cargoVersion !== null && cargoVersion !== packageVersion) {
    errors.push(
      `src-tauri/Cargo.toml: version ${cargoVersion} does not match package.json (${packageVersion})`,
    );
  }
  if (changelogVersion !== null && changelogVersion !== packageVersion) {
    errors.push(
      `CHANGELOG.md: latest released version ${changelogVersion} does not match package.json (${packageVersion})`,
    );
  }
  checkNotes(notes, packageVersion, errors);
  return errors;
}

function readText(root, relativePath) {
  try {
    return readFileSync(path.join(root, relativePath), "utf8");
  } catch {
    return null;
  }
}

export function runReleaseCheck(root) {
  return validateRelease({
    packageJson: readText(root, "package.json"),
    tauriConf: readText(root, "src-tauri/tauri.conf.json"),
    cargoToml: readText(root, "src-tauri/Cargo.toml"),
    changelogMd: readText(root, "CHANGELOG.md"),
    notesJson: readText(root, "notes.json"),
  });
}

const invokedPath = process.argv[1] ? path.resolve(process.argv[1]) : "";
const modulePath = fileURLToPath(import.meta.url);
if (invokedPath === modulePath) {
  const root = path.resolve(path.dirname(modulePath), "..");
  const errors = runReleaseCheck(root);
  if (errors.length > 0) {
    process.stderr.write(`release-check failed:\n${errors.map((e) => `  - ${e}`).join("\n")}\n`);
    process.exit(1);
  }
  process.stdout.write("release-check passed: version sources and notes.json agree\n");
}
