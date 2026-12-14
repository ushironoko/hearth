// Optional pi-harness protocol. Standalone Pi needs neither a sandbox provider
// nor a child host; the only connection to the harness is via events and env.
import type {
  BashOperations,
  ExtensionAPI,
  MessageEndEvent,
  MessageStartEvent,
} from "@earendil-works/pi-coding-agent";

export interface BashSandboxOperationsProvider {
  readonly sandboxedOperations: BashOperations;
  readonly userOperations: BashOperations;
  attach(options?: { readonly commandPrefix?: string }): void;
}

export const onSandboxProvider = (
  pi: ExtensionAPI,
  accept: (provider: BashSandboxOperationsProvider) => void,
) =>
  pi.events.on("pi-harness:bash-sandbox-provider", (value) => {
    if (value === null || typeof value !== "object") return;
    const provider = value as Partial<BashSandboxOperationsProvider>;
    if (
      typeof provider.sandboxedOperations?.exec === "function" &&
      typeof provider.userOperations?.exec === "function" &&
      typeof provider.attach === "function"
    )
      accept(provider as BashSandboxOperationsProvider);
  });

export const childProfile = (
  env: NodeJS.ProcessEnv,
  builtins: readonly string[],
) => {
  const child = env.PI_HARNESS_CHILD === "1";
  const restricted = child && env.PI_HARNESS_RESTRICTED_TOOLS === "1";
  const raw = restricted ? (env.PI_HARNESS_RESTRICTED_BUILTINS ?? "") : "";
  if (Buffer.byteLength(raw, "utf8") > 256) return undefined;
  const names = raw === "" ? [] : raw.split(",");
  if (names.some((name) => !builtins.includes(name))) return undefined;
  return {
    child,
    restricted,
    builtins: [...new Set(names)],
    shared: restricted && env.PI_HARNESS_SHARED_HEARTH === "1",
    graph: restricted && env.PI_HARNESS_RESTRICTED_HEARTH_GRAPH === "1",
  };
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object";

export const completedExternalChild = ({
  message,
}: MessageStartEvent): boolean =>
  message.role === "custom" &&
  message.customType === "pi-harness/child-run-completion" &&
  !(isRecord(message.details) && message.details.sharedHearth === true);

export const completedExternalMutation = ({
  message,
}: MessageEndEvent): boolean => {
  if (message.role !== "toolResult") return false;
  const { toolName, details } = message;
  if (toolName === "worktree_create" || toolName === "worktree_remove")
    return true;
  if (toolName !== "subagent" && toolName !== "workflow") return false;
  return !(
    isRecord(details) &&
    isRecord(details.background) &&
    details.background.status === "accepted"
  );
};
