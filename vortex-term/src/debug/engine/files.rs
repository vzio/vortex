//! Which files and lines the engine covers: the extensions, the files to gather.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vortex_dap::registry::DebugAdapterId;
use vortex_view::debug::engine;
use vortex_view::debug::spectator::{Follow, OriginRules};
use vortex_view::Editor;

use super::MAX_FILES;

// ---------------------------------------------------------------------------------------------
// What the engine covers
// ---------------------------------------------------------------------------------------------

/// Whether new sessions get hidden breakpoints.
pub fn wanted(editor: &Editor) -> bool {
    editor.debug.engine.kind == engine::EngineKind::Breakpoints
}

/// The file extensions of the session's languages: the languages whose debugger is the session's
/// adapter, else (an adapter no language names) the languages of the open documents.
pub(super) fn extensions(editor: &Editor, session: DebugAdapterId) -> HashSet<String> {
    let name = editor
        .debug
        .adapters
        .get_client(session)
        .and_then(|client| client.config.as_ref())
        .map(|config| config.name.clone())
        .unwrap_or_default();
    let loader = editor.syn_loader.load();
    let of = |config: &vortex_core::syntax::config::LanguageConfiguration| {
        config
            .file_types
            .iter()
            .filter_map(|file_type| match file_type {
                vortex_core::syntax::config::FileType::Extension(ext) => Some(ext.clone()),
                vortex_core::syntax::config::FileType::Glob(_) => None,
            })
            .collect::<Vec<_>>()
    };
    let mut extensions: HashSet<String> = loader
        .language_configs()
        .filter(|config| {
            config
                .debugger
                .as_ref()
                .is_some_and(|debugger| debugger.name == name)
        })
        .flat_map(of)
        .collect();
    if extensions.is_empty() {
        extensions = editor
            .documents()
            .filter_map(|doc| doc.language_config())
            .flat_map(of)
            .collect();
    }
    extensions
}

/// The number of lines of a file on disk.
pub(super) fn count_lines(path: &Path) -> Option<usize> {
    let bytes = std::fs::read(path).ok()?;
    let newlines = bytes.iter().filter(|byte| **byte == b'\n').count();
    Some(newlines + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n")))
}

/// The files to cover, with their number of lines: the source files of `extensions` under the
/// roots that `follow` allows, and the `extra` ones (the adapter's sources, frames seen).
pub(super) fn gather(
    roots: Vec<PathBuf>,
    extensions: HashSet<String>,
    rules: OriginRules,
    follow: Follow,
    extra: Vec<PathBuf>,
) -> (Vec<(PathBuf, usize)>, bool) {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    let mut add = |path: PathBuf, files: &mut Vec<(PathBuf, usize)>| -> bool {
        if files.len() >= MAX_FILES {
            return false;
        }
        if !seen.insert(path.clone()) || !follow.allows(rules.classify_path(&path)) {
            return true;
        }
        if let Some(lines) = count_lines(&path).filter(|lines| *lines > 0) {
            files.push((path, lines));
        }
        true
    };
    for root in &roots {
        let Ok(root) = std::fs::canonicalize(root) else {
            continue;
        };
        if !root.is_dir() {
            continue;
        }
        for entry in ignore::WalkBuilder::new(&root).build().flatten() {
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or_default();
            if !extensions.contains(ext) {
                continue;
            }
            if !add(path.to_owned(), &mut files) {
                return (files, true);
            }
        }
    }
    for path in extra {
        if path.is_absolute() && path.is_file() && !add(path, &mut files) {
            return (files, true);
        }
    }
    (files, false)
}
