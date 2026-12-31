import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, it, onTestFinished } from "vitest";

it.each([undefined, ""])(
  "rejects a missing or empty API key before listening (%j)",
  (key) => {
    const cwd = mkdtempSync(join(tmpdir(), "search-startup-"));
    onTestFinished(() => rmSync(cwd, { recursive: true, force: true }));
    if (key !== undefined)
      writeFileSync(join(cwd, "config.json"), JSON.stringify({ api_key: key }));

    // An invalid port prevents a regression from starting a server on the developer's machine.
    const result = spawnSync(
      "cargo",
      ["run", "--quiet", "--locked", "--manifest-path", resolve("Cargo.toml")],
      {
        cwd,
        env: { ...process.env, ZEROROUTER_API_KEY: "", PORT: "invalid" },
        encoding: "utf8",
        timeout: 120_000,
      },
    );

    expect(result.error).toBeUndefined();
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("ZEROROUTER_API_KEY is not set");
  },
  125_000,
);
