//! Shared protocol types for the Hearth tool orchestrator.
//!
//! These param/result types are the single contract shared by every surface:
//! the native Rust API (`hearth-tools`), the resident daemon's msgpack
//! transport, and the napi-rs Node binding. They are plain, `serde`-friendly
//! data with `camelCase` field names so a JS caller sees idiomatic objects.
//!
//! Keeping the contract in one dependency-light crate means the daemon, the
//! CLI, the benchmarks, and the Node addon never drift out of sync.

use serde::{Deserialize, Serialize};

pub mod error;
pub use error::{ErrorKind, ToolError};

/// Result alias used across tool implementations.
pub type ToolResult<T> = Result<T, ToolError>;

// ---------------------------------------------------------------------------
// read
// ---------------------------------------------------------------------------

/// How a line window is cut out of a file.
///
/// The two modes differ only around newlines, but that difference is visible in
/// every returned byte, so it is part of the contract rather than a detail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineWindowMode {
    /// `cat`-style slice: the window keeps the newline that terminates its last
    /// line, and a file's trailing newline does not add a phantom empty line to
    /// `totalLines`.
    #[default]
    Slice,
    /// `split('\n')` semantics: the file is split on `\n` and the selected
    /// elements are re-joined with `\n`, so the window never ends with a
    /// newline and a trailing newline yields a final empty element.
    SplitLines,
}

/// Parameters for the `read` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadParams {
    /// Absolute path of the file to read.
    pub path: String,
    /// 1-based line to start from. `None` starts at the first line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    /// Maximum number of lines to return. `None` reads to EOF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// When true, prefix each returned line with its 1-based number (cat -n).
    #[serde(default)]
    pub line_numbers: bool,
    /// How the line window is cut. See [`LineWindowMode`].
    #[serde(default)]
    pub line_mode: LineWindowMode,
}

impl ReadParams {
    /// A whole-file read of `path` with default windowing.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            offset: None,
            limit: None,
            line_numbers: false,
            line_mode: LineWindowMode::default(),
        }
    }
}

/// Result of the `read` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadResult {
    /// The (possibly windowed) file content as UTF-8 text.
    pub content: String,
    /// Total number of lines in the underlying file, counted per `lineMode`.
    pub total_lines: u64,
    /// Number of lines actually returned.
    pub returned_lines: u64,
    /// Byte length of the underlying file.
    pub byte_len: u64,
    /// True when `limit`/`offset` clipped the returned content.
    pub truncated: bool,
    /// True when the file appears to be binary (content is best-effort).
    pub binary: bool,
    /// True when this response was served from the warm file cache.
    pub cache_hit: bool,
    /// Whether the underlying file ends with a newline. Lets a caller
    /// reconstruct either line convention from one read.
    pub ends_with_newline: bool,
}

// ---------------------------------------------------------------------------
// write
// ---------------------------------------------------------------------------

/// How `write` puts bytes on disk. The two modes have genuinely different
/// filesystem semantics; see `docs/ARCHITECTURE.md`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    /// Crash-safe: write a sibling temp file, then `rename(2)` over the target.
    /// A reader never sees a partial file, but the target gets a **new inode**,
    /// so mode/owner/xattrs are those of the temp file and other hardlinks to
    /// the old inode keep the old content.
    #[default]
    Atomic,
    /// `open(O_TRUNC) + write` on the existing inode — the semantics of
    /// `fs.writeFile`. Preserves inode, mode, owner, xattrs and hardlinks, and
    /// a concurrent reader can observe a partially written file.
    InPlace,
}

/// Parameters for the `write` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteParams {
    /// Absolute path of the file to write.
    pub path: String,
    /// Full UTF-8 content to write.
    pub content: String,
    /// Create parent directories when they do not exist.
    #[serde(default = "default_true")]
    pub create_dirs: bool,
    /// How the bytes reach the disk. See [`WriteMode`].
    #[serde(default)]
    pub mode: WriteMode,
    /// When `path` is a symlink, write through to its target instead of
    /// replacing the link. Default true, matching `fs.writeFile`.
    #[serde(default = "default_true")]
    pub follow_symlinks: bool,
}

impl WriteParams {
    /// A default-mode write of `content` to `path`, creating parents.
    pub fn new(path: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            content: content.into(),
            create_dirs: true,
            mode: WriteMode::default(),
            follow_symlinks: true,
        }
    }
}

/// Result of the `write` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteResult {
    /// Number of bytes written.
    pub bytes_written: u64,
    /// True when the file already existed and was overwritten.
    pub existed: bool,
    /// The path actually written, after symlink resolution. Equals the request
    /// path unless a symlink was followed.
    pub path: String,
    /// True when `path` was a symlink and the write went through to its target.
    pub followed_symlink: bool,
}

// ---------------------------------------------------------------------------
// edit
// ---------------------------------------------------------------------------

/// Parameters for the single-replacement `edit` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditParams {
    /// Absolute path of the file to edit.
    pub path: String,
    /// Exact string to search for.
    pub old_string: String,
    /// Replacement string.
    pub new_string: String,
    /// Replace every occurrence instead of requiring a unique match.
    #[serde(default)]
    pub replace_all: bool,
}

/// Result of the single-replacement `edit` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    /// Number of occurrences replaced.
    pub replacements: u64,
    /// Byte length of the file after editing.
    pub byte_len: u64,
}

/// One targeted replacement inside an [`EditBatchParams`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditReplacement {
    /// Exact text to replace. Must be unique in the original file and must not
    /// overlap another edit's target.
    pub old_text: String,
    /// Replacement text.
    pub new_text: String,
}

/// How the batch `edit` tool treats a whitespace-only `oldText` — one whose
/// fuzzy-normalized form is empty while the text itself is not.
///
/// Such a target has no coordinates in normalized matching space, so anything
/// broader than exact whole-file replacement would silently weaken the
/// unique-target contract (occurrence counting cannot see it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhitespaceOnlyTargetPolicy {
    /// Reject the edit as invalid input — Hearth 0.1.0 behavior.
    #[default]
    Reject,
    /// Allow it only when the LF-normalized `oldText` equals the entire
    /// BOM-stripped, LF-normalized file content. Matching is exact, never
    /// normalized; a batch that also needs the normalized fallback is
    /// rejected; empty `oldText` stays invalid regardless.
    ExactFile,
}

/// Parameters for the batch `edit` tool: several disjoint replacements applied
/// atomically, each matched against the *original* file rather than
/// incrementally.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditBatchParams {
    /// Absolute path of the file to edit.
    pub path: String,
    /// At least one replacement.
    pub edits: Vec<EditReplacement>,
    /// Lines of context to keep around each change in the returned hunks.
    #[serde(default = "default_diff_context")]
    pub diff_context: u32,
    /// Skip diff computation entirely (hunks come back empty). Useful for a
    /// caller that only needs the file changed.
    #[serde(default)]
    pub skip_diff: bool,
    /// Also return the full post-edit content. Off by default so the common
    /// case does not ship a second copy of the file across the boundary.
    #[serde(default)]
    pub return_content: bool,
    /// Also return the exact pre-edit text (BOM and line endings intact),
    /// captured while the mutation lock is held. Off by default for the same
    /// reason as `return_content`.
    #[serde(default)]
    pub return_original_content: bool,
    /// How a whitespace-only `oldText` is treated. Defaults to rejection.
    #[serde(default)]
    pub whitespace_only_target_policy: WhitespaceOnlyTargetPolicy,
    /// How the bytes reach the disk. See [`WriteMode`].
    #[serde(default)]
    pub mode: WriteMode,
    /// When `path` is a symlink, edit its target instead of replacing the link.
    #[serde(default = "default_true")]
    pub follow_symlinks: bool,
}

impl EditBatchParams {
    /// A default-configuration batch edit.
    pub fn new(path: impl Into<String>, edits: Vec<EditReplacement>) -> Self {
        Self {
            path: path.into(),
            edits,
            diff_context: default_diff_context(),
            skip_diff: false,
            return_content: false,
            return_original_content: false,
            whitespace_only_target_policy: WhitespaceOnlyTargetPolicy::default(),
            mode: WriteMode::default(),
            follow_symlinks: true,
        }
    }
}

/// What one row of a [`DiffHunk`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffOp {
    /// Context: present in both the old and the new file.
    Equal,
    /// Present only in the new file.
    Insert,
    /// Present only in the old file.
    Delete,
}

/// One line of a [`DiffHunk`], without its line terminator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffRow {
    pub op: DiffOp,
    /// 1-based line number in the pre-edit content (`None` for inserts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_line: Option<u64>,
    /// 1-based line number in the post-edit content (`None` for deletes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_line: Option<u64>,
    pub text: String,
}

/// A contiguous changed region plus its surrounding context, in the shape a
/// unified patch or a line-numbered display diff is rendered from. Runs of
/// unchanged lines longer than twice the context split into separate hunks, so
/// the gap between `old_start + old_lines` and the next hunk's `old_start` is
/// exactly the number of unchanged lines a renderer elides.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    /// 1-based first line of this hunk in the pre-edit content.
    pub old_start: u64,
    /// Number of pre-edit lines covered.
    pub old_lines: u64,
    /// 1-based first line of this hunk in the post-edit content.
    pub new_start: u64,
    /// Number of post-edit lines covered.
    pub new_lines: u64,
    pub rows: Vec<DiffRow>,
}

/// Result of the batch `edit` tool.
///
/// Carries everything an adapter needs to render a display diff, a unified
/// patch, and a "first changed line" jump target — without re-reading the file
/// (which could observe a *different* state) and without reimplementing the
/// matching rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditBatchResult {
    /// The path actually written, after symlink resolution.
    pub path: String,
    /// Number of replacements applied (always `edits.len()`).
    pub replacements: u64,
    /// Byte length of the file after editing, including any BOM.
    pub byte_len: u64,
    /// True when at least one edit only matched after normalization.
    pub used_normalized_fallback: bool,
    /// True when the original file started with a UTF-8 BOM (preserved).
    pub had_bom: bool,
    /// True when the original file's line-ending convention was CRLF
    /// (preserved).
    pub crlf: bool,
    /// Line count of the pre-edit content (LF-normalized, BOM-stripped).
    pub old_line_count: u64,
    /// Line count of the post-edit content (LF-normalized, BOM-stripped).
    pub new_line_count: u64,
    /// 1-based line in the post-edit content where the first change appears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_changed_line: Option<u64>,
    /// The changed regions with context. Empty when `skipDiff` was set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<DiffHunk>,
    /// Full post-edit content, only when `returnContent` was set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Exact pre-edit text (BOM and line endings intact), only when
    /// `returnOriginalContent` was set. Captured under the same mutation lock
    /// as the write, so no writer going through this engine can have touched
    /// the file between this snapshot and the commit — writers outside the
    /// engine are not serialized by that lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_content: Option<String>,
}

// ---------------------------------------------------------------------------
// bash
// ---------------------------------------------------------------------------

/// How a command reaches the shell process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShellTransport {
    /// Appended as a final argv entry, e.g. `bash -c '<command>'`.
    #[default]
    Arg,
    /// Written to the shell's stdin, e.g. `bash -s`.
    Stdin,
}

/// The shell a `bash` call runs under. Configurable so an adapter can preserve
/// its own shell semantics instead of inheriting Hearth's default `/bin/sh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellSpec {
    /// Executable to spawn (e.g. `/bin/bash`).
    pub program: String,
    /// Arguments before the command, e.g. `["-c"]` or `["-s"]`.
    #[serde(default)]
    pub args: Vec<String>,
    /// How `command` is handed over. See [`ShellTransport`].
    #[serde(default)]
    pub transport: ShellTransport,
}

impl Default for ShellSpec {
    fn default() -> Self {
        Self {
            program: "/bin/sh".into(),
            args: vec!["-c".into()],
            transport: ShellTransport::Arg,
        }
    }
}

/// Which pipe a [`BashChunk`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BashChannel {
    Stdout,
    Stderr,
}

/// One streamed slice of command output.
///
/// `seq` is a single monotonic counter shared by both channels, so replaying
/// chunks in `seq` order reproduces the order Hearth observed the bytes in.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashChunk {
    pub seq: u64,
    pub channel: BashChannel,
    /// UTF-8 text. Multi-byte sequences are never split across chunks: an
    /// incomplete trailing sequence is held back until its continuation
    /// arrives, and invalid bytes are replaced.
    pub text: String,
}

/// Parameters for the `bash` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashParams {
    /// The command line to execute.
    pub command: String,
    /// Working directory. `None` uses the engine's default cwd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Hard timeout in milliseconds. `None` uses the engine default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Extra environment variables to set for this command only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<(String, String)>,
    /// Start from an empty environment instead of inheriting the engine's.
    /// Ignored in warm-shell mode, which always extends the pooled shell's
    /// environment.
    #[serde(default)]
    pub env_clear: bool,
    /// Shell to run under. `None` uses `/bin/sh -c`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellSpec>,
    /// Accumulate the full stdout/stderr into the result. A caller that only
    /// consumes the stream can turn this off to avoid holding the output twice.
    #[serde(default = "default_true")]
    pub collect_output: bool,
}

impl BashParams {
    /// A default-configuration command in the engine's cwd.
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            cwd: None,
            timeout_ms: None,
            env: Vec::new(),
            env_clear: false,
            shell: None,
            collect_output: true,
        }
    }
}

/// Result of the `bash` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashResult {
    /// Everything written to stdout. Empty when `collectOutput` was off.
    pub stdout: String,
    /// Everything written to stderr. Empty when `collectOutput` was off.
    pub stderr: String,
    /// Process exit code, or -1 when terminated by signal/timeout.
    pub exit_code: i32,
    /// The signal number that killed the process, when it was signalled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    /// True when the command was killed for exceeding `timeoutMs`.
    pub timed_out: bool,
    /// True when the command was killed because the caller cancelled. The call
    /// still returns the partial output rather than erroring, so a streaming
    /// caller keeps what it already rendered.
    pub aborted: bool,
    /// Wall-clock duration in microseconds.
    pub duration_us: u64,
    /// Number of chunks emitted to the stream callback. A streaming caller can
    /// assert it observed exactly this many.
    pub chunks: u64,
    /// True when stdout/stderr exceeded the engine's hard collection/streaming
    /// cap. Pipes were still drained, but bytes beyond the cap were discarded.
    #[serde(default)]
    pub output_truncated: bool,
}

// ---------------------------------------------------------------------------
// grep
// ---------------------------------------------------------------------------

/// Output shape for the `grep` tool, mirroring ripgrep's common modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GrepMode {
    /// Only the paths of files that contain at least one match (`rg -l`).
    #[default]
    FilesWithMatches,
    /// Every matching line with metadata (`rg` default).
    Content,
    /// Per-file match counts (`rg -c`).
    Count,
}

/// Parameters for the `grep` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrepParams {
    /// The regular expression (or literal, when `fixedStrings`).
    pub pattern: String,
    /// Root path to search. A file searches just that file.
    pub path: String,
    /// Output shape.
    #[serde(default)]
    pub mode: GrepMode,
    /// Restrict to paths matching these globs (e.g. `*.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub globs: Vec<String>,
    /// Case-insensitive matching.
    #[serde(default)]
    pub case_insensitive: bool,
    /// Smart case: case-insensitive unless the pattern has an uppercase letter.
    #[serde(default)]
    pub smart_case: bool,
    /// Treat `pattern` as a literal string, not a regex.
    #[serde(default)]
    pub fixed_strings: bool,
    /// Allow `.` to match newlines and the pattern to span lines.
    #[serde(default)]
    pub multiline: bool,
    /// Lines of context to include before each match (Content mode only).
    #[serde(default)]
    pub before_context: u32,
    /// Lines of context to include after each match (Content mode only).
    #[serde(default)]
    pub after_context: u32,
    /// Stop after this many matches **per file**. `None` is unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_count: Option<u64>,
    /// Stop after this many matches **across all files**. `None` uses the
    /// hard safety default of 100,000 matches.
    ///
    /// The kept matches are the first `maxTotalCount` in path order, which does
    /// not depend on how the parallel search happened to interleave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_count: Option<u64>,
    /// Search hidden files/directories.
    #[serde(default)]
    pub hidden: bool,
    /// Honor `.gitignore`/`.ignore` rules (default true).
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    /// Follow symbolic links while walking.
    #[serde(default)]
    pub follow_symlinks: bool,
}

impl Default for GrepParams {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            path: ".".into(),
            mode: GrepMode::default(),
            globs: Vec::new(),
            case_insensitive: false,
            smart_case: false,
            fixed_strings: false,
            multiline: false,
            before_context: 0,
            after_context: 0,
            max_count: None,
            max_total_count: None,
            hidden: false,
            respect_gitignore: true,
            follow_symlinks: false,
        }
    }
}

impl GrepParams {
    /// A default-configuration search for `pattern` under `path`.
    pub fn new(pattern: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            path: path.into(),
            ..Default::default()
        }
    }
}

/// A single matching line (Content mode).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrepLine {
    /// 1-based line number.
    pub line_number: u64,
    /// The line text (without trailing newline).
    pub text: String,
    /// True when this line is a match, false when it is context.
    pub is_match: bool,
}

/// Matches for one file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMatches {
    pub path: String,
    /// Number of matching lines in this file.
    pub match_count: u64,
    /// Matching (and context) lines — empty in FilesWithMatches/Count modes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<GrepLine>,
}

/// Result of the `grep` tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrepResult {
    /// Per-file results (order is deterministic: sorted by path).
    pub files: Vec<FileMatches>,
    /// Total matching lines across all returned files.
    pub total_matches: u64,
    /// Number of files attempted after filtering, including binary skips.
    pub files_searched: u64,
    /// True when the directory walk was served from the warm walk cache.
    pub walk_cache_hit: bool,
    /// True when `maxTotalCount` capped the result. More matches exist.
    pub limit_reached: bool,
    /// True when at least one selected file could not be searched completely.
    /// Intentionally skipped binary files do not make the search incomplete.
    #[serde(default)]
    pub incomplete: bool,
    /// The resolved search root, so a caller can relativize `files[].path`
    /// exactly the way it intends without re-resolving the request path.
    pub root: String,
    /// Whether `root` is a directory (a file root searches only that file).
    pub root_is_dir: bool,
}

// ---------------------------------------------------------------------------
// find
// ---------------------------------------------------------------------------

/// Parameters for pi-compatible glob discovery over a directory tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindParams {
    /// Glob pattern. Patterns without `/` match entry basenames; patterns with
    /// `/` use pi's absolute full-path transform.
    pub pattern: String,
    /// Directory root. Relative paths are resolved from the engine cwd.
    #[serde(default = "default_find_path")]
    pub path: String,
    /// Maximum number of paths retained. `None` uses 1000; zero is valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// Include hidden entries (default true, matching pi's `fd --hidden`).
    #[serde(default = "default_true")]
    pub hidden: bool,
    /// Honor Hearth's bounded root-local `.ignore`/`.rgignore` policy.
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    /// Follow symbolic links while walking.
    #[serde(default)]
    pub follow_symlinks: bool,
    /// Root-relative path globs removed before include matching and limits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_globs: Vec<String>,
}

impl Default for FindParams {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            path: default_find_path(),
            limit: None,
            hidden: true,
            respect_gitignore: true,
            follow_symlinks: false,
            exclude_globs: Vec::new(),
        }
    }
}

impl FindParams {
    /// A pi-compatible find rooted at the engine cwd.
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            ..Self::default()
        }
    }
}

/// Deterministic path-discovery result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    /// Search-root-relative POSIX paths. Directories end in `/`.
    pub paths: Vec<String>,
    /// Exact matches after exclusions and before result/output limits.
    pub total_matches: u64,
    /// True when the resident directory snapshot was reused.
    pub walk_cache_hit: bool,
    /// True when the requested/default count limit omitted a match.
    pub limit_reached: bool,
    /// True when pi's 50 KiB presentation budget was crossed. `paths` keeps
    /// the first complete crossing path so pi can detect and report truncation.
    pub output_limit_reached: bool,
    /// Absolute lexical root used for the walk-cache key.
    pub root: String,
}

// ---------------------------------------------------------------------------
// graph
// ---------------------------------------------------------------------------

/// Bounded depth-one graph-prefetch options.
///
/// This standalone serde contract is intentionally not a daemon request: it
/// is shared by in-process/native adapters without changing protocol framing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphPrefetchParams {
    /// Root that contains every admitted seed and resolved target.
    pub root: String,
    /// Explicit seed paths. Relative paths are resolved beneath `root`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Optional caller reduction of the native seed cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_seeds: Option<u64>,
    /// Optional caller reduction of imports examined for each seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_targets_per_seed: Option<u64>,
    /// Optional caller reduction of the unique resolved-target cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_targets: Option<u64>,
    /// Optional caller reduction of the native per-file byte cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_file_bytes: Option<u64>,
    /// Optional caller reduction of the native total-source byte cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_bytes: Option<u64>,
    /// Retained for graph-call option parity. Explicit paths are not filtered
    /// by hidden-name policy because prefetch never performs a walk.
    #[serde(default)]
    pub hidden: bool,
    /// Retained for graph-call option parity. Prefetch never discovers or
    /// parses ignore files; explicit/resolved paths remain eligible.
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    /// Permit explicit symlink components whose canonical targets stay under
    /// `root`. Canonical containment is enforced regardless of this flag.
    #[serde(default)]
    pub follow_symlinks: bool,
}

impl GraphPrefetchParams {
    /// Default bounded prefetch configuration for explicit `files`.
    pub fn new(root: impl Into<String>, files: Vec<String>) -> Self {
        Self {
            root: root.into(),
            files,
            max_seeds: None,
            max_targets_per_seed: None,
            max_targets: None,
            max_file_bytes: None,
            max_total_bytes: None,
            hidden: false,
            respect_gitignore: true,
            follow_symlinks: false,
        }
    }
}

/// Per-reason accounting for prefetch candidates that were not warmed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphPrefetchSkips {
    pub seed_limit: u64,
    pub duplicate_seeds: u64,
    pub duplicate_targets: u64,
    pub target_limit: u64,
    pub byte_limit: u64,
    pub external: u64,
    pub unresolved: u64,
    pub missing: u64,
    pub unsupported: u64,
    pub oversize: u64,
    pub root_escaping: u64,
    pub ignored: u64,
    pub symlink: u64,
    pub non_utf8: u64,
    pub io: u64,
}

/// Structured outcome from one bounded depth-one prefetch request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphPrefetchResult {
    pub root: String,
    pub seeds_requested: u64,
    pub seeds_processed: u64,
    pub seeds_indexed: u64,
    pub imports_examined: u64,
    pub targets_discovered: u64,
    pub targets_warmed: u64,
    pub source_bytes: u64,
    pub cache_hits: u64,
    pub graph_updates: u64,
    pub skips: GraphPrefetchSkips,
    pub truncated: bool,
}

/// Parameters for a code-graph query rooted at a file or directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphParams {
    /// Absolute root path to query.
    pub root: String,
    /// Graph operation to perform.
    pub op: GraphOp,
    /// Include hidden files when walking the root.
    #[serde(default)]
    pub hidden: bool,
    /// Honor `.gitignore`/`.ignore` rules (default true).
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    /// Follow symbolic links while walking.
    #[serde(default)]
    pub follow_symlinks: bool,
    /// Caller-supplied query view and revalidation set. Empty means a
    /// walk-derived universe. Dependency, reverse-dependency, and neighborhood
    /// traversal is confined to listed files. External dependency packages are
    /// not files and remain visible from listed importers. Excluding a file
    /// endpoint from a traversal downgrades the result to `Approximate`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Reuse window for the revalidation sweep, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_stale_ms: Option<u64>,
    /// Include [`GraphCoverage::basis`] entries. Off by default because the
    /// basis is unbounded on the wire.
    #[serde(default)]
    pub include_basis: bool,
}

impl GraphParams {
    /// A default-configuration graph operation under `root`.
    pub fn new(root: impl Into<String>, op: GraphOp) -> Self {
        Self {
            root: root.into(),
            op,
            hidden: false,
            respect_gitignore: true,
            follow_symlinks: false,
            files: Vec::new(),
            max_stale_ms: None,
            include_basis: false,
        }
    }
}

/// One of the eight operations exposed by the `graph` protocol surface.
///
/// This enum is externally tagged. In particular, [`GraphOp::Status`] travels
/// as the JSON string `"status"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphOp {
    /// List symbols extracted from one file.
    Symbols {
        /// Path of the file to inspect.
        path: String,
    },
    /// Return the nested symbol outline for one file.
    Outline {
        /// Path of the file to inspect.
        path: String,
    },
    /// Search indexed symbols by name.
    Search {
        /// Symbol search query.
        query: String,
        /// Maximum number of symbols to return.
        #[serde(default = "default_search_limit")]
        limit: u64,
    },
    /// Find definitions with an exact name.
    Definitions {
        /// Symbol name to find.
        name: String,
        /// Maximum number of definitions to return.
        #[serde(default = "default_search_limit")]
        limit: u64,
    },
    /// Traverse dependencies from one file.
    Deps {
        /// Path of the file to start from.
        path: String,
        /// Maximum traversal depth.
        #[serde(default = "default_graph_depth")]
        depth: u32,
    },
    /// Traverse reverse dependencies from one file.
    Rdeps {
        /// Path of the file to start from.
        path: String,
        /// Maximum traversal depth.
        #[serde(default = "default_graph_depth")]
        depth: u32,
        /// Verify reverse dependencies against the source universe.
        #[serde(default = "default_true")]
        verify: bool,
    },
    /// Traverse dependencies and reverse dependencies around one file.
    Neighborhood {
        /// Path of the file at the center.
        path: String,
        /// Maximum traversal depth.
        #[serde(default = "default_graph_depth")]
        depth: u32,
    },
    /// Return graph build and coverage status.
    Status,
}

/// Accuracy guarantee attached to graph answers and dependency edges.
///
/// Symbol kinds, edge kinds, and language identifiers deliberately remain
/// plain strings so future additions do not break old clients; only this
/// guarantee is a closed enum on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphGuarantee {
    /// Exact with respect to the verified snapshot identified by
    /// `basis`/`sweepAgeMs`. Reuse inside an explicitly accepted `maxStaleMs`
    /// window remains exact.
    Exact,
    /// Some part of the answer could not be established exactly.
    Approximate,
}

/// Metadata shared by every graph result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphMeta {
    /// Weakest guarantee across the whole answer.
    pub guarantee: GraphGuarantee,
    /// Absolute root used to build the graph universe.
    pub root: String,
    /// Number of files in the query universe.
    pub universe_files: u64,
    /// Number of successfully indexed files.
    pub indexed_files: u64,
    /// Number of files with unsupported languages.
    pub unsupported_files: u64,
    /// Number of files rejected for exceeding the size limit.
    pub oversize_files: u64,
    /// Number of files checked during this revalidation.
    pub revalidated_files: u64,
    /// Number of files reindexed during this revalidation.
    pub reindexed_files: u64,
    /// Whether this answer performed a revalidation sweep.
    pub swept: bool,
    /// Age of the verified sweep snapshot in milliseconds.
    pub sweep_age_ms: u64,
    /// Whether the universe walk came from the walk cache.
    pub walk_cache_hit: bool,
    /// Whether the rdeps repair pass stopped at its per-query repair cap or
    /// the bounded grep candidate set overflowed, leaving hits unexamined.
    #[serde(default)]
    pub repair_truncated: bool,
}

/// One symbol extracted from a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSymbol {
    /// Symbol name as written in the source.
    pub name: String,
    /// Frozen lowercase kind vocabulary: `function`, `method`, `class`,
    /// `interface`, `module`, `macro`, `constant`, `type`, `field`,
    /// `property`, or `heading`. Kinds travel as plain strings so future
    /// additions do not break old clients.
    pub kind: String,
    /// Absolute path of the containing file.
    pub path: String,
    /// Stable node identifier in the form
    /// `"{root-relative path}@{xxh3 16-digit lowercase hex}"`. The relative
    /// path may itself contain `@`, so clients must split on the last `@`
    /// (`rsplit`).
    pub node_id: String,
    /// 1-based source line.
    pub line: u64,
    /// 0-based character column.
    pub column: u64,
    /// Optional 1-based final source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u64>,
    /// Optional 0-based final character column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u64>,
    /// Optional 0-based first byte of the definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_byte: Option<u64>,
    /// Optional exclusive final byte of the definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_byte: Option<u64>,
    /// Nesting depth within the file outline.
    pub depth: u32,
}

/// One file node in the module graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    /// Absolute path of the file.
    pub path: String,
    /// Stable node identifier in the form
    /// `"{path prefix}@{xxh3 16-digit lowercase hex}"`. For an indexed node,
    /// the prefix is the root-relative path and the hash is the xxh3 of the
    /// file content. A stub node (`indexed == false`) whose content hash is
    /// unknown uses the sentinel `0000000000000000` and has path-based rather
    /// than content-based identity. A node outside the root uses its absolute
    /// path as the prefix. The prefix may itself contain `@`, so clients must
    /// split on the last `@` (`rsplit`).
    pub node_id: String,
    /// Frozen lowercase language vocabulary: `rust`, `typescript`, `tsx`,
    /// `javascript`, `jsx`, `go`, `python`, `ruby`, `c`, `cpp`, `java`,
    /// `csharp`, `zig`, `bash`, `haskell`, `lua`, `php`, `swift`, or
    /// `markdown`. Languages travel as plain strings so future additions do
    /// not break old clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Whether the file has been indexed rather than represented by a stub.
    pub indexed: bool,
}

/// One resolved dependency edge in the module graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDepEdge {
    /// Absolute path of the importing file, joinable to [`GraphNode::path`];
    /// this is not a node identifier.
    pub from: String,
    /// Node identifier of the importing file, using exactly the same
    /// path-prefix and content-hash convention as [`GraphNode::node_id`].
    pub from_node_id: String,
    /// Absolute path of the resolved target file, or the bare package name
    /// when the target is an external package.
    pub to: String,
    /// Node identifier of a workspace-file target, using exactly the same
    /// convention as [`GraphNode::node_id`]. External packages have no file
    /// node and omit this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_node_id: Option<String>,
    /// Frozen lowercase target vocabulary: `path` or `external`.
    pub to_kind: String,
    /// Literal or syntax-normalized import specifier.
    pub specifier: String,
    /// Lowercase edge vocabulary: `import`, `reexport`, `dynamic`,
    /// `require`, `tsrequire`, `use`, `mod`, `include`, or `source`. Edge kinds travel as plain
    /// strings so future additions do not break old clients.
    pub kind: String,
    /// 1-based source line containing the dependency.
    pub line: u64,
    /// Accuracy guarantee for this edge.
    pub guarantee: GraphGuarantee,
}

/// One import that could not be resolved to a graph node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphUnresolvedImport {
    /// Literal or syntax-normalized import specifier.
    pub specifier: String,
    /// 1-based source line containing the import.
    pub line: u64,
    /// Human-readable reason resolution failed.
    pub reason: String,
}

/// One reverse-dependency entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRdepEntry {
    /// Importing file node.
    pub node: GraphNode,
    /// Import specifier when one is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specifier: Option<String>,
    /// 1-based source line containing the import.
    pub line: u64,
    /// Accuracy guarantee for this reverse dependency.
    pub guarantee: GraphGuarantee,
}

/// Wire form of one basis entry. contentHashHex is the u64 xxh3 hash as
/// EXACTLY 16 lowercase zero-padded hex digits (never a number: i64 casts turn
/// high-bit hashes negative and break comparison with node-id hex on the JS side).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphBasisEntry {
    /// Absolute path of the verified file.
    pub path: String,
    /// The file's u64 xxh3 content hash as exactly 16 lowercase, zero-padded
    /// hexadecimal digits.
    pub content_hash_hex: String,
}

/// Coverage of files used to produce a graph answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCoverage {
    /// Number of analyzed files.
    pub analyzed: u64,
    /// Number of unresolved stub nodes.
    pub stubs: u64,
    /// Verified file/hash pairs, included only when requested.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub basis: Vec<GraphBasisEntry>,
}

/// Result of a [`GraphOp::Symbols`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSymbolsResult {
    /// Absolute path of the inspected file.
    pub path: String,
    /// Node identifier for the inspected file.
    pub node_id: String,
    /// Symbols extracted from the file.
    pub symbols: Vec<GraphSymbol>,
    /// Whether the per-file symbol cap truncated the result.
    pub truncated: bool,
}

/// Result of a [`GraphOp::Outline`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphOutlineResult {
    /// Absolute path of the inspected file.
    pub path: String,
    /// Node identifier for the inspected file.
    pub node_id: String,
    /// Symbols in source and nesting order.
    pub symbols: Vec<GraphSymbol>,
    /// Whether the per-file symbol cap truncated the result.
    pub truncated: bool,
}

/// Result of a [`GraphOp::Search`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSearchResult {
    /// Matching symbols in score order.
    pub symbols: Vec<GraphSymbol>,
    /// Whether more matching symbols exist beyond the requested limit.
    pub limit_reached: bool,
}

/// Result of a [`GraphOp::Definitions`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDefinitionsResult {
    /// Matching definitions in jump-priority order.
    pub symbols: Vec<GraphSymbol>,
    /// Whether more definitions exist beyond the requested limit.
    pub limit_reached: bool,
}

/// Result of a [`GraphOp::Deps`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDepsResult {
    /// Node whose dependencies were queried.
    pub node: GraphNode,
    /// Resolved dependency edges.
    pub edges: Vec<GraphDepEdge>,
    /// Imports that could not be resolved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<GraphUnresolvedImport>,
    /// Coverage used to determine this result.
    pub coverage: GraphCoverage,
}

/// Result of a [`GraphOp::Rdeps`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRdepsResult {
    /// Node whose reverse dependencies were queried.
    pub node: GraphNode,
    /// Files that import the queried node.
    pub importers: Vec<GraphRdepEntry>,
    /// Whether reverse dependencies were verified against the source universe.
    pub verified: bool,
    /// Coverage used to determine this result.
    pub coverage: GraphCoverage,
}

/// Result of a [`GraphOp::Neighborhood`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNeighborhoodResult {
    /// Node at the center of the neighborhood.
    pub center: GraphNode,
    /// Nodes reached within the requested depth.
    pub nodes: Vec<GraphNode>,
    /// Dependency edges between the returned nodes.
    pub edges: Vec<GraphDepEdge>,
    /// Coverage used to determine this result.
    pub coverage: GraphCoverage,
}

/// Per-language counts in graph status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLanguageStatus {
    /// Plain-string language identifier from the frozen
    /// [`GraphNode::language`] vocabulary.
    pub language: String,
    /// Number of files indexed for this language.
    pub files: u64,
    /// Number of symbols indexed for this language.
    pub symbols: u64,
}

/// Result of a [`GraphOp::Status`] query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphStatusResult {
    /// Whether the graph has completed its initial build.
    pub built: bool,
    /// Whether a build or sweep was in flight when this status was read, so
    /// the counters below may lag the in-progress work.
    #[serde(default)]
    pub building: bool,
    /// Number of files in the graph universe.
    pub universe_files: u64,
    /// Number of successfully indexed files.
    pub indexed_files: u64,
    /// Number of files with unsupported languages.
    pub unsupported_files: u64,
    /// Number of files rejected for exceeding the size limit.
    pub oversize_files: u64,
    /// Number of files waiting to be indexed.
    pub pending_files: u64,
    /// Number of indexed files known to be stale.
    pub stale_files: u64,
    /// Number of files that failed to index.
    pub failed_files: u64,
    /// Total number of indexed symbols.
    pub symbols: u64,
    /// Total number of dependency edges.
    pub edges: u64,
    /// Number of weakly connected components.
    pub components: u64,
    /// Per-language file and symbol counts.
    pub languages: Vec<GraphLanguageStatus>,
    /// Age of the last completed sweep in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sweep_ms_ago: Option<u64>,
    /// Duration of the initial build in microseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_duration_us: Option<u64>,
}

/// Complete graph response with freshness metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphResult {
    /// Freshness and coverage metadata for the answer.
    pub meta: GraphMeta,
    /// Operation-specific output.
    pub output: GraphOutput,
}

/// Operation-specific payload returned by a graph query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphOutput {
    /// Symbols extracted from one file.
    Symbols(GraphSymbolsResult),
    /// Nested symbol outline for one file.
    Outline(GraphOutlineResult),
    /// Symbol search matches.
    Search(GraphSearchResult),
    /// Exact-name definition matches.
    Definitions(GraphDefinitionsResult),
    /// Forward dependency traversal.
    Deps(GraphDepsResult),
    /// Reverse dependency traversal.
    Rdeps(GraphRdepsResult),
    /// Bidirectional neighborhood traversal.
    Neighborhood(GraphNeighborhoodResult),
    /// Graph build and coverage status.
    Status(GraphStatusResult),
}

/// Formats a u64 content hash the way the wire contract requires:
/// exactly 16 lowercase, zero-padded hex digits.
pub fn content_hash_hex(hash: u64) -> String {
    format!("{hash:016x}")
}

// ---------------------------------------------------------------------------
// cache invalidation
// ---------------------------------------------------------------------------

/// Which caches an invalidation request should drop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CacheScope {
    /// The cached file contents only.
    Files,
    /// The cached directory walks only.
    Walks,
    /// Both.
    #[default]
    All,
}

/// Parameters for an explicit cache invalidation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvalidateParams {
    /// Path to invalidate. A file drops just that entry; a directory drops
    /// every cached entry under it.
    pub path: String,
    /// Invalidate everything under `path` rather than just `path` itself.
    #[serde(default)]
    pub recursive: bool,
    /// Which caches to touch.
    #[serde(default)]
    pub scope: CacheScope,
}

/// How much an invalidation actually dropped.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvalidateResult {
    /// Number of file-cache entries removed.
    pub files_invalidated: u64,
    /// Number of walk-cache entries removed.
    pub walks_invalidated: u64,
}

// ---------------------------------------------------------------------------
// Envelope for the daemon transport
// ---------------------------------------------------------------------------

/// Current daemon transport contract. A client negotiates this before sending
/// an operation, so incompatible peers fail before mutation or FD transfer.
pub const PROTOCOL_VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolHello {
    pub version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolAck {
    pub version: u32,
}

/// A request sent to the resident daemon.
///
/// Externally tagged (the default) so it round-trips cleanly through msgpack —
/// `rmp-serde` does not handle internally-tagged enums reliably.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    /// Must be the first request on every daemon connection.
    Hello(ProtocolHello),
    Read(ReadParams),
    Write(WriteParams),
    Edit(EditParams),
    EditBatch(EditBatchParams),
    Bash(BashParams),
    Grep(GrepParams),
    Find(FindParams),
    Invalidate(InvalidateParams),
    /// Drop every cached file and walk.
    ClearCaches,
    /// Health check.
    Ping,
    /// Return the profiler report as text.
    Stats,
    /// Ask the daemon to shut down gracefully.
    Shutdown,
    /// Run a code-graph query.
    Graph(GraphParams),
}

/// A response returned by the resident daemon. Externally tagged (see [`Request`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Response {
    Hello(ProtocolAck),
    Read(ReadResult),
    Write(WriteResult),
    Edit(EditResult),
    EditBatch(EditBatchResult),
    Bash(BashResult),
    Grep(GrepResult),
    Find(FindResult),
    Invalidate(InvalidateResult),
    Pong,
    Stats(String),
    ShuttingDown,
    /// The `read` content was streamed straight to a client-passed stdout fd
    /// (via SCM_RIGHTS), bypassing payload serialization. Carries only metadata.
    Streamed(StreamedResult),
    Error(ToolError),
    /// Return a code-graph query result.
    Graph(GraphResult),
}

/// Metadata for a zero-copy streamed response (content already written to the
/// client's fd).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamedResult {
    pub bytes_written: u64,
    pub total_lines: u64,
}

fn default_true() -> bool {
    true
}

fn default_find_path() -> String {
    ".".into()
}

fn default_search_limit() -> u64 {
    200
}

fn default_graph_depth() -> u32 {
    1
}

/// pi 0.80.7 renders both its display diff and its unified patch with four
/// lines of context; matching that default means an adapter never has to ask
/// for a second, differently-shaped diff.
fn default_diff_context() -> u32 {
    4
}
