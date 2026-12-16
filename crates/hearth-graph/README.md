# hearth-graph

`hearth-graph` is a standalone Rust library for tree-sitter symbol extraction,
incremental symbol indexing, import analysis, and module-graph queries. It has
no global engine state and does not require Hearth's cache or transport crates.
Hosts own the language registry, source loading, cancellation, and concurrency
policy.

## Capabilities

- injectable [`LanguageRegistry`](https://docs.rs/hearth-graph/latest/hearth_graph/struct.LanguageRegistry.html)
  with an optional bundled grammar set
- one-pass symbol and import analysis over tree-sitter parse trees
- Vue 3 SFC analysis through JavaScript, TypeScript, JSX, and TSX script injections
- incremental `SymbolIndex` search and definition lookup
- incremental `ModuleGraph` dependency, reverse-dependency, and neighborhood
  queries with `Exact` or `Approximate` guarantees
- JavaScript/TypeScript resolution through `oxc_resolver`
- best-effort Rust module resolution and local dependency resolution for
  C, C++, Python, Ruby, Java, Haskell, Zig, shell scripts, Lua, and PHP
- cancellation-aware parallel index construction through a host-provided
  `SourceLoader`

Vue support covers inline JavaScript, TypeScript, JSX, and TSX `<script>`
blocks. External `src` scripts and custom non-JavaScript block languages are
not currently modeled.

## Quick start

```rust
use hearth_graph::{LanguageRegistry, ParserPool, extract_symbols};

let registry = LanguageRegistry::bundled();
let mut parsers = ParserPool::new(&registry);
let symbols = extract_symbols(
    "fn main() { println!(\"hello\"); }\n",
    "src/main.rs",
    &mut parsers,
);

assert!(symbols.iter().any(|symbol| symbol.name == "main"));
```

The default feature set includes the bundled languages, filesystem loader, and
all three resolver implementations. A host can disable defaults and inject its own
grammar:

```rust
use hearth_graph::{LanguageRegistry, LanguageSpec};

# fn register(language: tree_sitter::Language) {
let mut registry = LanguageRegistry::empty();
registry.register(
    LanguageSpec::new("custom", language, ["custom"])
        .with_tags_query("(function_definition name: (identifier) @name) @definition.function"),
);
# }
```

## Features

| Feature | Enabled by default | Purpose |
| --- | --- | --- |
| `bundled-languages` | yes | Bundled grammars, symbol queries, import extractors, and Vue 3 SFC script injections |
| `fs` | yes | `FsLoader` implementation for direct filesystem indexing |
| `resolve-js` | yes | JavaScript and TypeScript resolution through `oxc_resolver` |
| `resolve-rust` | yes | Best-effort Rust module resolution |
| `resolve-local` | yes | Best-effort local file and module resolution |

`resolve-rust` deliberately reports partial completeness. Exact Rust resolution
requires Cargo target metadata and a module declaration tree that can model
`cfg`, `#[path]`, macros, and inline modules.

### Local dependency resolution

Use `ResolverSet { local: Some(local_resolver(absolute_root)), ..Default::default() }`
for these languages. Hearth's built-in graph adapter enables it automatically.
The resolver probes a bounded set of paths without scanning directories or
running build tools. All outcomes are `Partial`, including files with no
recognized imports. Dynamic expressions, runtime search paths, build flags and
package-manager configuration are not evaluated.

| Extensions | Static references | Candidate locations |
| --- | --- | --- |
| `.c` `.h` `.cpp` `.cc` `.cxx` `.hpp` `.hxx` | `#include "..."`, `#include <...>` | Importer's directory (quoted only), `include/`, project root |
| `.py` | `import`, `from … import …`, aliases and relative modules | Packages (`__init__.py`) and `.py` files under root, `src/`, or importer; relative dots select the base directory |
| `.rb` `.rake` `.gemspec` | `require`, `require_relative` | `lib/`, root and importer, or just importer for relative paths; optional `.rb` |
| `.java` | Single-type and explicit static imports, not wildcards | `src/main/java/`, `src/test/java/`, `src/`, root |
| `.hs` `.lhs` | Module imports, including `qualified` | `.hs` and `.lhs` under `src/`, root or importer |
| `.zig` | `@import` | Relative `.zig` files; named modules are external |
| `.sh` `.bash` `.zsh` | `source`, `.` | Importer's directory |
| `.lua` | `require` | `<module>.lua` or `<module>/init.lua` under root or importer |
| `.php` | `include`, `require`, `_once` variants, simple `__DIR__` joins | Importer's directory |

A Python `from` import emits a normalized specifier for each member and tries
that submodule before its parent. Import spans still point at the original
source. Missing local files remain unresolved; module names without a local
match are treated as external.

Resolver config reads use no-follow opens and opened-handle validation on Unix
and Windows. Targets without a secure no-follow primitive fail closed instead
of reading resolver configuration through a potentially redirected path.

## Versioning and MSRV

The minimum supported Rust version is **1.95**. The crate is currently in the
`0.4` series; public APIs may evolve between minor releases. Pin an exact
version when integrating a compatibility facade.

When upgrading from 0.3, add `local: None` to existing `ResolverSet` literals
or configure `local_resolver` as shown above. Update exhaustive matches on
`ImportKind` to handle the new local import variants.

The detailed cache adapter, freshness model, and graph guarantees used by the
Hearth tools are documented in the
[Hearth architecture guide](https://github.com/ushironoko/hearth/blob/main/docs/ARCHITECTURE.md#graph).

## License

MIT
