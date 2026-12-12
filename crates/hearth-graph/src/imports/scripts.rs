use tree_sitter::{Node, Tree};

use super::{ImportKind, RawImport, raw, visit};

fn collect(tree: &Tree, extract: impl Fn(Node<'_>) -> Option<RawImport>) -> Vec<RawImport> {
    let mut imports = Vec::new();
    visit(tree, |node| {
        if let Some(import) = extract(node) {
            imports.push(import);
        }
    });
    imports
}

fn only_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let mut children = node.named_children(&mut cursor).filter(|n| !n.is_extra());
    let child = children.next()?;
    children.next().is_none().then_some(child)
}

fn quoted<'a>(source: &'a str, node: Node<'_>) -> Option<&'a str> {
    if !matches!(node.kind(), "string" | "encapsed_string") || node.has_error() {
        return None;
    }
    // Reject interpolations and substitutions, preserving literal escapes as written.
    if node
        .named_children(&mut node.walk())
        .any(|child| !matches!(child.kind(), "string_content" | "escape_sequence"))
    {
        return None;
    }
    // Delimiters may be wider than one byte, e.g. Ruby %q(...) or Lua [[...]].
    let start = node.child(0)?.end_byte();
    let end = node.child(node.child_count() as u32 - 1)?.start_byte();
    source.get(start..end)
}

fn literal_import(source: &str, args: Node<'_>, kind: ImportKind) -> Option<RawImport> {
    let literal = only_child(args)?;
    Some(raw(literal, quoted(source, literal)?, kind))
}

pub(crate) fn ruby(source: &str, tree: &Tree) -> Vec<RawImport> {
    collect(tree, |node| {
        if node.kind() != "call" || node.child_by_field_name("receiver").is_some() {
            return None;
        }
        let method = node.child_by_field_name("method")?;
        let kind = match &source[method.byte_range()] {
            "require" => ImportKind::RubyRequire,
            "require_relative" => ImportKind::RubyRelative,
            _ => return None,
        };
        literal_import(source, node.child_by_field_name("arguments")?, kind)
    })
}

pub(crate) fn bash(source: &str, tree: &Tree) -> Vec<RawImport> {
    collect(tree, |node| {
        if node.kind() != "command" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        if !matches!(&source[name.byte_range()], "source" | ".") {
            return None;
        }
        // Further arguments are positional parameters for the sourced script.
        let path = node.child_by_field_name("argument")?;
        let text = &source[path.byte_range()];
        let specifier = match path.kind() {
            "word" if !text.starts_with('~') && !text.contains(['*', '?', '[']) => text,
            "raw_string" => text.strip_prefix('\'')?.strip_suffix('\'')?,
            "string" => quoted(source, path)?,
            _ => return None,
        };
        Some(raw(path, specifier, ImportKind::ShellSource))
    })
}

pub(crate) fn php(source: &str, tree: &Tree) -> Vec<RawImport> {
    collect(tree, |node| {
        if !matches!(
            node.kind(),
            "include_expression"
                | "include_once_expression"
                | "require_expression"
                | "require_once_expression"
        ) {
            return None;
        }
        let mut expr = only_child(node)?;
        while expr.kind() == "parenthesized_expression" {
            expr = only_child(expr)?;
        }
        if expr.kind() == "binary_expression" {
            let left = expr.child_by_field_name("left")?;
            if expr.child_by_field_name("operator")?.kind() != "."
                || !source[left.byte_range()].eq_ignore_ascii_case("__DIR__")
            {
                return None;
            }
            let path = expr.child_by_field_name("right")?;
            let relative = quoted(source, path)?.strip_prefix('/')?;
            return Some(raw(path, &format!("./{relative}"), ImportKind::PhpInclude));
        }
        Some(raw(expr, quoted(source, expr)?, ImportKind::PhpInclude))
    })
}

pub(crate) fn lua(source: &str, tree: &Tree) -> Vec<RawImport> {
    collect(tree, |node| {
        if node.kind() != "function_call" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        if name.kind() != "identifier" || &source[name.byte_range()] != "require" {
            return None;
        }
        let args = node.child_by_field_name("arguments")?;
        literal_import(source, args, ImportKind::LuaRequire)
    })
}

pub(crate) fn zig(source: &str, tree: &Tree) -> Vec<RawImport> {
    collect(tree, |node| {
        if node.kind() != "builtin_function"
            || &source[node.named_child(0)?.byte_range()] != "@import"
        {
            return None;
        }
        let args = node
            .named_children(&mut node.walk())
            .find(|child| child.kind() == "arguments")?;
        literal_import(source, args, ImportKind::ZigImport)
    })
}
