//! Import extraction types and per-language extractors.
//!
//! [`ImportSpec`]: crate::lang::ImportSpec

use compact_str::CompactString;

pub(crate) mod js;
#[cfg(feature = "bundled-languages")]
pub(crate) mod modules;
#[cfg(feature = "bundled-languages")]
pub(crate) mod rust;
#[cfg(feature = "bundled-languages")]
pub(crate) mod scripts;

/// Visit named nodes in source order without recursion or per-node allocations.
#[cfg(feature = "bundled-languages")]
fn visit(tree: &tree_sitter::Tree, mut f: impl FnMut(tree_sitter::Node<'_>)) {
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if node.is_named() {
            f(node);
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

#[cfg(feature = "bundled-languages")]
fn raw(node: tree_sitter::Node<'_>, specifier: &str, kind: ImportKind) -> RawImport {
    // analyze_source rejects input whose byte offsets cannot fit in u32.
    RawImport {
        specifier: specifier.into(),
        kind,
        line: (node.start_position().row + 1) as u32,
        span: (node.start_byte() as u32, node.end_byte() as u32),
    }
}

/// How an import reference appears in source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImportKind {
    /// `import ... from "x"`.
    EsStatic,
    /// `export ... from "x"`.
    EsReexport,
    /// `import("x")` with a literal specifier.
    EsDynamic,
    /// `require("x")`.
    CommonJs,
    /// TypeScript `import x = require("x")`.
    TsImportRequire,
    /// Rust `use` path, flattened to one leaf per import. The specifier is
    /// the normalized leaf path (`a::b::c`), not the byte-for-byte source
    /// text — grouped and aliased use-trees have no single as-written form
    /// per leaf.
    RustUse,
    /// Rust `mod name;` without a body.
    RustMod,
    /// C or C++ quoted header.
    CInclude,
    /// C or C++ angle-bracket header.
    CSystemInclude,
    /// Python module import.
    PythonImport,
    /// Python `from` import, normalized to a module and member path.
    PythonFrom,
    /// Haskell module import.
    HaskellImport,
    /// Java type import or declaring type of a static import.
    JavaImport,
    /// Ruby `require`.
    RubyRequire,
    /// Ruby `require_relative`.
    RubyRelative,
    /// Shell `source` or `.`.
    ShellSource,
    /// PHP `include`, `require`, or their `_once` forms.
    PhpInclude,
    /// Lua `require`.
    LuaRequire,
    /// Zig `@import`.
    ZigImport,
}

/// One import extracted from a file, normalized when required by its syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImport {
    /// Literal path or normalized module specifier.
    pub specifier: CompactString,
    /// Syntactic form the import took.
    pub kind: ImportKind,
    /// 1-based line of the specifier.
    pub line: u32,
    /// Byte range of the specifier — the grep-backstop anchor.
    pub span: (u32, u32),
}
