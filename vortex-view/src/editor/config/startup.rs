//! What opens with the editor: the dashboard, the markdown view, Codex and the explorer.

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct ExplorerConfig {
    /// Hide files and directories ignored by git instead of dimming them. Defaults to false.
    pub hide_gitignored: bool,
    /// Mark files changed in git (modified, added, untracked...) and the directories holding them.
    /// Defaults to true.
    pub git_status: bool,
    /// Options of the side panel the tree used to be, which configs may still have. They are read
    /// and ignored, so that those configs keep loading.
    #[serde(default, skip_serializing, rename = "width")]
    _width: Ignored,
    #[serde(default, skip_serializing, rename = "icons")]
    _icons: Ignored,
    #[serde(default, skip_serializing, rename = "auto-reveal")]
    _auto_reveal: Ignored,
}

/// Codex's options (fork feature).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct CodexConfig {
    /// The newest commits of HEAD that are walked, once in the background when the Index opens: for
    /// what changes often and for the Bibliography's "Changes with"; 0 turns both off. Defaults to
    /// 5000.
    pub history_commits: usize,
    /// Files and folders that are tests, as patterns of `.gitignore`: they weigh nothing in the
    /// Index, and come last and faded.
    pub tests: Vec<String>,
    /// When Codex opens on a repository, start the language servers of the code languages its
    /// scan found, in the background, as opening a file of each would (its configuration, roots
    /// and workspace trust), so that its sections fill without opening a file first. Defaults
    /// to true.
    pub start_servers: bool,
    /// Files and folders that are generated or vendored, as patterns of `.gitignore`: they weigh
    /// nothing either, nor do the lockfiles of `[editor.changes]` and what git's attributes call
    /// generated or vendored.
    pub generated: Vec<String>,
    /// Codex's animations.
    pub animations: CodexAnimations,
}

/// The default of `[editor.codex] generated`: what tools say of themselves by a file's name, and the
/// folders that package managers fill.
const GENERATED: [&str; 26] = [
    "vendor/",
    "node_modules/",
    "third_party/",
    "Pods/",
    "*.pb.go",
    "*.pb.gw.go",
    "*.pb.cc",
    "*.pb.h",
    "*_pb2.py",
    "*_pb2.pyi",
    "*_pb2_grpc.py",
    "*_pb.js",
    "*_pb.ts",
    "*_pb.d.ts",
    "zz_generated.*",
    "*_generated.go",
    "*.gen.go",
    "*.gen.ts",
    "*.generated.*",
    "*.g.cs",
    "*.g.dart",
    "*.freezed.dart",
    "*.designer.cs",
    "*.min.js",
    "*.min.css",
    "*.map",
];

impl Default for CodexConfig {
    fn default() -> Self {
        Self {
            history_commits: 5000,
            tests: TESTS.map(String::from).to_vec(),
            start_servers: true,
            generated: GENERATED.map(String::from).to_vec(),
            animations: CodexAnimations::default(),
        }
    }
}

/// The default of `[editor.codex] tests`.
const TESTS: [&str; 35] = [
    "tests/",
    "test/",
    "__tests__/",
    "__snapshots__/",
    "testdata/",
    "tests.rs",
    "*_test.rs",
    "*_tests.rs",
    "*_test.go",
    "test_*.py",
    "*_test.py",
    "tests.py",
    "conftest.py",
    "*.test.[jt]s",
    "*.test.[jt]sx",
    "*.test.[cm][jt]s",
    "*.spec.[jt]s",
    "*.spec.[jt]sx",
    "*.spec.[cm][jt]s",
    "*Test.java",
    "*Tests.java",
    "*Test.kt",
    "*_test.c",
    "*_test.cc",
    "*_test.cpp",
    "*_unittest.cc",
    "*_test.lua",
    "*_spec.lua",
    "*_spec.rb",
    "*_test.rb",
    "*_test.exs",
    "*_test.dart",
    "*Tests.cs",
    "*Tests.swift",
    "*Test.php",
];

/// Codex's animations (fork feature): each `"auto"` (on where
/// [`crate::animations::fit`] says they belong, as the dashboard's `"auto"`), `true` or `false`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct CodexAnimations {
    /// The book that opens the first time Codex reads a repository, from the dashboard or at the
    /// start; without it, a plain loading screen.
    pub opening: crate::animations::Animation,
    /// The option of a view that Codex had, which configs may still have: read and ignored, so that
    /// those configs keep loading.
    #[serde(default, skip_serializing, rename = "minimap")]
    _minimap: Ignored,
    /// The Atlas's camera glide: pans, `+`/`-`, focus changes.
    pub atlas: crate::animations::Animation,
    /// The Archive's playing of the history when it opens, and its lights.
    pub archive: crate::animations::Animation,
}

#[cfg(test)]
mod codex_animations_tests {
    use super::*;
    use crate::animations::Animation;

    #[test]
    fn toml_values() {
        let parse = |text: &str| toml::from_str::<CodexConfig>(text);
        let config = parse("[animations]\natlas = false\n").unwrap();
        assert_eq!(config.animations.atlas, Animation::Off);
        // one that Codex had, still in somebody's configuration
        let config = parse("[animations]\nminimap = true").unwrap();
        assert_eq!(config.animations.atlas, Animation::Auto);
        let config = parse("[animations]\nopening = false").unwrap();
        assert_eq!(config.animations.opening, Animation::Off);
        assert!(parse("[animations]\natlas = \"sometimes\"").is_err());
        assert!(parse("[animations]\nother = true").is_err());
        assert_eq!(
            CodexConfig::default().animations,
            CodexAnimations::default()
        );
    }
}

impl Default for ExplorerConfig {
    fn default() -> Self {
        Self {
            hide_gitignored: false,
            git_status: true,
            _width: Ignored,
            _icons: Ignored,
            _auto_reveal: Ignored,
        }
    }
}

/// A value that is read and dropped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Ignored;

impl<'de> Deserialize<'de> for Ignored {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer)?;
        Ok(Self)
    }
}

/// When a Markdown buffer opens in the render mode (see docs/guide/markdown/render-mode.md): when
/// browsing (the file tree, the command line, a link in the render mode), always, or never (the
/// toggle still works).
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkdownViewStartup {
    #[default]
    Browse,
    Always,
    Never,
}

/// When `vx` opens on the dashboard (fork feature): `"auto"`, `true` or `false`.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub enum DashboardStartup {
    /// Where it fits: in a local terminal; not under SSH nor on the Linux console. The rule is
    /// the shared one of animations, [`crate::animations::fit`].
    #[default]
    Auto,
    Always,
    Never,
}

impl DashboardStartup {
    /// Whether the dashboard opens, with the environment read by `var`.
    pub fn shows(self, var: impl Fn(&str) -> Option<String>) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Auto => crate::animations::fit(var),
        }
    }
}

impl From<bool> for DashboardStartup {
    fn from(on: bool) -> Self {
        if on {
            Self::Always
        } else {
            Self::Never
        }
    }
}

impl Serialize for DashboardStartup {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Always => serializer.serialize_bool(true),
            Self::Never => serializer.serialize_bool(false),
        }
    }
}

impl<'de> Deserialize<'de> for DashboardStartup {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Bool(bool),
            Text(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Bool(on) => Ok(on.into()),
            Raw::Text(text) if text == "auto" => Ok(Self::Auto),
            Raw::Text(text) => Err(serde::de::Error::custom(format!(
                "dashboard: expected true, false or \"auto\", found \"{text}\""
            ))),
        }
    }
}

#[cfg(test)]
mod dashboard_startup_tests {
    use super::DashboardStartup;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn auto_by_situation() {
        let auto = DashboardStartup::Auto;
        assert!(auto.shows(env(&[("TERM", "xterm-256color")])));
        assert!(auto.shows(env(&[])));
        for ssh in ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"] {
            assert!(
                !auto.shows(env(&[(ssh, "10.0.0.1 22"), ("TERM", "xterm")])),
                "{ssh}"
            );
        }
        // an empty variable is not set
        assert!(auto.shows(env(&[("SSH_TTY", "")])));
        assert!(!auto.shows(env(&[("TERM", "linux")])));
        // any other terminal name is fine: no list of names
        assert!(auto.shows(env(&[("TERM", "linux-something")])));
        assert!(auto.shows(env(&[("TERM", "dumb-but-local")])));
    }

    #[test]
    fn explicit_wins() {
        let ssh = [("SSH_TTY", "/dev/pts/1"), ("TERM", "linux")];
        assert!(DashboardStartup::Always.shows(env(&ssh)));
        assert!(!DashboardStartup::Never.shows(env(&[])));
    }

    #[test]
    fn config_values() {
        #[derive(serde::Deserialize)]
        struct Config {
            dashboard: DashboardStartup,
        }
        let parse = |text: &str| toml::from_str::<Config>(text).map(|config| config.dashboard);
        assert_eq!(parse("dashboard = true").unwrap(), DashboardStartup::Always);
        assert_eq!(parse("dashboard = false").unwrap(), DashboardStartup::Never);
        assert_eq!(
            parse("dashboard = \"auto\"").unwrap(),
            DashboardStartup::Auto
        );
        assert!(parse("dashboard = \"sometimes\"").is_err());
        assert_eq!(
            crate::editor::Config::default().dashboard,
            DashboardStartup::Auto
        );
    }
}

/// The background of the dashboard (fork feature).
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DashboardBackground {
    /// A vortex that spins while the dashboard is up.
    On,
    /// A vortex that spins like `On` while the dashboard loads, then slows down to a stop.
    /// `load`, its name before, still works.
    #[serde(alias = "load")]
    Settle,
    /// A full vortex that, once the dashboard loaded, flows into its eye and ends empty.
    Drain,
    /// No vortex until the dashboard loaded, then one that grows from the eye to the edges
    /// and stops there.
    Grow,
    /// Grows like `Grow`, then spins like `On`.
    #[default]
    GrowOn,
    /// A vortex that doesn't move.
    Static,
    /// No vortex.
    Off,
}
