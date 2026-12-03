//! The repository at once: its folders and files with their lines of code, in one walk of the
//! disk (ignore files applied), before any language server runs. It is all the layout needs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use vortex_core::syntax::Loader;
use vortex_core::Language;

use crate::model::{Model, Stamp, Why};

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

/// The files of the repository at `root` the ignore files keep (hidden ones skipped), sorted.
fn walk(root: &Path) -> Vec<(PathBuf, Stamp)> {
    let mut files: Vec<_> = ignore::WalkBuilder::new(root)
        .hidden(true)
        .require_git(false)
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| {
            let metadata = entry.metadata().ok();
            let stamp = Stamp {
                modified: metadata.as_ref().and_then(|data| data.modified().ok()),
                bytes: metadata.map_or(0, |data| data.len()),
            };
            (entry.into_path(), stamp)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// Whether the file is code (and its language's id), and its lines of code read from disk.
struct Reader<'a> {
    loader: &'a Loader,
    code: HashMap<Language, bool>,
}

impl Reader<'_> {
    fn read(&mut self, path: &Path) -> (Option<String>, bool, u32) {
        let loader = self.loader;
        let language = loader.language_for_filename(path);
        let is_code = language.is_some_and(|language| {
            *self
                .code
                .entry(language)
                .or_insert_with(|| is_code(loader, language))
        });
        let lines = if is_code {
            std::fs::read_to_string(path)
                .map(|text| count_lines(&text))
                .unwrap_or(0)
        } else {
            0
        };
        let name = language.map(|language| loader.language(language).config().language_id.clone());
        (name, is_code, lines)
    }
}

/// The model of the repository at `root`: every file the ignore files keep (hidden ones
/// skipped), with its language, lines of code, size and modification time.
pub fn scan(root: &Path, loader: &Loader) -> Model {
    let mut model = Model::new(root.to_path_buf());
    let mut reader = Reader {
        loader,
        code: HashMap::new(),
    };
    for (path, stamp) in walk(root) {
        let (language, code, lines) = reader.read(&path);
        let id = model.add_file(&path, language, code, lines);
        model.set_stamp(id, stamp);
    }
    model
}

/// What changed on disk since `model` was made or last brought up to date: files created,
/// changed (another modification time or size) and deleted, with their new lines of code and
/// stamps. One walk of the disk; only the changed files are read.
pub fn changes(model: &Model, loader: &Loader) -> Vec<(PathBuf, Why, Option<Stamp>)> {
    let mut reader = Reader {
        loader,
        code: HashMap::new(),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (path, stamp) in walk(&model.root) {
        match model.file(&path) {
            Some(id) => {
                seen.insert(id);
                if model.stamp(id) != Some(stamp) {
                    let (_, _, lines) = reader.read(&path);
                    out.push((path, Why::Changed { lines }, Some(stamp)));
                }
            }
            None => {
                let (_, code, lines) = reader.read(&path);
                out.push((path, Why::Created { lines, code }, Some(stamp)));
            }
        }
    }
    for id in model.files() {
        if !seen.contains(&id) {
            out.push((model.root.join(model.path(id)), Why::Deleted, None));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_on_disk_are_found_by_their_stamps() {
        let dir = std::env::temp_dir().join(format!("vortex_codex_scan_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "two\n").unwrap();
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap()).unwrap();
        let model = scan(&dir, &loader);
        assert!(changes(&model, &loader).is_empty());
        std::fs::write(dir.join("src/a.txt"), "one, longer\n").unwrap();
        std::fs::remove_file(dir.join("src/b.txt")).unwrap();
        std::fs::write(dir.join("src/c.txt"), "three\n").unwrap();
        let mut found: Vec<_> = changes(&model, &loader)
            .into_iter()
            .map(|(path, why, _)| (path.strip_prefix(&dir).unwrap().to_path_buf(), why))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            found,
            vec![
                (PathBuf::from("src/a.txt"), Why::Changed { lines: 0 }),
                (PathBuf::from("src/b.txt"), Why::Deleted),
                (
                    PathBuf::from("src/c.txt"),
                    Why::Created {
                        lines: 0,
                        code: false
                    }
                ),
            ]
        );
    }

    #[test]
    fn blank_lines_dont_count() {
        assert_eq!(count_lines("fn a() {\n\n    1\n}\n\n"), 3);
    }
}
