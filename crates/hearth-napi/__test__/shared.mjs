// Fork this file with addons disabled: the child must not load the engine.
import assert from "node:assert/strict";
import { fork } from "node:child_process";
import { EventEmitter, getEventListeners, once } from "node:events";
import * as events from "node:events";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { deserialize } from "node:v8";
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
    await assert.rejects(runTool("badResult", {}), {
      code: "resultUnavailable", message: /completed.*before retrying/,
    });
    await assert.rejects(runTool("badError", {}), /request failed/);
    // Large enough to put backpressure on the IPC channel in both directions.
    const payload = { bytes: Buffer.alloc(512 * 1024, 255), id: 42n };
    assert.deepEqual(await runTool("editTransaction", payload), payload);
  },

  async budget({ runTool }) {
    const { signal } = new AbortController();
    for (const name of ["bytes", "structured"]) {
      await assert.rejects(runTool(name, 65, signal), {
        code: "resultUnavailable", message: /completed.*byte limit/,
      });
      assert.equal(getEventListeners(signal, "abort").length, 0);
    }
    assert.deepEqual(await runTool("bytes", 64, signal), Buffer.alloc(64));
    assert.deepEqual(await runTool("structured", 1, signal), { text: "x" });
    assert.equal(getEventListeners(signal, "abort").length, 0);
  },

  async cancel({ runTool }) {
    const controller = new AbortController();
    if (events.addAbortListener) {
      controller.signal.addEventListener("abort", (event) => event.stopImmediatePropagation());
    }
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

  async cancelDuringSend({ runTool }) {
    const failed = new AbortController();
    await assert.rejects(runTool("wait", {
      get value() { failed.abort(); return () => {}; },
    }, failed.signal));
    assert.equal(getEventListeners(failed.signal, "abort").length, 0);

    const controller = new AbortController();
    assert.equal(await runTool("wait", {
      get value() { controller.abort(); return 42; },
    }, controller.signal), "cleanup complete");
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
      onServe?.(server, child);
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
    let commits = 0;
    tools.badResult = async () => { commits++; return () => {}; };
    tools.badError = async () => { throw Object.create(null); };
    tools.editTransaction = async (params, signal) => {
      calls++;
      assert.ok(signal instanceof AbortSignal);
      assert.ok(Buffer.isBuffer(params.bytes));
      return params;
    };
    await check("tools", { methods: ["readAsync", "bashAsync", "invalidateRoot", "read"], tools });
    assert.equal(calls, 1);
    assert.equal(commits, 1);
  });

  test("bounds raw and structured replies without replaying completed handlers", async () => {
    let calls = 0;
    assert.throws(() => serveEngine(null, engine, { maxResultBytes: 0 }), RangeError);
    await check("budget", { maxResultBytes: 64, tools: {
      bytes: async (n) => { calls++; return Buffer.alloc(n); },
      structured: async (n) => { calls++; return { text: "x".repeat(n) }; },
    } });
    assert.equal(calls, 4);
  });

  // Control flush callbacks directly: don't depend on a particular OS pipe capacity.
  function stalledPeer() {
    const writes = [];
    const peer = Object.assign(new EventEmitter(), {
      connected: true, channel: {},
      send(frame, callback) { writes.push({ frame, callback }); return false; },
      disconnect() { this.connected = false; },
    });
    return { peer, writes };
  }

  test("queued cancellation replies even when all four handlers are blocked", async () => {
    const { peer, writes } = stalledPeer();
    const started = [];
    let release;
    const gate = new Promise((resolve) => { release = resolve; });
    const server = serveEngine(peer, engine, { tools: {
      wait: (id) => { started.push(id); return gate; },
    } });
    for (let id = 1; id <= 6; id++) {
      peer.emit("message", { hearth: "tool", name: "wait", id, params: id });
    }
    peer.emit("message", { hearth: "cancel", id: 5 });
    peer.emit("message", { hearth: "cancel", id: 5 });
    assert.equal(writes.length, 1);
    const { frame, callback } = writes.shift();
    assert.equal(frame.id, 5);
    assert.equal(frame.error.code, "cancelled");
    callback(null);
    assert.deepEqual(started, [1, 2, 3, 4]);
    release();
    await Promise.resolve();
    for (let id = 1; id <= 4; id++) {
      const write = writes.shift();
      assert.equal(write.frame.id, id);
      write.callback(null);
    }
    assert.deepEqual(started, [1, 2, 3, 4, 6]);
    server.close();
  });

  test("queued replies snapshot buffers and objects and check size at completion", async () => {
    const { peer, writes } = stalledPeer();
    const bytes = Buffer.from("original");
    const object = { text: "original" };
    let inspected = 0;
    const oversized = { get text() { inspected++; return "x".repeat(256); } };
    const values = [null, bytes, object, oversized];
    const server = serveEngine(peer, engine, { maxResultBytes: 64, tools: {
      read: async (id) => values[id - 1],
    } });
    for (let id = 1; id <= 4; id++) {
      peer.emit("message", { hearth: "tool", name: "read", id, params: id });
    }
    await Promise.resolve();
    assert.equal(inspected, 1);
    bytes.fill(0);
    object.text = "changed";
    assert.equal(writes.length, 1);
    writes.shift().callback(null);
    assert.equal(writes[0].frame.value.toString(), "original");
    writes.shift().callback(null);
    assert.deepEqual(deserialize(writes[0].frame.value), { text: "original" });
    writes.shift().callback(null);
    assert.equal(writes[0].frame.error.code, "resultUnavailable");
    assert.equal(inspected, 1);
    writes.shift().callback(null);
    server.close();
  });

  test("a stalled send holds handler slots and queued cancellations skip execution", async () => {
    const { peer, writes } = stalledPeer();
    const started = [];
    const server = serveEngine(peer, engine, { tools: {
      read: async (id) => { started.push(id); return Buffer.alloc(1024); },
    } });
    for (let id = 1; id <= 12; id++) {
      peer.emit("message", { hearth: "tool", name: "read", id, params: id });
    }
    await Promise.resolve();
    peer.emit("message", { hearth: "cancel", id: 5 });
    assert.deepEqual(started, [1, 2, 3, 4]);
    for (let id = 1; id <= 5; id++) {
      assert.equal(writes.length, 1);
      const { frame, callback } = writes.shift();
      assert.equal(frame.id, id);
      if (id === 5) assert.equal(frame.error.code, "cancelled");
      assert.deepEqual(started, [1, 2, 3, 4]);
      callback(null);
      await Promise.resolve();
    }
    assert.deepEqual(started, [1, 2, 3, 4, 6, 7, 8, 9]);
    assert.equal(writes.length, 1);
    server.close();
    writes.shift().callback(null);
    assert.equal(writes.length, 0);
    assert.equal(started.length, 8);
  });

  test("cancels despite stopped propagation and waits for parent cleanup", async () => {
    let state, release;
    const gate = new Promise((resolve) => { release = resolve; });
    await check("cancel", { tools: {
      async wait(_, signal) {
        state = "running";
        // The cancel and state query can arrive in the same IPC read, before
        // the next microtask. Observe the abort synchronously.
        signal.addEventListener("abort", () => { state = "cleaning"; }, { once: true });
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

  test("abort during serialization follows a sent request, never a failed clone", async () => {
    const frames = [];
    await check("cancelDuringSend", { tools: {
      async wait({ value }, signal) {
        assert.equal(value, 42);
        await once(signal, "abort");
        return "cleanup complete";
      },
    } }, (_, child) => {
      const record = ({ hearth, id }) => frames.push([hearth, id]);
      child.on("message", record);
      child.once("exit", () => child.off("message", record));
    });
    assert.deepEqual(frames, [["tool", 2], ["cancel", 2]]);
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
