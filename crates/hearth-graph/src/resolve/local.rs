//! Best-effort static resolution without build tools, runtime search paths or directory walks.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::{
    FailedKind, ResolutionCompleteness, ResolutionOutcome, Resolve, Resolved, UnresolvedReason,
};
use crate::{ImportKind, RawImport};

/// Probe a fixed number of conventional paths beneath an absolute project root.
/// Paths retain the caller's spelling so hosts can enforce their symlink policy.
#[must_use]
pub fn local_resolver(root: &Path) -> Box<dyn Resolve> {
    Box::new(LocalResolver {
        root: root.to_owned(),
    })
}

struct LocalResolver {
    root: PathBuf,
}

impl Resolve for LocalResolver {
    fn baseline_completeness(&self) -> ResolutionCompleteness {
        ResolutionCompleteness::Partial
    }

    fn resolve(&self, from_file: &str, import: &RawImport) -> ResolutionOutcome {
        let mut outcome = ResolutionOutcome {
            resolved: Resolved::Unresolved(UnresolvedReason::NotFound),
            dependencies: Vec::new(),
            notes: Vec::new(),
            completeness: ResolutionCompleteness::Partial,
        };
        let from = Path::new(from_file);
        let name = import.specifier.as_str();
        let Some(dir) = from.parent().filter(|dir| {
            self.root.is_absolute()
                && dir.starts_with(&self.root)
                && !name.is_empty()
                && name.len() <= 4096
                && !name.contains('\0')
        }) else {
            outcome.resolved = Resolved::Unresolved(UnresolvedReason::Failed {
                kind: FailedKind::InvalidSpecifier,
                detail:
                    "expected an absolute in-project importer and a nonempty, bounded specifier"
                        .into(),
            });
            return outcome;
        };
        let mut candidates = Vec::new();
        outcome.resolved = self.candidates(dir, import, &mut candidates);
        for candidate in candidates {
            let Some(path) = normalize_in_root(&self.root, &candidate) else {
                continue;
            };
            let Some(text) = path.to_str() else { continue };
            // Missing earlier candidates matter too: creating one changes the winner.
            if outcome
                .dependencies
                .iter()
                .any(|dependency| dependency == text)
            {
                continue;
            }
            outcome.dependencies.push(text.into());
            match fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {
                    outcome.resolved = Resolved::Path(text.into());
                    break;
                }
                Ok(_) => {}
                Err(error)
                    if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
                Err(error) => {
                    outcome.resolved = Resolved::Unresolved(UnresolvedReason::Failed {
                        kind: FailedKind::Io,
                        detail: error.to_string().into(),
                    });
                    break;
                }
            }
        }
        outcome
    }

    fn clear_cache(&self) {}
}

impl LocalResolver {
    /// Populate probes in priority order and return the fallback if none exists.
    fn candidates(&self, dir: &Path, import: &RawImport, paths: &mut Vec<PathBuf>) -> Resolved {
        use ImportKind::*;
        let name = import.specifier.as_str();
        let root = &self.root;
        let external = || Resolved::External(import.specifier.clone());
        let missing = Resolved::Unresolved(UnresolvedReason::NotFound);
        match import.kind {
            CInclude | CSystemInclude => {
                if import.kind == CInclude {
                    paths.push(dir.join(name));
                }
                paths.extend([root.join("include").join(name), root.join(name)]);
                if import.kind == CSystemInclude {
                    external()
                } else {
                    missing
                }
            }
            ZigImport if !name.ends_with(".zig") => external(),
            ZigImport | ShellSource | PhpInclude => {
                paths.push(dir.join(name));
                missing
            }
            RubyRelative | RubyRequire => {
                let relative = import.kind == RubyRelative || name.starts_with(['.', '/']);
                let mut add = |base: &Path| {
                    paths.push(base.join(name));
                    if !name.ends_with(".rb") {
                        paths.push(base.join(format!("{name}.rb")));
                    }
                };
                if !relative {
                    add(&root.join("lib"));
                    add(root);
                }
                add(dir);
                if relative { missing } else { external() }
            }
            LuaRequire => {
                let module = if name.contains('/') {
                    name.to_owned()
                } else {
                    name.replace('.', "/")
                };
                for base in [root.as_path(), dir] {
                    paths.push(base.join(format!("{module}.lua")));
                    paths.push(base.join(&module).join("init.lua"));
                }
                if name.starts_with('.') {
                    missing
                } else {
                    external()
                }
            }
            JavaImport => {
                let file = format!("{}.java", name.replace('.', "/"));
                for base in ["src/main/java", "src/test/java", "src", ""] {
                    paths.push(root.join(base).join(&file));
                }
                external()
            }
            HaskellImport => {
                let module = name.replace('.', "/");
                for base in [root.join("src"), root.clone(), dir.to_owned()] {
                    paths.push(base.join(format!("{module}.hs")));
                    paths.push(base.join(format!("{module}.lhs")));
                }
                external()
            }
            PythonImport | PythonFrom => {
                let module = name.trim_start_matches('.');
                let dots = name.len() - module.len();
                let mut add = |base: &Path, module: &str| {
                    let stem = base.join(module.replace('.', "/"));
                    paths.push(stem.join("__init__.py"));
                    if !module.is_empty() {
                        paths.push(stem.with_extension("py"));
                    }
                };
                // A from-import may name a submodule or a member of its parent.
                let parent = (import.kind == PythonFrom)
                    .then(|| module.rsplit_once('.').map_or("", |(parent, _)| parent));
                if dots > 0 {
                    if let Some(base) = dir.ancestors().nth(dots - 1) {
                        add(base, module);
                        if let Some(parent) = parent {
                            add(base, parent);
                        }
                    }
                    missing
                } else {
                    for base in [root.clone(), root.join("src"), dir.to_owned()] {
                        add(&base, module);
                        if let Some(parent) = parent.filter(|p| !p.is_empty()) {
                            add(&base, parent);
                        }
                    }
                    external()
                }
            }
            _ => Resolved::Unresolved(UnresolvedReason::Unsupported),
        }
    }
}

fn normalize_in_root(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let mut path = root.to_owned();
    for component in candidate.strip_prefix(root).ok()?.components() {
        match component {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir if path != root => {
                path.pop();
            }
            _ => return None,
        }
    }
    Some(path)
}
