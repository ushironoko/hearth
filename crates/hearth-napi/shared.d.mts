import type { ChildProcess } from "node:child_process";
import type { HearthEngine } from "./index.js";

type SharedMethod =
  | "readAsync" | "readBytesAsync" | "writeAsync" | "editBatchAsync" | "grepAsync" | "findAsync"
  | "graphPrefetchAsync" | "graphSymbolsAsync" | "graphOutlineAsync" | "graphSearchAsync"
  | "graphDefinitionsAsync" | "graphDepsAsync" | "graphRdepsAsync" | "graphNeighborhoodAsync"
  | "graphStatusAsync";

/** Serve one trusted Node child over its dedicated, advanced-serialization IPC channel. */
export declare function serveEngine(
  child: ChildProcess,
  engine: HearthEngine,
  options?: {
    methods?: readonly SharedMethod[];
    /** Per-response payload limit in bytes, excluding the IPC envelope. Default: 128 MiB. */
    maxResultBytes?: number;
    tools?: Record<string, (params: unknown, signal: AbortSignal) => Promise<unknown>>;
  },
): { close(): void };

/** Connect once in the child. Closing the client disconnects the dedicated channel. */
export declare function connectEngine(): {
  call<M extends SharedMethod>(
    method: M,
    params: Parameters<HearthEngine[M]>[0],
    signal?: AbortSignal,
  ): ReturnType<HearthEngine[M]>;
  runTool(name: string, params: unknown, signal?: AbortSignal): Promise<unknown>;
  close(): void;
};
