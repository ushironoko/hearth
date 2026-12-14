# Code investigation on mizchi/idealis

Two experiments, **two different baselines**. Pi + Hearth used **77.1% fewer
input tokens than Codex CLI** across 12 code investigations per setup. In a
separate test without a model, **warm grep was 24.8× as fast as Pi's default
grep**. The second number is not a speedup over Codex or a measure of time to
answer.

![Input tokens vs Codex CLI and median warm grep latency vs stock Pi](benchmark.svg)

- Source: [mizchi/idealis at 630f6a6](https://github.com/mizchi/idealis/tree/630f6a6796393e8cd68578e0cfe440cab5d2acee/packages/idealis/src), unchanged throughout the run.
- Host: Apple M5 Pro, macOS 27.2.1, 2026-12-14 (JST).
- Pi 1.10.0, `@hearthdev/pi` 0.1.1, `@hearthdev/napi` 0.3.4.

## 1. Agent runs: Pi + Hearth vs Codex CLI

Both CLIs ran `gpt-6.3-astra` at `xhigh` reasoning effort. Each received the
same six questions twice, one fresh process per question. Both scored **12/12**.

| Metric | Pi + Hearth | Codex CLI 0.177.4 |
|---|---:|---:|
| Total input tokens, including cached input | 207,332 | 904,295 |
| Of which cache reads | 119,168 | 615,680 |
| Total output tokens | 2,469 | 3,221 |
| Median time to final answer | 13.02 s | 13.70 s |
| Median time to process exit | 13.04 s | 14.92 s |
| Total time to process exit | 170.12 s | 181.25 s |

Pi + Hearth finished first in **7 of 12 pairs**. The median time to the final
answer was 5.0% shorter; including CLI shutdown, the median was 12.6% shorter.
Total elapsed time fell by 6.1%. These are observations on one repository, not
an estimate of savings for arbitrary coding tasks.

### Questions and scoring

The prompt limited investigation to the 43 `.ts` files directly under
`packages/idealis/src`. Each answer had to identify the definition file and
one-based declaration line, return status for an edge case, and **all** other
files directly importing or re-exporting the module, including type imports.
References to other symbols in the module counted too. The answer key was
checked independently against source before timing.

| Function | Case substituted into the prompt | Definition | Status | Referrers (omit `.ts`) |
|---|---|---|---|---|
| `checkConcurrentHistory` | 有効な非空履歴で探索が未決着のままノード予算を使い切った | `history.ts:156` | `inconclusive` | portable-wasm, portable |
| `checkConformance` | モデルの初期状態が0件 | `conformance.ts:10` | `invalid` | finite, index, property |
| `planSchedule` | jobs が1件以上で profiles は0件 | `scheduling.ts:16` | `uncalibrated` | cached-scheduling |
| `compileFiniteModel` | 未訪問の後続状態が深さ上限を超えた | `finite.ts:48` | `bounded` | finite-columnar, finite-node, history, portable-wasm, portable |
| `checkModel` | 初期状態で不変条件に違反した | `checker.ts:19` | `violation` | finite, index |
| `mergeReports` | conflicts と missingTaskIds が両方とも非空 | `sharding.ts:115` | `conflict` | none |

Original single-line prompt (Japanese). Replace `{name}` and `{case}` with the
first two columns above:

```text
読み取り専用のコード調査です。packages/idealis/src 直下の *.ts のみを手元の検索・閲覧ツールで実際に調べてください。{name} の定義ファイル名と export const 宣言行番号（1始まり）、{case}場合に返す status（他のエラーなし）、その定義モジュールを from で直接参照する他ファイル名の全件（関数以外の import・型 import・再 export も含む）を答えてください。変更・テスト・外部通信・委譲は不要。出力は説明やコードフェンスなしのJSONのみ。形式: {"file":"a.ts","line":1,"status":"...","refs":["b.ts"]}。ファイル名にディレクトリを含めず、該当なしは空配列。
```

### Protocol

From the pinned checkout, with Hearth loaded in Pi, pass the expanded prompt as
one argument. These commands consume model usage. The prompt requests read-only
work; the Pi tool list itself does **not** enforce read-only access.

```bash
pi --provider openai-codex --model gpt-6.3-astra --thinking xhigh \
  --no-session --no-mcp --tools read,grep,find,bash,write,edit,hearth_graph \
  --mode json -p "$prompt" </dev/null
codex exec -m gpt-6.3-astra -c 'model_reasoning_effort="xhigh"' \
  --ephemeral -s read-only --json "$prompt" </dev/null
```

1. Run pairs serially in table order. Pi goes first on questions 1, 3 and 5
   in round one. Reverse each pair in round two. Do not flush OS or provider
   caches. A preflight Pi tool-registration failure before any model call is
   outside the 24 measured runs.
2. Start a monotonic timer just before spawning the process. Record receipt of
   the last assistant text completion (`message_end` for Pi, `item.completed`
   for a Codex `agent_message`) and process exit separately. Include startup,
   indexing, tools, network and inference. Timeout: 100 s per process.
3. Require exit code zero, at least one observed tool call, and a JSON answer
   matching all four fields above, ignoring reference order. Keep recovered
   errors in the timing. Pi reported two `hearth_graph` errors and one `bash`
   error. Neither graph call succeeded; this is not evidence of graph speedup.
4. Sum `input + cacheRead + cacheWrite` across Pi assistant `message_end`
   usage records. Codex `turn.completed.usage.input_tokens` already includes
   cached input. Do **not** add `cached_input_tokens` again. The reduction is
   `1 − 207332 / 904295`, not the median of per-question reductions.

[Agent trials in execution order](agents.csv) include both elapsed times in
seconds, token counts and scores. System prompts, tool definitions, local CLI
settings and model-selected actions differed. There was no stock-Pi agent arm.
The input difference cannot be attributed to Hearth alone or treated as a
billing reduction.

## 2. Tool calls: Hearth vs stock Pi

This experiment times `execute()` in one Bun 1.4.4 process, not an agent turn.
It includes Pi's result formatting but excludes model calls, UI rendering,
module imports and background graph prefetch. The standalone `rg` row is a
separate reference, not the Codex CLI.

| Operation | Samples per implementation | Stock Pi median / p95 (ms) | Hearth median / p95 (ms) | Median ratio |
|---|---:|---:|---:|---:|
| Warm grep | 180 | 8.939 / 10.461 | 0.361 / 0.464 | 24.78× |
| Tool setup + first grep | 24 | 8.867 / 9.756 | 3.845 / 5.140 | 2.31× |
| Warm read | 180 | 0.157 / 0.230 | 0.097 / 0.159 | 1.62× |

Standalone ripgrep 15.2.0: **6.170 ms median**, **7.674 ms p95** over 180
searches, including child process startup and stdout collection.

### Protocol

- Compare Pi's `createGrepToolDefinition` and `createReadToolDefinition` with
  `createHearthGrepDefinition` and `createHearthReadDefinition` using a shared
  `HearthEngineGate`. Run inside the Pi shell sandbox. Set `trustCache: true`,
  `enableOptimizer: true`, `warmShell: false`. No intervening writes or cache
  invalidations.
- Search each of the six function names above as a pattern under
  `packages/idealis/src` with `glob: "*.ts"` and `limit: 1000`. Unlike the
  agent prompt this includes subdirectories (51 files). Compare against
  `rg --no-heading --color=never --line-number --hidden --glob '*.ts' -- "$name" packages/idealis/src`.
  For reads, request the six corresponding definition files in full.
- Warm runs reuse one engine. Run grep first, then read. For each input and
  implementation, discard four warmups and time 30 calls. Rotate through all
  six implementation orders for grep and alternate the two orders for read.
  Check file, line and text equality for each search after normalizing display
  prefixes and sorting lines. Check read text exactly. All comparisons matched.
- For first grep, alternate the two implementations over four trials per
  function. Include tool construction and, for Hearth, a new engine and gate
  each time. Check the same search equality. This is **not** cold storage:
  imports and the OS page cache remain warm.

[Tool samples](tools.csv) group the 948 timed calls by operation, function and
iteration. Each populated timing cell is one call in milliseconds. Pool the
six inputs within each operation and implementation, take the median and
nearest-rank p95, and divide the stock Pi median by the Hearth median before
rounding the displayed times to the nearest microsecond (half up). The
warm result applies to repeated searches of an unchanged tree, not first use.
