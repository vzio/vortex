//! Saved macros (this fork): `:save-macro` keeps the macro just recorded in a file, for the
//! current file's language or for every language, and `space a` offers it in those files.
//!
//! # The files
//!
//! One TOML file per language, `<language>.toml` (the language's name in `languages.toml`,
//! `text` for a file without one), and `all.toml` for every language, in a folder set by
//! `[editor] macros`: `user` is the config folder's `macros/`, `repo` the repository's
//! `.vortex/macros/` (created with an entry `.vortex/` in `.git/info/exclude`, so it stays out of
//! `git status` until you decide to commit it). A file holds `[[macro]]` tables:
//!
//! ```toml
//! [[macro]]
//! name = "wrap in Some"
//! description = "Wraps the selection in Some(...)"   # optional
//! keys = 'cSome(<C-r>")<esc>'
//! ```
//!
//! `keys` is the macro as the macro register holds it: keys in the keymap's notation, and the
//! literal insertions of the literal register as `<paste_after "text">` (see
//! `vortex_view::key_macro`).
//!
//! The files are yours: nothing writes them but `:save-macro` and `:delete-macro`, and those
//! edit them as text, one `[[macro]]` table at a time (a comment right above a table goes with
//! it), so the rest of what you wrote stays as it is. They're read when `space a` opens and when
//! a macro command runs, never cached: an edit shows the next time. A broken file is an error
//! naming the file and the line.
//!
//! Macros in `.vortex/` come with the repository, and a macro can run shell commands: they're
//! read only in a trusted workspace, as `.vortex/config.toml` is.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, Context as _};
use serde::Deserialize;
use vortex_loader::workspace_trust::{TrustQuery, TrustStatus};
use vortex_view::{
    document::DEFAULT_LANGUAGE_NAME, editor::MacroLocation, key_macro::Step, Editor,
};

/// The file of the macros for every language, next to the languages' files.
pub const ALL: &str = "all";

/// A saved macro, as read from its file.
#[derive(Debug, Clone)]
pub struct Saved {
    pub name: String,
    pub description: Option<String>,
    /// The macro as text, as the macro register holds it.
    pub keys: String,
    pub steps: Vec<Step>,
}

/// Which file a macro goes in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The macros of one language.
    Language(String),
    /// The macros of every language.
    All,
}

impl Scope {
    fn file_name(&self) -> String {
        match self {
            Scope::Language(language) => format!("{language}.toml"),
            Scope::All => format!("{ALL}.toml"),
        }
    }

    /// How a message says it.
    fn describe(&self) -> String {
        match self {
            Scope::Language(language) => format!("for {language}"),
            Scope::All => "for every language".to_owned(),
        }
    }
}

/// The language of the file in the focused window, as the macro files name it.
pub fn current_language(editor: &Editor) -> String {
    vortex_view::doc!(editor)
        .language_name()
        .unwrap_or(DEFAULT_LANGUAGE_NAME)
        .to_owned()
}

/// Where the macros live, and the repository's root when they're the repository's.
#[derive(Debug, Clone)]
pub struct Folder {
    pub path: PathBuf,
    pub workspace: Option<PathBuf>,
}

impl Folder {
    pub fn file(&self, scope: &Scope) -> PathBuf {
        self.path.join(scope.file_name())
    }
}

/// The folder `[editor] macros` sets, for the file in the focused window.
pub fn folder(editor: &Editor) -> Folder {
    match editor.config().macros {
        MacroLocation::User => Folder {
            path: vortex_loader::config_dir().join("macros"),
            workspace: None,
        },
        MacroLocation::Repo => {
            let workspace = vortex_view::doc!(editor)
                .path()
                .and_then(|path| path.parent())
                .map(|dir| vortex_loader::find_workspace_in(dir).0)
                .unwrap_or_else(|| vortex_loader::find_workspace().0);
            Folder {
                path: workspace.join(".vortex").join("macros"),
                workspace: Some(workspace),
            }
        }
    }
}

/// Whether the macros of `folder` may be read: the repository's only in a trusted workspace.
pub fn trusted(editor: &Editor, folder: &Folder) -> bool {
    folder.workspace.as_ref().is_none_or(|workspace| {
        editor
            .workspace_trust
            .query(workspace, TrustQuery::LocalConfig)
            .is_trusted()
    })
}

/// The macros a file of `language` offers, its language's first, with the scope of each; an
/// error names the file and the line of the first broken one.
pub fn offered(editor: &Editor, language: &str) -> anyhow::Result<Vec<(Scope, Saved)>> {
    let folder = folder(editor);
    if !trusted(editor, &folder) {
        return Ok(Vec::new());
    }
    let mut macros = Vec::new();
    for scope in [Scope::Language(language.to_owned()), Scope::All] {
        let saved = read_file(&folder.file(&scope))?;
        macros.extend(saved.into_iter().map(|saved| (scope.clone(), saved)));
    }
    Ok(macros)
}

// ---------- reading ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "macro")]
    macros: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    #[serde(default)]
    description: Option<String>,
    keys: String,
}

/// The macros of a file; none when it doesn't exist.
pub fn read_file(path: &Path) -> anyhow::Result<Vec<Saved>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(anyhow!("{}: {err}", shown(path))),
    };
    parse_file(&text).map_err(|(line, err)| anyhow!("{}:{line}: {err}", shown(path)))
}

/// The macros of a file's text, or the line (from 1) and what is wrong.
fn parse_file(text: &str) -> Result<Vec<Saved>, (usize, String)> {
    let file: File = toml::from_str(text).map_err(|err| {
        let line = err
            .span()
            .map(|span| line_of(text, span.start))
            .unwrap_or(1);
        (line, err.message().trim().to_owned())
    })?;
    let layout = Layout::of(text);
    // a table per header, in order; an inline array has none to point at
    let counted = layout.blocks.len() == file.macros.len();
    let header_line = |index: usize| {
        if counted {
            layout.blocks[index].header + 1
        } else {
            1
        }
    };
    let mut macros: Vec<Saved> = Vec::with_capacity(file.macros.len());
    for (index, entry) in file.macros.into_iter().enumerate() {
        let line = header_line(index);
        let name = entry.name.trim().to_owned();
        if name.is_empty() {
            return Err((line, "a macro without a name".to_owned()));
        }
        if macros.iter().any(|saved| saved.name == name) {
            return Err((line, format!("two macros are named '{name}'")));
        }
        let steps = vortex_view::key_macro::parse(&entry.keys)
            .map_err(|err| (line, format!("the keys of '{name}': {err}")))?;
        if steps.is_empty() {
            return Err((line, format!("'{name}' has no keys")));
        }
        macros.push(Saved {
            name,
            description: entry.description,
            keys: entry.keys,
            steps,
        });
    }
    Ok(macros)
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

/// A path as messages show it: `~` for the home folder.
fn shown(path: &Path) -> String {
    vortex_stdx::path::fold_home_dir(path)
        .to_string_lossy()
        .into_owned()
}

// ---------- the text of a file ----------

/// Where the `[[macro]]` tables of a file are, by line (from 0).
struct Layout<'a> {
    lines: Vec<&'a str>,
    blocks: Vec<Block>,
}

struct Block {
    /// Its first line: the comments right above its header, or the header.
    start: usize,
    /// The `[[macro]]` line.
    header: usize,
    /// The line after it: the next table's start, or the end.
    end: usize,
}

impl<'a> Layout<'a> {
    fn of(text: &'a str) -> Self {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let headers: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.trim() == "[[macro]]")
            .map(|(index, _)| index)
            .collect();
        let mut blocks: Vec<Block> = Vec::with_capacity(headers.len());
        for &header in &headers {
            let floor = blocks.last().map_or(0, |block| block.header + 1);
            let mut start = header;
            while start > floor && lines[start - 1].trim_start().starts_with('#') {
                start -= 1;
            }
            if let Some(previous) = blocks.last_mut() {
                previous.end = start;
            }
            blocks.push(Block {
                start,
                header,
                end: lines.len(),
            });
        }
        Self { lines, blocks }
    }

    /// The block of the macro named `name`.
    fn find(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|block| {
            let text: String = self.lines[block.header..block.end].concat();
            toml::from_str::<File>(&text)
                .ok()
                .and_then(|file| file.macros.into_iter().next())
                .is_some_and(|entry| entry.name.trim() == name)
        })
    }

    fn join(&self, range: std::ops::Range<usize>) -> String {
        self.lines[range].concat()
    }
}

/// A TOML string: a literal string (`'...'`, no escapes to read) when it can be one.
fn toml_string(text: &str) -> String {
    if !text.contains('\'') && !text.chars().any(char::is_control) {
        format!("'{text}'")
    } else {
        toml::Value::String(text.to_owned()).to_string()
    }
}

fn block_text(name: &str, description: Option<&str>, keys: &str) -> String {
    let mut block = String::from("[[macro]]\n");
    let _ = writeln!(block, "name = {}", toml_string(name));
    if let Some(description) = description {
        let _ = writeln!(block, "description = {}", toml_string(description));
    }
    let _ = writeln!(block, "keys = {}", toml_string(keys));
    block
}

const HEADER: &str = "\
# Vortex's saved macros (see FORK.md, \"Saved macros\"). `:save-macro` and `:delete-macro`
# add and remove [[macro]] tables; edit them as you like. `keys` are in the keymap's notation;
# a text pasted from the literal register while recording is <paste_after \"text\">.
";

/// The text of a file with the macro `name` set to `keys` (replacing one of that name, its
/// description kept), and whether it replaced one.
fn with_macro(text: &str, name: &str, keys: &str) -> (String, bool) {
    if text.trim().is_empty() {
        return (format!("{HEADER}\n{}", block_text(name, None, keys)), false);
    }
    let layout = Layout::of(text);
    if let Some(block) = layout.find(name) {
        let old: String = layout.join(block.header..block.end);
        let description = toml::from_str::<File>(&old)
            .ok()
            .and_then(|file| file.macros.into_iter().next())
            .and_then(|entry| entry.description);
        // the blank lines after the table stay between it and the next
        let trailing = old.len() - old.trim_end().len();
        let separator = &old[old.len() - trailing..];
        let separator = separator
            .find('\n')
            .map_or("", |first| &separator[first + 1..]);
        let replaced = format!(
            "{}{}{}{}",
            layout.join(0..block.header),
            block_text(name, description.as_deref(), keys),
            separator,
            layout.join(block.end..layout.lines.len()),
        );
        return (replaced, true);
    }
    let mut out = text.to_owned();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(&block_text(name, None, keys));
    (out, false)
}

/// The text of a file without the macro `name`, if it has one.
fn without_macro(text: &str, name: &str) -> Option<String> {
    let layout = Layout::of(text);
    let block = layout.find(name)?;
    Some(format!(
        "{}{}",
        layout.join(0..block.start),
        layout.join(block.end..layout.lines.len())
    ))
}

// ---------- the commands ----------

/// `:save-macro`: saves the macro of `register` as `name`, for the current language or for
/// every language. Returns the message to show.
pub fn save(editor: &mut Editor, name: &str, all: bool, register: char) -> anyhow::Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("a macro needs a name");
    }
    if name.contains('\n') {
        bail!("a macro's name is one line");
    }
    let keys = editor
        .registers
        .read(register, editor)
        .filter(|values| values.len() == 1)
        .and_then(|mut values| values.next())
        .map(|keys| keys.into_owned())
        .filter(|keys| !keys.is_empty())
        .ok_or_else(|| anyhow!("Register [{register}] empty: record a macro first"))?;
    vortex_view::key_macro::parse(&keys).map_err(|err| anyhow!("Invalid macro: {err}"))?;

    let folder = folder(editor);
    if !trusted(editor, &folder) {
        bail!("macros in .vortex/ are read only in a trusted workspace");
    }
    let scope = if all {
        Scope::All
    } else {
        Scope::Language(current_language(editor))
    };
    let path = folder.file(&scope);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => bail!("{}: {err}", shown(&path)),
    };
    // a broken file is fixed by hand first: writing over it could lose what it meant
    parse_file(&text).map_err(|(line, err)| anyhow!("{}:{line}: {err}", shown(&path)))?;
    let (text, replaced) = with_macro(&text, name, &keys);
    write(editor, &folder, &path, &text)?;
    let verb = if replaced { "Replaced" } else { "Saved" };
    Ok(format!("{verb} macro '{name}' {}", scope.describe()))
}

/// `:delete-macro`: removes the macro `name`, the current language's if it has one, else the
/// one for every language. Returns the message to show.
pub fn delete(editor: &mut Editor, name: &str) -> anyhow::Result<String> {
    let name = name.trim();
    let folder = folder(editor);
    if !trusted(editor, &folder) {
        bail!("macros in .vortex/ are read only in a trusted workspace");
    }
    for scope in [Scope::Language(current_language(editor)), Scope::All] {
        let path = folder.file(&scope);
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(text) = without_macro(&text, name) {
            write(editor, &folder, &path, &text)?;
            return Ok(format!("Deleted macro '{name}' {}", scope.describe()));
        }
    }
    bail!("No saved macro '{name}' here")
}

/// The names `:delete-macro` completes: the current language's, then every language's.
pub fn names(editor: &Editor) -> Vec<String> {
    let language = current_language(editor);
    let mut names: Vec<String> = Vec::new();
    for (_, saved) in offered(editor, &language).unwrap_or_default() {
        if !names.contains(&saved.name) {
            names.push(saved.name);
        }
    }
    names
}

/// Writes a macro file, creating its folder; for the repository's folder, with `.vortex/` in
/// `.git/info/exclude` when it creates `.vortex/`, and the workspace's trust kept.
fn write(editor: &Editor, folder: &Folder, path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(workspace) = &folder.workspace {
        let dot_vortex = workspace.join(".vortex");
        if !dot_vortex.exists() {
            fs::create_dir_all(&folder.path)
                .with_context(|| format!("can't create {}", shown(&folder.path)))?;
            exclude_from_git(workspace)?;
        }
    }
    fs::create_dir_all(&folder.path)
        .with_context(|| format!("can't create {}", shown(&folder.path)))?;
    fs::write(path, text).with_context(|| format!("can't write {}", shown(path)))?;
    // trust pins what `.vortex/` holds: this change is yours, not the repository's
    if let Some(workspace) = &folder.workspace {
        if editor.workspace_trust.status(workspace) == TrustStatus::Trusted {
            editor.workspace_trust.trust(workspace);
        }
    }
    Ok(())
}

/// Adds `.vortex/` to the repository's `.git/info/exclude` (never `.gitignore`), unless it is
/// there already or `workspace` isn't a git repository.
pub fn exclude_from_git(workspace: &Path) -> anyhow::Result<()> {
    let Some(git_dir) = git_dir(workspace) else {
        return Ok(());
    };
    let path = git_dir.join("info").join("exclude");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let listed = text.lines().any(|line| {
        matches!(
            line.trim(),
            ".vortex" | ".vortex/" | "/.vortex" | "/.vortex/"
        )
    });
    if listed {
        return Ok(());
    }
    let mut text = text;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(".vortex/\n");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, text).with_context(|| format!("can't write {}", shown(&path)))
}

/// The folder whose `info/exclude` git reads for `workspace`: `.git`, or for a worktree the
/// repository's common folder.
fn git_dir(workspace: &Path) -> Option<PathBuf> {
    let dot_git = workspace.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = fs::read_to_string(&dot_git).ok()?;
    let gitdir = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    let gitdir = workspace.join(gitdir.trim());
    let common = fs::read_to_string(gitdir.join("commondir"))
        .ok()
        .map(|common| gitdir.join(common.trim()));
    Some(common.unwrap_or(gitdir))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_file_reads_its_macros_in_order() {
        let text = "\
# my macros
[[macro]]
name = \"one\"
keys = 'ihello<esc>'

[[macro]]
name = \"two\"
description = \"pastes\"
keys = '<paste_after \"x\">'
";
        let macros = parse_file(text).unwrap();
        assert_eq!(macros.len(), 2);
        assert_eq!(macros[0].name, "one");
        assert_eq!(macros[1].description.as_deref(), Some("pastes"));
        assert_eq!(macros[1].steps.len(), 1);
    }

    #[test]
    fn a_broken_file_names_the_line() {
        let err = |text: &str| parse_file(text).unwrap_err();
        // a TOML error
        assert_eq!(err("[[macro]]\nname = \"a\"\nkeys = 'x\n").0, 3);
        // keys that don't parse: the line of the table
        let (line, message) =
            err("[[macro]]\nname = \"a\"\nkeys = 'x'\n\n[[macro]]\nname = \"b\"\nkeys = '<nope'\n");
        assert_eq!(line, 5);
        assert!(message.contains("'b'"), "{message}");
        // an unknown field: its own line
        assert_eq!(err("[[macro]]\nname = \"a\"\nkey = 'x'\n").0, 3);
        // a duplicate
        assert_eq!(
            err("[[macro]]\nname = \"a\"\nkeys = 'x'\n[[macro]]\nname = \"a\"\nkeys = 'y'\n").0,
            4
        );
    }

    #[test]
    fn saving_appends_replaces_and_keeps_what_you_wrote() {
        let (text, replaced) = with_macro("", "one", "ihi<esc>");
        assert!(!replaced);
        assert!(text.starts_with("# Vortex's saved macros"));
        assert!(text.ends_with("[[macro]]\nname = 'one'\nkeys = 'ihi<esc>'\n"));

        let mine = "# mine\n\n# about one\n[[macro]]\nname = 'one'\ndescription = 'says hi'\nkeys = 'x'\n\n[[macro]]\nname = 'two'\nkeys = 'y'\n";
        let (text, replaced) = with_macro(mine, "one", "z");
        assert!(replaced);
        assert_eq!(
            text,
            "# mine\n\n# about one\n[[macro]]\nname = 'one'\ndescription = 'says hi'\nkeys = 'z'\n\n[[macro]]\nname = 'two'\nkeys = 'y'\n"
        );
        let (text, replaced) = with_macro(mine, "three", "w");
        assert!(!replaced);
        assert!(text.starts_with(mine));
        assert!(text.ends_with("\n\n[[macro]]\nname = 'three'\nkeys = 'w'\n"));
        assert_eq!(parse_file(&text).unwrap().len(), 3);
    }

    #[test]
    fn deleting_takes_the_table_and_its_comment() {
        let mine = "# mine\n\n# about one\n[[macro]]\nname = 'one'\nkeys = 'x'\n\n# about two\n[[macro]]\nname = 'two'\nkeys = 'y'\n";
        assert_eq!(
            without_macro(mine, "one").unwrap(),
            "# mine\n\n# about two\n[[macro]]\nname = 'two'\nkeys = 'y'\n"
        );
        assert_eq!(
            without_macro(mine, "two").unwrap(),
            "# mine\n\n# about one\n[[macro]]\nname = 'one'\nkeys = 'x'\n\n"
        );
        assert!(without_macro(mine, "three").is_none());
    }

    #[test]
    fn keys_with_quotes_are_written_so_they_read_back() {
        for keys in ["a'b", "<paste_after \"it's\">", "x\\y", "tab\there"] {
            let (text, _) = with_macro("", "m", keys);
            let macros = parse_file(&text).unwrap();
            assert_eq!(macros[0].keys, keys, "{text}");
        }
    }

    #[test]
    fn dot_vortex_is_excluded_once_and_gitignore_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git/info")).unwrap();
        fs::write(dir.path().join(".git/info/exclude"), "# git's\n*.log").unwrap();
        exclude_from_git(dir.path()).unwrap();
        exclude_from_git(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(".git/info/exclude")).unwrap(),
            "# git's\n*.log\n.vortex/\n"
        );
        assert!(!dir.path().join(".gitignore").exists());
        // not a repository: nothing to do
        let plain = tempfile::tempdir().unwrap();
        exclude_from_git(plain.path()).unwrap();
        assert!(!plain.path().join(".git").exists());
    }
}
