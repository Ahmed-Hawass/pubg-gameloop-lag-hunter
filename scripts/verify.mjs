// verify.mjs - the local verification chain every push must pass.
// Runs the same gates as CI sequentially and stops at the first failure:
// eslint, vitest with coverage floor, frontend build, release version
// check, Rust tests, clippy, rustfmt, npm audit, and cargo audit when the
// cargo-audit binary is installed.
// Run with: npm run verify

import { spawnSync } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function shellQuote(arg) {
  if (!/[\s"]/u.test(arg)) return arg;
  return `"${arg.replace(/"/gu, '\\"')}"`;
}

function run(label, command, args, { quiet = false } = {}) {
  if (!quiet) process.stdout.write(`\n== ${label} ==\n`);
  const line = [command, ...args].map(shellQuote).join(" ");
  const result = spawnSync(line, {
    cwd: root,
    stdio: quiet ? "ignore" : "inherit",
    shell: true,
  });
  if (result.error) {
    process.stderr.write(`${label}: ${result.error.message}\n`);
    return false;
  }
  return result.status === 0;
}

const steps = [
  ["Frontend lint", "npm", ["run", "lint"]],
  ["Frontend tests", "npm", ["test"]],
  ["Frontend build", "npm", ["run", "build"]],
  ["Version and notes check", "node", ["scripts/release-check.mjs"]],
  ["Rust tests", "cargo", ["test", "--manifest-path", "src-tauri/Cargo.toml", "--all-targets"]],
  [
    "Rust clippy",
    "cargo",
    [
      "clippy",
      "--manifest-path",
      "src-tauri/Cargo.toml",
      "--all-targets",
      "--",
      "-D",
      "warnings",
    ],
  ],
  ["Rust format", "cargo", ["fmt", "--manifest-path", "src-tauri/Cargo.toml", "--check"]],
  ["npm audit", "npm", ["audit", "--audit-level=high"]],
];

for (const [label, command, args] of steps) {
  if (!run(label, command, args)) {
    process.stderr.write(`\nverify failed at: ${label}\n`);
    process.exit(1);
  }
}

if (run("cargo-audit probe", "cargo", ["audit", "--version"], { quiet: true })) {
  if (!run("Rust audit", "cargo", ["audit", "--file", "src-tauri/Cargo.lock"])) {
    process.stderr.write("\nverify failed at: Rust audit\n");
    process.exit(1);
  }
} else {
  process.stdout.write("\n== Rust audit ==\nskipped: cargo-audit is not installed\n");
}

process.stdout.write("\nverify passed\n");
