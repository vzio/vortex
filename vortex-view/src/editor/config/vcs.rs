//! The options of what git shows: the changes lists, inline blame and the diff.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct ChangesConfig {
    /// File names (not paths) of lockfiles: in the lists of changes they are collapsed to their
    /// divider, with their line counts, after the other files.
    pub lockfiles: Vec<String>,
}

impl ChangesConfig {
    /// Whether `path` is a lockfile, by its file name.
    pub fn is_lockfile(&self, path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| self.lockfiles.iter().any(|lockfile| lockfile == name))
    }
}

impl Default for ChangesConfig {
    fn default() -> Self {
        let lockfiles = [
            "Cargo.lock",
            "package-lock.json",
            "pnpm-lock.yaml",
            "yarn.lock",
            "bun.lock",
            "bun.lockb",
            "poetry.lock",
            "uv.lock",
            "go.sum",
            "Gemfile.lock",
            "composer.lock",
            "flake.lock",
        ];
        Self {
            lockfiles: lockfiles.into_iter().map(String::from).collect(),
        }
    }
}

/// Which lines get inline blame.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InlineBlameShow {
    /// Only the line of the primary cursor, after the cursor stayed on it for `delay`.
    #[default]
    CursorLine,
    /// Every visible line.
    AllLines,
}

/// Inline git blame: greyed-out virtual text after the end of a line with information about the
/// commit that last changed it (fork feature).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct InlineBlameConfig {
    /// Whether inline blame is on. Defaults to false.
    pub enable: bool,
    /// Which lines show blame. Defaults to `cursor-line`.
    pub show: InlineBlameShow,
    /// What the blame text looks like. Defaults to `"{commit} {author}, {time-ago} • {title}"`.
    pub format: String,
    /// Milliseconds the cursor has to stay on a line before its blame shows, for
    /// `show = "cursor-line"`. 0 shows it immediately. Defaults to 300.
    pub delay: u64,
}

impl Default for InlineBlameConfig {
    fn default() -> Self {
        Self {
            enable: false,
            show: InlineBlameShow::default(),
            format: "{commit} {author}, {time-ago} • {title}".to_owned(),
            delay: 300,
        }
    }
}

/// `[editor.diff]` (this fork): the diff's layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct DiffConfig {
    /// The diff's window narrower than this many columns shows the two sides stacked (unified,
    /// the old lines above the new ones) instead of side by side. Defaults to 120; 0 never
    /// stacks them.
    pub stack_below: u16,
}

impl Default for DiffConfig {
    fn default() -> Self {
        Self { stack_below: 120 }
    }
}
