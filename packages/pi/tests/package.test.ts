import { expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

test("Pi discovers the packed extension with only its runtime dependency", async () => {
  const root = resolve(import.meta.dir, "..");
  const temp = await mkdtemp(join(tmpdir(), "hearth-pi-package-"));
  try {
    // Release CI supplies the exact archive passed to npm publish.
    const tarball = process.env.HEARTH_PI_TARBALL ?? join(temp, "pi.tgz");
    if (process.env.HEARTH_PI_TARBALL === undefined) {
      execFileSync("pnpm", ["pack", "--out", tarball], {
        cwd: root,
        timeout: 10000,
      });
    }
    execFileSync("tar", ["-xzf", tarball, "-C", temp]);
    // Do not link the workspace node_modules: Pi must supply its own peers.
    const scope = join(temp, "node_modules/@hearthdev");
    await mkdir(scope, { recursive: true });
    await symlink(
      join(root, "node_modules/@hearthdev/napi"),
      join(scope, "napi"),
    );
    const agent = join(temp, "agent");
    await mkdir(agent);
    await writeFile(
      join(agent, "settings.json"),
      JSON.stringify({ packages: ["../package"] }),
    );
    const stdout = execFileSync(
      join(root, "node_modules/.bin/pi"),
      [
        "--agent-dir",
        agent,
        "--offline",
        "--no-approve",
        "--no-session",
        "--mode",
        "rpc",
      ],
      {
        cwd: temp,
        env: { HOME: temp, PATH: process.env.PATH, TMPDIR: temp },
        timeout: 15000,
        encoding: "utf8",
        stdio: "pipe",
        input:
          JSON.stringify({ type: "prompt", message: "/hearth-clear-cache" }) +
          "\n",
      },
    );
    const records = stdout
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line));
    expect(records).toContainEqual(
      expect.objectContaining({
        type: "extension_ui_request",
        method: "notify",
        message: expect.stringContaining("Hearth cache cleared"),
      }),
    );
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
}, 30000);
