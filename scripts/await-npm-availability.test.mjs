import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./await-npm-availability.sh", import.meta.url));

async function probe(t, packages, attempts) {
  const dir = await mkdtemp(join(tmpdir(), "hearth-npm-wait-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await writeFile(join(dir, "npm"), `#!/bin/sh
set -eu
echo "$2" >> calls
[ "$1" = view ] && [ "$3" = version ] || exit 2
case "$*" in
  *--prefer-online*--fetch-retries=0*--fetch-timeout=*) ;;
  *) exit 2 ;;
esac
case "$2" in
  ready@1.2.3) echo 1.2.3 ;;
  late@1.2.3)
    if [ "$(grep -c '^late@' calls)" -gt 30 ]; then echo 1.2.3; exit 0; fi
    echo 'npm error code E404' >&2
    echo 'untrusted registry response' >&2
    exit 1 ;;
  stale@1.2.3) echo 1.2.2 ;;
  failed@1.2.3) echo 1.2.3; exit 1 ;;
  *) exit 2 ;;
esac
`, { mode: 0o755 });
  const result = spawnSync("bash", [script, "1.2.3", ...packages], {
    cwd: dir,
    encoding: "utf8",
    timeout: 10_000,
    env: {
      ...process.env,
      PATH: `${dir}:${process.env.PATH}`,
      NPM_AVAILABILITY_ATTEMPTS: attempts,
      NPM_AVAILABILITY_DELAY: "0",
    },
  });
  if (result.error) throw result.error;
  const calls = (await readFile(join(dir, "calls"), "utf8")).trim().split("\n");
  return { ...result, calls };
}

test("checks every platform in the first round and retries only pending packages past round 30", async (t) => {
  const result = await probe(t, ["late", "ready"]);
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(result.calls, ["late@1.2.3", "ready@1.2.3", ...Array(30).fill("late@1.2.3")]);
  assert.match(result.stdout, /E404/);
  assert.doesNotMatch(result.stdout + result.stderr, /untrusted registry response/);
  assert.match(result.stdout, /all 2 package\(s\) resolvable at 1.2.3/);
});

test("fails closed on wrong versions and failed commands, naming only unresolved platforms", async (t) => {
  const result = await probe(t, ["stale", "ready", "failed"], "2");
  assert.equal(result.status, 1);
  assert.deepEqual(result.calls, ["stale@1.2.3", "ready@1.2.3", "failed@1.2.3", "stale@1.2.3", "failed@1.2.3"]);
  assert.match(result.stdout, /unexpected version/);
  assert.match(result.stdout, /npm exit 1/);
  assert.match(result.stderr, /still not resolvable at 1\.2\.3 after \d+s: stale failed/);
});
