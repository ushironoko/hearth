#![cfg(feature = "bundled-languages")]

use hearth_graph::{ImportKind, LanguageRegistry, ParserPool, RawImport, analyze_source};

fn imports(source: &str, path: &str) -> Vec<RawImport> {
    let registry = LanguageRegistry::bundled();
    let mut pool = ParserPool::new(&registry);
    analyze_source(source, path, 0, &mut pool).imports
}

fn assert_imports(source: &str, path: &str, expected: &[(&str, ImportKind, u32, &str)]) {
    let imports = imports(source, path);
    let actual: Vec<_> = imports
        .iter()
        .map(|import| {
            let (start, end) = import.span;
            (
                import.specifier.as_str(),
                import.kind,
                import.line,
                &source[start as usize..end as usize],
            )
        })
        .collect();
    assert_eq!(actual, expected, "{path}");
}

#[test]
fn python_expands_aliases_and_relative_imports_at_the_original_names() {
    use ImportKind::{PythonFrom, PythonImport};

    let source = r#"from __future__ import annotations
import a, b.c as alias
from .pkg import mod as m, another
from . import sibling
from .. import parent
from ..pkg.sub import (
    first,  # import ignored
    second as local,
)
from a import *
from some . package import member
text = "from fake import name"
__import__("dynamic")
"#;
    assert_imports(
        source,
        "pkg/example.py",
        &[
            ("__future__.annotations", PythonFrom, 1, "annotations"),
            ("a", PythonImport, 2, "a"),
            ("b.c", PythonImport, 2, "b.c"),
            (".pkg.mod", PythonFrom, 3, "mod"),
            (".pkg.another", PythonFrom, 3, "another"),
            (".sibling", PythonFrom, 4, "sibling"),
            ("..parent", PythonFrom, 5, "parent"),
            ("..pkg.sub.first", PythonFrom, 7, "first"),
            ("..pkg.sub.second", PythonFrom, 8, "second"),
            ("a", PythonImport, 10, "a"),
            ("some.package.member", PythonFrom, 11, "member"),
        ],
    );
}

#[test]
fn python_bounds_repeated_prefixes_without_losing_later_plain_imports() {
    let prefix = "a".repeat(4096);
    let names = "x,".repeat(2048);
    let source = format!("from {prefix} import ({names})\nimport tail\n");
    let imports = imports(&source, "example.py");
    assert_eq!(imports[0].specifier, format!("{prefix}.x"));
    // At most 64 source lengths of repeated prefixes plus the original names.
    assert!(imports.iter().map(|i| i.specifier.len()).sum::<usize>() <= 65 * source.len());
    assert_eq!(imports.last().unwrap().specifier, "tail");
}

#[test]
fn haskell_imports_use_the_module_not_the_alias_or_import_list() {
    use ImportKind::HaskellImport;

    let source = r#"module Main where
-- import Fake
import qualified Data.Map.Strict as Map
import Data.List (sort)
import Local hiding (name)
main = print "import Ignored"
"#;
    assert_imports(
        source,
        "Main.hs",
        &[
            ("Data.Map.Strict", HaskellImport, 3, "Data.Map.Strict"),
            ("Data.List", HaskellImport, 4, "Data.List"),
            ("Local", HaskellImport, 5, "Local"),
        ],
    );
}

#[test]
fn java_keeps_single_types_and_static_owners_but_not_wildcards() {
    use ImportKind::JavaImport;

    let source = r#"package app;
// import ignored.Type;
import org.example.Model;
import static org.example.Tools.make;
import org.example.*;
import static org.example.Other.*;
import /* static */ org. /* ignored */ example.View;
class Example { String text = "import ignored.Other;"; }
"#;
    assert_imports(
        source,
        "Example.java",
        &[
            ("org.example.Model", JavaImport, 3, "org.example.Model"),
            ("org.example.Tools", JavaImport, 4, "org.example.Tools"),
            (
                "org.example.View",
                JavaImport,
                7,
                "org. /* ignored */ example.View",
            ),
        ],
    );
}

#[test]
fn c_and_cpp_keep_delimited_header_spans_and_ignore_macro_includes() {
    use ImportKind::{CInclude, CSystemInclude};

    let source = r##"// #include "ignored.h"
#include "local/thing.h"
# include <sys/types.h>
#define HEADER "macro.h"
#include HEADER
#include PICK("ignored.h")
const char *s = "#include <ignored.h>";
"##;
    for path in ["main.c", "main.cpp"] {
        assert_imports(
            source,
            path,
            &[
                ("local/thing.h", CInclude, 2, "\"local/thing.h\""),
                ("sys/types.h", CSystemInclude, 3, "<sys/types.h>"),
            ],
        );
    }
}
