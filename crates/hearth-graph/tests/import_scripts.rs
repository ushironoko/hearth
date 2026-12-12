#![cfg(feature = "bundled-languages")]

use hearth_graph::{ImportKind, LanguageRegistry, ParserPool, analyze_source};

fn assert_imports(path: &str, source: &str, expected: &[(ImportKind, &str, u32, &str)]) {
    let registry = LanguageRegistry::bundled();
    let mut pool = ParserPool::new(&registry);
    let analysis = analyze_source(source, path, 0, &mut pool);
    let actual: Vec<_> = analysis
        .imports
        .iter()
        .map(|import| {
            let (start, end) = import.span;
            (
                import.kind,
                import.specifier.as_str(),
                import.line,
                &source[start as usize..end as usize],
            )
        })
        .collect();
    assert_eq!(actual, expected, "{path}");
}

#[test]
fn ruby_extracts_only_bare_literal_requires() {
    let source = r#"# require 'ignored'
require 'json'
require_relative(
  "lib/helper"
)
require %q(set)
loader.require('other')
self.require_relative 'other'
require name
require "lib/#{name}"
require_relative 'prefix/' + name
require 'a' 'b'
require('a', 'b')
"#;
    assert_imports(
        "main.rb",
        source,
        &[
            (ImportKind::RubyRequire, "json", 2, "'json'"),
            (ImportKind::RubyRelative, "lib/helper", 4, "\"lib/helper\""),
            (ImportKind::RubyRequire, "set", 6, "%q(set)"),
        ],
    );
}

#[test]
fn shell_extracts_only_literal_source_paths_including_zsh() {
    let source = r#"# source ignored.sh
source ./lib.sh "$1"
. 'my env.sh'
source "../env.sh"
echo source fake.sh
source "$ROOT/file.sh"
. ${dir}/file.sh
source "$(find_script)"
source ./dir/"file.sh"
source ./plugins/*.sh
"#;
    for path in ["init.sh", "init.bash", "init.zsh"] {
        assert_imports(
            path,
            source,
            &[
                (ImportKind::ShellSource, "./lib.sh", 2, "./lib.sh"),
                (ImportKind::ShellSource, "my env.sh", 3, "'my env.sh'"),
                (ImportKind::ShellSource, "../env.sh", 4, "\"../env.sh\""),
            ],
        );
    }
}

#[test]
fn php_normalizes_only_simple_dir_joins_and_anchors_the_literal() {
    let source = r#"<?php
// include 'ignored.php';
include 'a.php';
include_once("b.php");
require /* comment */ __DIR__ . '/lib/c.php';
require_once(__DIR__ .
    "/d.php");
$loader->require('other.php');
include $file;
require "lib/$name.php";
include 'prefix/' . 'other.php';
require __DIR__ . "/$name.php";
require __DIR__ . '/lib/' . $file;
include __DIR__ . 'suffix.php';
"#;
    assert_imports(
        "index.php",
        source,
        &[
            (ImportKind::PhpInclude, "a.php", 3, "'a.php'"),
            (ImportKind::PhpInclude, "b.php", 4, "\"b.php\""),
            (ImportKind::PhpInclude, "./lib/c.php", 5, "'/lib/c.php'"),
            (ImportKind::PhpInclude, "./d.php", 7, "\"/d.php\""),
        ],
    );
}

#[test]
fn lua_extracts_literal_modules_with_or_without_parentheses() {
    let source = r#"-- require 'ignored'
local a = require("app.util")
local b = require 'config'
local c = require [[lib.tools]]
loader.require('other')
loader:require('other')
require(name)
require('lib.' .. name)
require('a', 'b')
"#;
    assert_imports(
        "init.lua",
        source,
        &[
            (ImportKind::LuaRequire, "app.util", 2, "\"app.util\""),
            (ImportKind::LuaRequire, "config", 3, "'config'"),
            (ImportKind::LuaRequire, "lib.tools", 4, "[[lib.tools]]"),
        ],
    );
}

#[test]
fn zig_extracts_only_literal_import_builtins() {
    let source = r#"// @import("ignored")
const std = @import("std");
const foo = @import(
    // relative file
    "lib/foo.zig",
).Foo;
const other = loader.import("other");
const data = @embedFile("data.txt");
const dynamic = @import(name);
const joined = @import("lib/" ++ name);
"#;
    assert_imports(
        "main.zig",
        source,
        &[
            (ImportKind::ZigImport, "std", 2, "\"std\""),
            (ImportKind::ZigImport, "lib/foo.zig", 5, "\"lib/foo.zig\""),
        ],
    );
}
