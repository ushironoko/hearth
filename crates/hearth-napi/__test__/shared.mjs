// Fork this file with addons disabled: the child must not load the engine.
import assert from "node:assert/strict";
import { fork } from "node:child_process";
import { once } from "node:events";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { run, tempDir, test } from "./harness.mjs";

const entry = new URL(process.env.HEARTH_ENTRY ?? "../index.js", import.meta.url);
const { connectEngine, serveEngine } = await import(new URL("shared.mjs", entry));

const scenarios = {
  async native({ call }, path) {
    const read = await call("readAsync", { path });
    assert.equal(read.cacheHit, true);
    assert.equal(read.content, "alpha\nbeta\n");
    const bytes = await call("readBytesAsync", { path: `${path}.bin` });
    assert.ok(Buffer.isBuffer(bytes));
    assert.deepEqual(bytes, Buffer.from([0, 255, 1]));
    const graph = await call("graphStatusAsync", { root: dirname(path) });
    assert.ok(graph.status);

    await assert.rejects(call("editBatchAsync", {
      path, edits: [{ oldText: "absent", newText: "x" }],
    }), { name: "Error", message: /^noMatch:/, code: "noMatch", editIndex: 0, path });

    const results = await Promise.all(["alpha", "beta"].map((oldText) =>
      call("editBatchAsync", {
        path, edits: [{ oldText, newText: oldText.toUpperCase() }], returnOriginalContent: true,
      }),
    ));
    assert.equal(results.filter((r) => r.originalContent === read.content).length, 1);
    // No close(): pending requests must keep the child alive, idle IPC must not.
  },

  async denied({ call, runTool }) {
    for (const name of ["readAsync", "bashAsync", "bashStream", "clearCaches", "constructor"]) {
      await assert.rejects(call(name, {}), { code: "permission" });
    }
    await assert.rejects(runTool("toString", {}), { code: "permission" });
  },

  async tools({ call, runTool }) {
    for (const name of ["bashAsync", "invalidateRoot", "read", "editTransaction"]) {
      await assert.rejects(call(name, {}), { code: "permission" });
    }
    await assert.rejects(runTool("readAsync", {}), { code: "permission" });
    await assert.rejects(runTool("inherited", {}), { code: "permission" });
    await assert.rejects(runTool("editTransaction", {}, AbortSignal.abort()), { code: "cancelled" });
    await assert.rejects(runTool("editTransaction", () => {}));
    await assert.rejects(runTool("badResult", {}));
    await assert.rejects(runTool("badError", {}), /request failed/);
    // Large enough to put backpressure on the IPC channel in both directions.
    const payload = { bytes: Buffer.alloc(512 * 1024, 255), id: 42n };
    assert.deepEqual(await runTool("editTransaction", payload), payload);
  },

  async cancel({ runTool }) {
    const controller = new AbortController();
    let settled = false;
    const cancelled = assert.rejects(runTool("wait", null, controller.signal), {
      code: "cancelled", message: "cleanup complete",
    }).then(() => { settled = true; });
    const other = runTool("other", null);
    assert.equal(await runTool("state", null), "running");
    controller.abort();
    assert.equal(await runTool("state", null), "cleaning");
    assert.equal(settled, false);
    await runTool("release", null);
    await cancelled;
    assert.equal(await other, "not cancelled");
  },

  async limit({ runTool }) {
    const calls = Array.from({ length: 64 }, (_, i) => runTool("echo", i));
    await assert.rejects(runTool("echo", -1), { code: "busy" });
    assert.deepEqual(await Promise.all(calls), calls.map((_, i) => i));
    assert.equal(await runTool("echo", 65), 65);
  },

  async disconnect({ runTool, close }) {
    await assert.rejects(runTool("wait", null), { code: "disconnected" });
    await assert.rejects(runTool("wait", null), { code: "disconnected" });
    close();
  },

  async error({ runTool }) {
    const pending = assert.rejects(runTool("wait", null), { code: "disconnected" });
    await runTool("started", null);
    process.emit("error", new Error("IPC failure"));
    await pending;
  },

  async close({ runTool, close }) {
    const pending = assert.rejects(runTool("wait", null), { code: "disconnected" });
    await runTool("started", null);
    close();
    close();
    await pending;
  },

  async exit({ runTool }) {
    void runTool("wait", null);
    await runTool("started", null);
    process.exit(0);
  },
};

if (process.argv[2] === "--child") {
  const client = connectEngine();
  assert.throws(connectEngine, /already attached/);
  await scenarios[process.argv[3]](client, process.argv[4]);
} else {
  const { HearthEngine } = await import(entry);
  const dir = tempDir();
  const engine = new HearthEngine({ cwd: dir, enableOptimizer: false });
  const path = join(dir, "shared.txt");

  async function check(scenario, options, onServe) {
    const child = fork(new URL(import.meta.url), ["--child", scenario, path], {
      stdio: ["ignore", "inherit", "inherit", "ipc"],
      serialization: "advanced",
      execArgv: ["--no-addons"],
    });
    const timeout = setTimeout(() => child.kill("SIGKILL"), 15_000);
    try {
      const server = serveEngine(child, engine, options);
      onServe?.(server);
      assert.deepEqual(await once(child, "exit"), [0, null], scenario);
      assert.equal(child.listenerCount("message"), 0);
    } finally {
      clearTimeout(timeout);
    }
  }

  test("shares the warm cache, buffers, graph, structured errors and mutation lock", async () => {
    writeFileSync(path, "alpha\nbeta\n");
    writeFileSync(`${path}.bin`, Buffer.from([0, 255, 1]));
    assert.equal(engine.read({ path }).cacheHit, false);
    await check("native", { methods: ["readAsync", "readBytesAsync", "editBatchAsync", "graphStatusAsync"] });
    assert.equal(readFileSync(path, "utf8"), "ALPHA\nBETA\n");
  });

  test("requires IPC and exposes nothing by default", async () => {
    assert.throws(connectEngine, /IPC channel/);
    await check("denied");
  });

  test("separates named tools from safe native methods and never retries", async () => {
    let calls = 0;
    const tools = Object.create({ inherited: async () => true });
    tools.badResult = async () => () => {};
    tools.badError = async () => { throw Object.create(null); };
    tools.editTransaction = async (params, signal) => {
      calls++;
      assert.ok(signal instanceof AbortSignal);
      assert.ok(Buffer.isBuffer(params.bytes));
      return params;
    };
    await check("tools", { methods: ["readAsync", "bashAsync", "invalidateRoot", "read"], tools });
    assert.equal(calls, 1);
  });

  test("cancels only the matching request and waits for parent cleanup", async () => {
    let state, release;
    const gate = new Promise((resolve) => { release = resolve; });
    await check("cancel", { tools: {
      async wait(_, signal) {
        state = "running";
        await once(signal, "abort");
        state = "cleaning";
        await gate;
        throw Object.assign(new Error("cleanup complete"), { code: "cancelled" });
      },
      async other(_, signal) {
        await gate;
        signal.throwIfAborted();
        return "not cancelled";
      },
      state: async () => state,
      release: async () => release(),
    } });
  });

  test("bounds outstanding requests and reuses settled slots", () =>
    check("limit", { tools: { echo: async (value) => value } }));

  for (const scenario of ["disconnect", "close", "error", "exit"]) {
    test(`aborts parent work on ${scenario}`, async () => {
      let server;
      let aborted = 0;
      const tools = {
        async wait(_, signal) {
          signal.addEventListener("abort", () => { aborted++; });
          if (scenario === "disconnect") server.close();
          else await once(signal, "abort");
        },
        started: async () => true,
      };
      await check(scenario, { tools }, (s) => { server = s; });
      assert.equal(aborted, 1);
    });
  }

  await run("shared engine IPC");
}
