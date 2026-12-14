# @hearthdev/pi

A [Pi package](https://pi.dev/) that runs one resident Hearth engine in the Pi
process. No daemon, second extension, or Rust build is required. It uses the
published `@hearthdev/napi` 0.3.4 addon rather than a local build of the Rust
workspace. Tested with Pi 1.10.0 on Node.js 22.19+; the addon supports macOS
and glibc Linux on x64 and arm64.

## Use from a checkout

From the Hearth repository root:

```sh
pnpm install --frozen-lockfile
pi -e ./packages/pi
```

For persistent use, run `pi install ./packages/pi` instead. Pi does not install
dependencies for local paths. The `pi.extensions` manifest points directly at
TypeScript; Pi supplies its own SDK, TUI, and TypeBox at runtime.

**Load only one copy.** Remove any previous `hearth-tools` installation or
other overrides for the same tools before enabling this package. To test with
an isolated agent directory, use `pi --agent-dir "$(mktemp -d)" -e ./packages/pi`.
That invocation does **not** load your usual extensions, including any sandbox.
Hearth is not a sandbox: file and shell operations run with your OS permissions.

## Behavior

- Replaces `read`, `write`, `edit`, `bash`, `grep`, and `find`, preserving the
  previously active built-ins. To enable search tools too, use
  `pi -e ./packages/pi --tools +grep,+find`. `ls` stays built-in.
- Adds `hearth_graph` for `symbols`, `outline`, `search`, `definitions`, `deps`,
  `rdeps`, `neighborhood`, and `status`. Successful reads and searches prefetch
  observed files and their direct dependencies. `status` does not start a
  project sweep. Check approximate results against source. Output is bounded
  to 200 lines / 32 KiB, depth to four, and symbol results to 200.
- `/hearth-clear-cache` drops cached file and directory state. Tool and user
  Bash (`!`/`!!`) invalidate caches even on failure. Do not repeat a command
  after an indeterminate outcome without first inspecting its effects.
- `/reload` reuses the engine. Restart Pi after changing the working directory,
  engine options, shell, or native package. Invalid config, a native backend
  startup failure, or a conflicting effective override stops Pi rather than
  silently switching backends.

## Configuration

All fields are optional. Defaults in `<agent-dir>/hearth-tools.local.json`
(normally `~/.pi/agent/hearth-tools.local.json`):

```json
{
  "trustCache": true,
  "warmShell": true,
  "enableOptimizer": true,
  "bashTimeoutMs": 2147483647
}
```

Set `trustCache` to `false` if editors or other processes can change files
outside Pi; otherwise clear caches after external changes. `warmShell` only
pools eligible commands. The native timeout is capped at 24 hours. You may
also set `maxCachedFiles` (1–1,000,000). Unknown keys are rejected.

## Optional integrations

`src/harness.ts` handles the optional `pi-harness` sandbox provider, managed
child profile, and external mutation notifications. `src/service.ts` exposes
read and invalidation services on `pi.events`. `src/sharing.ts` serves the
`pi-hearth-tools:child-host:v1` event for trusted same-user Node children.
The parent selects the tool subset and working directory. File operations use
the parent edit queue; child Bash stays local and holds a cache barrier only
for the duration of a command. IPC is not an authorization boundary.

## Development

Run `pnpm run test:pi-extension` from the repository root with Node, Bun and
pnpm installed. This type-checks the package, tests native tool and IPC
behavior, then verifies that a clean offline Pi session can load the packed
archive without workspace development dependencies or provider credentials.
