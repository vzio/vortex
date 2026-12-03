//! The repository at once: its folders and files with their lines of code, in one walk of the
//! disk (ignore files applied), before any language server runs. It is all the layout needs.

use std::collections::HashMap;
use std::path::Path;

use vortex_core::syntax::Loader;
use vortex_core::Language;

use crate::model::Model;

/// Whether files of `language` are code: its tags query names functions or methods. Data
/// (TOML, JSON) and prose (Markdown) don't, so their lines don't count.
pub fn is_code(loader: &Loader, language: Language) -> bool {
    loader.tag_query(language).is_some_and(|tags| {
        let query = &tags.query;
        query.get_capture("definition.function").is_some()
            || query.get_capture("definition.method").is_some()
    })
}

/// Non-blank lines.
pub fn count_lines(text: &str) -> u32 {
    text.lines().filter(|line| !line.trim().is_empty()).count() as u32
}

/// The model of the repository at `root`: every file the ignore files keep (hidden ones
/// skipped), with its language and lines of code.
pub fn scan(root: &Path, loader: &Loader) -> Model {
    let mut model = Model::new(root.to_path_buf());
    let mut code: HashMap<Language, bool> = HashMap::new();
    let mut files: Vec<_> = ignore::WalkBuilder::new(root)
        .hidden(true)
        .require_git(false)
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| entry.into_path())
        .collect();
    files.sort();
    for path in files {
        let language = loader.language_for_filename(&path);
        let is_code = language.is_some_and(|language| {
            *code
                .entry(language)
                .or_insert_with(|| is_code(loader, language))
        });
        let lines = if is_code {
            std::fs::read_to_string(&path)
                .map(|text| count_lines(&text))
                .unwrap_or(0)
        } else {
            0
        };
        let name = language.map(|language| loader.language(language).config().language_id.clone());
        model.add_file(&path, name, is_code, lines);
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_lines_dont_count() {
        assert_eq!(count_lines("fn a() {\n\n    1\n}\n\n"), 3);
    }
}
