use tree_sitter::{Node, Tree};

use super::{ImportKind, RawImport, raw, visit};

// Python and Java allow whitespace and extras between parts of a name.
// Read the tokens in order, including Python's leading relative dots.
fn push_dotted_name(source: &str, node: Node<'_>, name: &mut String) {
    let mut cursor = node.walk();
    loop {
        let part = cursor.node();
        if matches!(part.kind(), "identifier" | ".") {
            name.push_str(&source[part.byte_range()]);
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

pub(crate) fn python(source: &str, tree: &Tree) -> Vec<RawImport> {
    let mut imports = Vec::new();
    // A long `from` prefix can be repeated for every leaf. Bound the bytes
    // copied across the file before appending the prefix to each result.
    let mut prefix_budget = source.len().saturating_mul(64).min(64 * 1024 * 1024);
    visit(tree, |node| {
        if node.has_error() {
            return;
        }
        let mut specifier = String::new();
        let kind = match node.kind() {
            "import_statement" => ImportKind::PythonImport,
            "import_from_statement" => {
                let Some(module) = node.child_by_field_name("module_name") else {
                    return;
                };
                push_dotted_name(source, module, &mut specifier);
                if node
                    .named_children(&mut node.walk())
                    .any(|child| child.kind() == "wildcard_import")
                {
                    imports.push(raw(module, &specifier, ImportKind::PythonImport));
                    return;
                }
                if !specifier.ends_with('.') {
                    specifier.push('.');
                }
                ImportKind::PythonFrom
            }
            "future_import_statement" => {
                specifier.push_str("__future__.");
                ImportKind::PythonFrom
            }
            _ => return,
        };
        let prefix_len = specifier.len();
        for item in node.children_by_field_name("name", &mut node.walk()) {
            let name = item.child_by_field_name("name").unwrap_or(item);
            if prefix_len > prefix_budget {
                break;
            }
            prefix_budget -= prefix_len;
            specifier.truncate(prefix_len);
            push_dotted_name(source, name, &mut specifier);
            imports.push(raw(name, &specifier, kind));
        }
    });
    imports
}

pub(crate) fn haskell(source: &str, tree: &Tree) -> Vec<RawImport> {
    let mut imports = Vec::new();
    visit(tree, |node| {
        if node.kind() == "import"
            && let Some(module) = node.child_by_field_name("module")
            && !module.has_error()
        {
            imports.push(raw(
                module,
                &source[module.byte_range()],
                ImportKind::HaskellImport,
            ));
        }
    });
    imports
}

pub(crate) fn java(source: &str, tree: &Tree) -> Vec<RawImport> {
    let mut imports = Vec::new();
    visit(tree, |node| {
        if node.kind() != "import_declaration" || node.has_error() {
            return;
        }
        let mut path = None;
        let mut is_static = false;
        for child in node.children(&mut node.walk()) {
            match child.kind() {
                "asterisk" => return,
                "static" => is_static = true,
                "identifier" | "scoped_identifier" => path = Some(child),
                _ => {}
            }
        }
        if is_static {
            path = path.and_then(|name| name.child_by_field_name("scope"));
        }
        if let Some(path) = path {
            let mut specifier = String::new();
            push_dotted_name(source, path, &mut specifier);
            imports.push(raw(path, &specifier, ImportKind::JavaImport));
        }
    });
    imports
}

pub(crate) fn c(source: &str, tree: &Tree) -> Vec<RawImport> {
    let mut imports = Vec::new();
    visit(tree, |node| {
        if node.kind() != "preproc_include" {
            return;
        }
        let Some(path) = node.child_by_field_name("path") else {
            return;
        };
        let (open, close, kind) = match path.kind() {
            "string_literal" => ('"', '"', ImportKind::CInclude),
            "system_lib_string" => ('<', '>', ImportKind::CSystemInclude),
            _ => return,
        };
        if let Some(specifier) = source[path.byte_range()]
            .strip_prefix(open)
            .and_then(|s| s.strip_suffix(close))
        {
            imports.push(raw(path, specifier, kind));
        }
    });
    imports
}
