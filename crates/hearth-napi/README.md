# `@hearthdev/napi`

Node.js bindings for [Hearth](https://github.com/ushironoko/hearth) — one
resident engine serving `read`, `write`, `edit`, `bash`, `grep`, `find`, and
`graph` from shared
warm caches and a warm shell pool.

Prebuilt binaries ship for macOS (arm64, x64) and Linux (x64, arm64 glibc); no
Rust toolchain is needed to install. The package is ESM-only and exposes named
exports for Node.js 18+ and Bun; CommonJS `require()` is not supported.

```bash
npm install @hearthdev/napi
```

## Usage

```ts
import { HearthEngine } from "@hearthdev/napi";

// Construct one per process and keep it: the caches only pay off while it lives.
const engine = new HearthEngine({ cwd: process.cwd(), warmShell: true });

const file = await engine.readAsync({ path: "src/main.rs" });

const paths = await engine.findAsync({
  pattern: "**/*.rs",
  path: ".",
  limit: 1000,
  excludeGlobs: ["**/node_modules/**", "**/.git/**"],
}); // { paths: ["src/lib.rs", ...], totalMatches, walkCacheHit, ... }

const found = await engine.grepAsync({
  pattern: "TODO",
  path: "src",
  mode: "content",
  maxTotalCount: 100,
});

const edited = await engine.editBatchAsync({
  path: "src/main.rs",
  edits: [
    { oldText: "fn old_name", newText: "fn new_name" },
    { oldText: "old_name()", newText: "new_name()" },
  ],
});

const result = await engine.bashStream(
  { command: "cargo build", timeoutMs: 120_000 },
  (chunk) => process.stdout.write(chunk.text),
);
```

## Sharing a parent engine with Node children

`@hearthdev/napi/shared.mjs` is a pure ESM helper for **trusted, same-user
Node.js 18+ processes only**. It does not load the native addon. Use one
`serveEngine` per child and one `connectEngine` in that child. Dedicate the
`child_process` IPC channel to this pair; `serialization: "advanced"` is
required to preserve `Buffer` values. Standard input and output remain free.

```js
// parent.mjs
import { fork } from "node:child_process";
import { HearthEngine } from "@hearthdev/napi";
import { serveEngine } from "@hearthdev/napi/shared.mjs";

const engine = new HearthEngine({ cwd: process.cwd() });
const child = fork(new URL("./child.mjs", import.meta.url), [], {
  stdio: ["inherit", "inherit", "inherit", "ipc"],
  serialization: "advanced",
});
const server = serveEngine(child, engine, {
  methods: ["readAsync", "readBytesAsync", "graphSymbolsAsync"],
  tools: {
    async projectRoot() { return process.cwd(); },
  },
});
```

```js
// child.mjs — no native engine here
import { connectEngine } from "@hearthdev/napi/shared.mjs";

const client = connectEngine();
try {
  const root = await client.runTool("projectRoot", {});
  const file = await client.call("readAsync", { path: "src/main.rs" });
  console.log(root, file.cacheHit);
} finally {
  client.close();
}
```

Nothing is exposed by default. `call(method, params, signal?)` can only use
explicitly selected `readAsync`, `readBytesAsync`, `writeAsync`,
`editBatchAsync`, `grepAsync`, `findAsync` and native `graph*Async` methods.
Bash, synchronous and management methods are never exposed, even if listed.
Paths use the parent engine's working directory. This is **not a sandbox**:
the method list does not confine file access to a project.

`runTool(name, params, signal?)` uses a separate table of explicitly registered
parent handlers `(params, signal) => Promise<unknown>`. An adapter can keep a
whole edit transaction in one handler or signal a gate around child-local Bash
without exposing an engine shell. Handlers own validation, cancellation and
cleanup. Use IPC-serializable inputs and results. Rejections preserve `name`,
`message`, `code`, `path` and `editIndex` when present (strings truncated to
8,192 UTF-16 code units per field).

Each connection allows 64 outstanding requests across both APIs (`busy` on
client overflow, `permission` for unavailable operations). The parent runs up
to four handlers per connection and sends one reply at a time. New handlers
wait while replies drain. Do not make handlers depend on later requests on
the same channel. `serveEngine`'s `maxResultBytes` option defaults to 128 MiB
per success payload (raw `Buffer` bytes or V8-serialized value, excluding the
IPC envelope). Results are size-checked when the handler finishes. Structured
values are serialized then, and raw buffers waiting behind another reply are
copied so later mutations cannot change the response. This bounds writes, not
the memory a handler or serializer can allocate. Limit inputs and outputs in
custom handlers as well.

`resultUnavailable` means the handler **completed** but its result exceeded
the limit or could not be serialized or decoded. A mutation may already have
committed: check the outcome before retrying.

Pre-aborted calls reject with `cancelled` without sending. An abort during
argument serialization follows the request only if sending it succeeded.
Cancelling queued work drops its arguments and queues a `cancelled` reply
without waiting for a handler slot. Running handlers are signalled and the
client waits for their actual outcome; cancellation cannot undo a commit.
On Node versions with `events.addAbortListener`, other listeners cannot
suppress the notification. Older Node versions use a regular abort listener.
The child's channel keeps Node alive only while requests are pending.

`server.close()` or `client.close()` disconnects the dedicated channel without
killing the child or disposing the engine. Disconnect aborts outstanding parent
work and rejects pending client calls with `disconnected`. In this case the
outcome of a mutation is unknown: check before repeating it. The helper never
retries or falls back to a local engine.

## Cancellation

Every async method takes an optional `AbortSignal`:

```ts
const controller = new AbortController();
const search = engine.grepAsync({ pattern: "needle", path: "." }, controller.signal);
controller.abort();
```

An already-aborted signal rejects before any work starts. An abort mid-flight
stops the native work at its next safe point: `grep` joins every worker,
`find` polls every warm-snapshot candidate (a cold bounded walk completes as one
non-preemptive step),
`bash` kills the command's whole process group, and a file mutation keeps its
per-path lock until its bytes are committed — so when the promise settles,
nothing is still running.

`bash` is the exception to rejecting: an abort or a timeout **resolves** with
`aborted`/`timedOut` set and the partial output intact, so a caller keeps what
it already rendered.

## Dependency prefetch (integration primitive)

`graphPrefetch` and its cancellable worker-thread twin `graphPrefetchAsync` let
an integration adapter opportunistically warm explicitly observed source files
and their resolved, in-root direct imports:

```ts
const warmed = await engine.graphPrefetchAsync(
  { root: process.cwd(), files: ["src/current.ts"] },
  controller.signal,
);
```

This is an integration-only primitive, not an agent-facing graph operation. It
does no directory walking and discovers or parses no ignore files; only the
supplied seeds and dependency targets resolved from those seeds are candidates.
Consequently `hidden` and `respectGitignore` exist only for graph-call option
parity and do not filter explicit/resolved paths. Canonical root containment,
supported-language checks, regular-file checks, UTF-8 checks, and symlink policy
still apply.

Retention is opportunistic: warmed file-cache entries and graph roots remain
subject to the engine's normal bounded eviction and invalidation. The result
therefore reports file-cache reuse (`cacheHits`) separately from graph-state
changes (`graphUpdates`); one does not imply the other. `skips` accounts for
individual candidates and `truncated` reports budget truncation.

Native hard caps remain authoritative: 32 seeds, 64 imports examined per seed,
256 unique direct targets, 2 MiB per file, and 16 MiB total source per request.
The optional `maxSeeds`, `maxTargetsPerSeed`, `maxTargets`, `maxFileBytes`, and
`maxTotalBytes` fields may only reduce those limits. They must be non-negative
JavaScript safe integers; invalid numeric values are rejected instead of being
coerced.

Prefetch is exposed only through the native Rust and N-API integration
surfaces. It adds no `GraphOp`, daemon request, CLI command, or daemon protocol
change.

## Errors

Every failure — a synchronous throw or a promise rejection — is a JS `Error`
carrying the structured fields to branch on:

- `code`: the stable kind tag, one of `notFound`, `permission`, `noMatch`,
  `multipleMatches`, `overlap`, `noChange`, `invalidInput`, `timeout`,
  `cancelled`, `indeterminate`, `io`, `internal`
- `editIndex`: the 0-based index of the failing replacement, when one
  `editBatch` edit is at fault
- `path`: the file involved, when one is

The `message` still leads with `"<kind>: "`, but that is presentation — the
properties are the contract. Never parse the message.

`indeterminate` is the one that needs care: it means a mutating command reached
a warm shell and the shell then died before reporting a result. Hearth
guarantees **at-most-once** execution, so it never retries such a command —
and neither should the caller without checking what actually happened.

## Pi `find` adapter

`find` returns deterministic search-root-relative POSIX paths and marks
directories with `/`. It accepts the exclusion list Pi supplies to custom glob
operations before applying count/output limits:

```ts
import { access } from "node:fs/promises";

const operations = {
  exists: async (path: string) => {
    try { await access(path); return true; } catch { return false; }
  },
  glob: async (pattern: string, root: string, options: { ignore: string[]; limit: number }) =>
    (await engine.findAsync({
      pattern,
      path: root,
      limit: options.limit,
      excludeGlobs: options.ignore,
    })).paths,
};
```

Patterns without `/` match basenames at every depth. Slash patterns follow Pi's
full-path `**/` transform; matching is fd-compatible smart-case and an empty
pattern matches all entries. The result reports `limitReached` and
`outputLimitReached` separately and always gives exact `totalMatches`. When the
joined text crosses 50 KiB, `paths` includes that first complete crossing path
so Pi's wrapper detects the overflow and emits its standard warning. Hearth's
ignore discovery is deliberately bounded to root-local `.ignore`/`.rgignore`;
it does not inherit ancestor/global Git configuration like Pi's bundled `fd`.
Exclusions post-filter the shared snapshot, so they do not reduce cold-walk work
or its safety budget. Use `findAsync` in the adapter so a cold walk runs off the
JavaScript event loop. Pi's current custom `glob` hook does not pass its
`AbortSignal` through `options`, so that adapter cannot forward cancellation;
direct `findAsync(params, signal)` callers retain the full cancellation contract.

## Cache coherence

By default, warm reads check file metadata, and warm `find` and `grep` walks
check the root and each enumerated directory for structural changes.
`trustCache: true` skips these checks. It assumes Hearth is the only writer:
changes made outside it stay cached until invalidated.

```ts
engine.invalidatePath("/abs/path/to/file");  // one file
engine.invalidateRoot("/abs/path/to/dir");   // everything beneath a directory
engine.clearCaches();                        // everything
```

After a shell command, `invalidateRoot(cwd)` is the sound choice: an arbitrary
command can create, delete, rename or rewrite anything under its working
directory. This also refreshes the walk snapshot after changes that directory
metadata alone cannot detect, such as an in-place edit to `.ignore`.

## Documentation

- [Architecture](https://github.com/ushironoko/hearth/blob/main/docs/ARCHITECTURE.md)
- [Benchmarks](https://github.com/ushironoko/hearth/blob/main/docs/BENCHMARKS.md)
- [Release process](https://github.com/ushironoko/hearth/blob/main/.claude/skills/release-napi/SKILL.md)

MIT licensed.
