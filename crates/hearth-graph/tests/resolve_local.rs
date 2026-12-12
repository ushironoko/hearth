#![cfg(feature = "resolve-local")]

use std::path::Path;

use hearth_graph::{
    ImportKind, RawImport, ResolutionCompleteness, Resolved, ResolverSet, UnresolvedReason,
    local_resolver,
};

fn import(kind: ImportKind, name: &str) -> RawImport {
    RawImport {
        kind,
        specifier: name.into(),
        line: 1,
        span: (0, 0),
    }
}

fn seed(root: &Path, file: &str) -> String {
    let mut path = root.to_path_buf();
    for component in file.split('/') {
        path.push(component);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "").unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn relative_and_absolute_python_imports_select_modules_or_package_members() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let from = seed(root, "src/app/sub/main.py");
    let package = seed(root, "src/app/__init__.py");
    let helper = seed(root, "src/app/helper.py");
    let resolver = local_resolver(root);
    for (kind, name, file) in [
        (ImportKind::PythonImport, "app.helper", &helper),
        (ImportKind::PythonFrom, "app.helper.run", &helper),
        (ImportKind::PythonFrom, "..helper", &helper),
        (ImportKind::PythonFrom, "..helper.run", &helper),
        (ImportKind::PythonFrom, "..member", &package),
        (ImportKind::PythonImport, "app", &package),
    ] {
        let result = resolver.resolve(&from, &import(kind, name));
        assert_eq!(
            result.resolved,
            Resolved::Path(file.as_str().into()),
            "{name}"
        );
        assert_eq!(result.dependencies.last().unwrap(), file);
    }
}

#[test]
fn external_modules_and_missing_local_files_are_distinct_and_always_partial() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let from = seed(root, "main.zig");
    let set = ResolverSet {
        local: Some(local_resolver(root)),
        ..Default::default()
    };
    for language in [
        "c", "cpp", "python", "ruby", "java", "haskell", "bash", "zig", "php", "lua",
    ] {
        assert_eq!(
            set.baseline_completeness(language),
            ResolutionCompleteness::Partial
        );
    }
    for (kind, name) in [
        (ImportKind::ZigImport, "std"),
        (ImportKind::CSystemInclude, "stdio.h"),
        (ImportKind::RubyRequire, "json"),
        (ImportKind::JavaImport, "java.util.List"),
        (ImportKind::HaskellImport, "Data.List"),
        (ImportKind::PythonImport, "sys"),
        (ImportKind::LuaRequire, "socket"),
    ] {
        let result = set.resolve(&from, &import(kind, name));
        assert_eq!(result.resolved, Resolved::External(name.into()));
        assert_eq!(result.completeness, ResolutionCompleteness::Partial);
    }
    let missing = import(ImportKind::ZigImport, "missing.zig");
    let result = set.resolve(&from, &missing);
    assert_eq!(
        result.resolved,
        Resolved::Unresolved(UnresolvedReason::NotFound)
    );
    assert_eq!(result.completeness, ResolutionCompleteness::Partial);
    assert_eq!(
        ResolverSet::default().resolve(&from, &missing).resolved,
        Resolved::Unresolved(UnresolvedReason::Unsupported)
    );
}

#[test]
fn local_paths_normalize_inside_the_project_and_skip_lexical_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let from = seed(&root, "src/main.sh");
    let inside = seed(&root, "lib.sh");
    let outside = seed(dir.path(), "outside.sh");
    let resolver = local_resolver(&root);
    let resolve = |name| resolver.resolve(&from, &import(ImportKind::ShellSource, name));
    assert_eq!(resolve("../lib.sh").resolved, Resolved::Path(inside.into()));
    for name in ["../../outside.sh", outside.as_str()] {
        let result = resolve(name);
        assert_eq!(
            result.resolved,
            Resolved::Unresolved(UnresolvedReason::NotFound)
        );
        assert!(result.dependencies.is_empty());
    }
}
