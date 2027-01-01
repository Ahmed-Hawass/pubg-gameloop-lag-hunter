// contract.mjs - regenerate src-tauri/contract.json from the Rust wire types.
// Run with: npm run contract
// Then run npm test (or npm run verify) so the TypeScript side is checked
// against the refreshed snapshot.

import { spawnSync } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const result = spawnSync(
  "cargo",
  [
    "test",
    "--manifest-path",
    "src-tauri/Cargo.toml",
    "--lib",
    "contract_snapshot",
    "--",
    "--nocapture",
  ],
  {
    cwd: root,
    stdio: "inherit",
    shell: true,
    env: { ...process.env, UPDATE_CONTRACT: "1" },
  },
);
if (result.error) {
  process.stderr.write(`contract: ${result.error.message}\n`);
  process.exit(1);
}
process.exit(result.status ?? 1);
