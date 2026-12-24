//! What keeps `docs/` true, as `docs/development/documentation.md` describes it:
//!
//! - every relative link and anchor leads somewhere, and the index has every page;
//! - the configuration reference has every setting, with the default the code has, and nothing the
//!   code doesn't know;
//! - the page of every screen and list has the keys of its `?` help;
//! - the pages describe Vortex, not its pull requests.
//!
//! The tables of the default keys and of the commands are written by `cargo xtask docs`, and
//! checked by its own tests.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::Value;

mod sources;

const CONFIGURATION: &str = "docs/reference/configuration.md";
const KEYMAP: &str = "docs/reference/keymap.md";

/// The pages of `docs/`, by their path from the root of the repository.
fn pages() -> Option<Vec<(String, String)>> {
    sources::tracked("docs/*.md")
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// The lines of a page that aren't in a code block, with their numbers.
fn prose(text: &str) -> Vec<(usize, &str)> {
    let mut fence: Option<&str> = None;
    let mut lines = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let start = line.trim_start();
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| start.starts_with(mark));
        match (fence, mark) {
            (None, Some(mark)) => fence = Some(mark),
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, None) => lines.push((number + 1, line)),
            _ => (),
        }
    }
    lines
}

/// `line` without its code spans.
fn without_code(line: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new("``[^`].*?``|`[^`]*`").unwrap());
    CODE.replace_all(line, "code").into_owned()
}

/// The anchors of a page: its headings' as GitHub makes them.
fn anchors(text: &str) -> BTreeSet<String> {
    let link = Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut anchors = BTreeSet::new();
    for (_, line) in prose(text) {
        let title = line.trim_start_matches('#');
        if title.len() == line.len() || !title.starts_with(' ') {
            continue;
        }
        let title = link.replace_all(title.trim(), "$1").to_lowercase();
        let slug: String = (title.chars())
            .filter(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
            .map(|char| if char == ' ' { '-' } else { char })
            .collect();
        let count = seen.entry(slug.clone()).or_default();
        anchors.insert(match *count {
            0 => slug,
            again => format!("{slug}-{again}"),
        });
        *count += 1;
    }
    anchors
}

/// `path` without its `.` and `..`.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => (),
            part => out.push(part),
        }
    }
    out
}

/// The relative links of a page: the line, the path from the root and the anchor.
fn links(page: &str, text: &str) -> Vec<(usize, PathBuf, Option<String>)> {
    let link = Regex::new(r"\]\(([^)\s]+)\)").unwrap();
    let folder = Path::new(page).parent().unwrap();
    let mut links = Vec::new();
    for (number, line) in prose(text) {
        for found in link.captures_iter(&without_code(line)) {
            let target = &found[1];
            if target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let (path, anchor) = match target.split_once('#') {
                Some((path, anchor)) => (path, Some(anchor.to_string())),
                None => (target, None),
            };
            let path = match path {
                "" => PathBuf::from(page),
                path => normal(&folder.join(path)),
            };
            links.push((number, path, anchor));
        }
    }
    links
}

#[test]
fn every_link_leads_somewhere() {
    let Some(pages) = pages() else { return };
    let mut broken = Vec::new();
    let mut headings: HashMap<PathBuf, BTreeSet<String>> = HashMap::new();
    let others = ["CLAUDE.md", "AGENTS.md"].map(|file| {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        (file.to_string(), text)
    });
    for (page, text) in pages.iter().chain(&others) {
        for (number, path, anchor) in links(page, text) {
            let target = root().join(&path);
            let at = format!("{page}:{number}: {}", path.display());
            if !target.exists() {
                broken.push(format!("{at} doesn't exist"));
                continue;
            }
            let Some(anchor) = anchor else { continue };
            // (a line of a source file has none to check)
            if path.extension().is_some_and(|extension| extension == "md") {
                let headings = headings
                    .entry(path)
                    .or_insert_with(|| anchors(&std::fs::read_to_string(target).unwrap()));
                if !headings.contains(&anchor) {
                    broken.push(format!("{at} has no heading for #{anchor}"));
                }
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn the_index_has_every_page() {
    let Some(pages) = pages() else { return };
    let index = "docs/README.md";
    let mut missing = Vec::new();
    for (page, _) in &pages {
        // (`docs/CONTRIBUTING.md` is where GitHub looks: it leads to the page)
        if [index, "docs/CONTRIBUTING.md"].contains(&page.as_str()) {
            continue;
        }
        // a folder of the reference can have an index of its own
        let own = format!("{}/README.md", page.rsplit_once('/').unwrap().0);
        let linked = (pages.iter())
            .filter(|(from, _)| from == index || (*from == own && from != page))
            .any(|(from, text)| {
                (links(from, text).iter()).any(|(_, path, _)| path == Path::new(page))
            });
        if !linked {
            missing.push(page);
        }
    }
    assert!(missing.is_empty(), "not in {index}: {missing:?}");
}

/// A row of a settings table: the setting, the default as written, and the line.
struct Row {
    default: String,
    line: usize,
}

/// The settings of the configuration reference, by the path of their table (`editor.search`) and
/// their name.
fn documented() -> BTreeMap<(String, String), Row> {
    let text = std::fs::read_to_string(root().join(CONFIGURATION)).unwrap();
    let cells = Regex::new(r"(?:\\\||[^|])+").unwrap();
    let mut rows = BTreeMap::new();
    let mut table = String::new();
    let mut table_level = 0;
    let mut settings = false;
    for (line, text) in prose(&text) {
        if text.starts_with('#') {
            let heading = text.trim_start_matches('#');
            let level = text.len() - heading.len();
            let name =
                (heading.trim().strip_prefix("`[")).and_then(|heading| heading.strip_suffix("]`"));
            // (the settings of a table can be in parts, under headings of their own)
            if name.is_some() || level <= table_level {
                table = name.unwrap_or_default().to_string();
                table_level = level;
            }
        }
        if !text.starts_with('|') {
            settings = false;
            continue;
        }
        let row: Vec<&str> = (cells.find_iter(text).map(|cell| cell.as_str().trim())).collect();
        if row == ["Setting", "Type", "Default", "What it does"] {
            settings = true;
            continue;
        }
        if !settings || table.is_empty() || row[0].starts_with("---") {
            continue;
        }
        assert_eq!(
            row.len(),
            4,
            "{CONFIGURATION}:{line}: a setting has four cells: {row:?}"
        );
        let name = row[0].trim_matches('`').to_string();
        let default = row[2].trim_matches('`').replace("\\|", "|");
        let known = rows.insert((table.clone(), name.clone()), Row { default, line });
        assert!(
            known.is_none(),
            "{CONFIGURATION}:{line}: `{name}` is there twice"
        );
    }
    rows
}

/// The settings of the code with their defaults, by their table and their name.
fn settings(table: &str, value: &Value, out: &mut BTreeMap<(String, String), Value>) {
    for (name, value) in value.as_object().into_iter().flatten() {
        out.insert((table.to_string(), name.clone()), value.clone());
        settings(&format!("{table}.{name}"), value, out);
    }
}

/// What a default configuration doesn't say: settings that are left out while they are unset, and
/// the forms of a table that isn't the default.
const UNSET: &str = r#"
[terminal]
command = "terminal"
args = ["-e"]

[whitespace.render]
default = "all"
space = "all"
nbsp = "all"
nnbsp = "all"
tab = "all"
newline = "all"

[clipboard-provider.custom]
yank = { command = "yank" }
paste = { command = "paste" }
yank-primary = { command = "yank" }
paste-primary = { command = "paste" }
"#;

/// The older names of settings, which a configuration is never written with.
const ALIASES: &[(&str, &str)] = &[("editor.terminal", "height")];

/// The default configuration, and every setting the code has with its default (null when unset).
fn known() -> (
    vortex_view::editor::Config,
    BTreeMap<(String, String), Value>,
) {
    let config = vortex_view::editor::Config::default();
    let unset: vortex_view::editor::Config = toml::from_str(UNSET).unwrap();
    let mut known = BTreeMap::new();
    settings("editor", &serde_json::to_value(&unset).unwrap(), &mut known);
    known.values_mut().for_each(|value| *value = Value::Null);
    settings(
        "editor",
        &serde_json::to_value(&config).unwrap(),
        &mut known,
    );
    for (table, name) in ALIASES {
        known.insert((table.to_string(), name.to_string()), Value::Null);
    }
    (config, known)
}

#[test]
fn the_configuration_reference_is_the_codes() {
    let (config, known) = known();
    let documented = documented();

    let mut wrong = Vec::new();
    for (table, name) in known.keys() {
        // a table of the code that the page explains as one value (a map of names to commands)
        let inside = (table.rsplit_once('.'))
            .map(|(parent, name)| (parent.to_string(), name.to_string()))
            .and_then(|parent| documented.get(&parent))
            .is_some_and(|row| row.default != "see below");
        if !inside && !documented.contains_key(&(table.clone(), name.clone())) {
            wrong.push(format!("`{name}` of `[{table}]` is missing"));
        }
    }
    for ((table, name), Row { default, line }) in &documented {
        if table != "editor" && !table.starts_with("editor.") {
            continue;
        }
        let at = format!("{CONFIGURATION}:{line}: `{name}` of `[{table}]`");
        let Some(value) = known.get(&(table.clone(), name.clone())) else {
            wrong.push(format!("{at} is unknown to the code"));
            continue;
        };
        let default = match default.as_str() {
            "see below" if value.is_object() || value.is_null() => continue,
            "depends" => continue,
            "unset" if value.is_null() => continue,
            default => default,
        };
        // what the configuration would be with the default written out
        let text = format!("[{table}]\n{name} = {default}\n");
        let changed = (toml::from_str::<HashMap<String, toml::Value>>(&text))
            .and_then(|mut file| file.remove("editor").unwrap().try_into());
        match changed {
            Ok(changed) => {
                let changed: vortex_view::editor::Config = changed;
                if changed != config {
                    wrong.push(format!("{at}: the default is {value}, not {default}"));
                }
            }
            Err(error) => wrong.push(format!("{at}: `{default}` is no value for it: {error}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Where a screen or a list says its keys for its `?` help, and its page, with the others that share
/// them.
const HELP: &[(&str, &[&str])] = &[
    ("ui/picker/options.rs", &["guide/pickers.md"]),
    ("ui/explorer.rs", &["guide/file-tree.md"]),
    ("history.rs", &["guide/history-and-bookmarks.md"]),
    ("commands/hex.rs", &["guide/hex-view.md"]),
    ("markdown_view.rs", &["guide/markdown/render-mode.md"]),
    ("markdown_links/goto.rs", &["guide/markdown/links.md"]),
    ("markdown_links/scan.rs", &["guide/markdown/links.md"]),
    ("ui/diff_view/render.rs", &["guide/git/diff-view.md"]),
    ("ui/commit_message.rs", &["guide/git/commit-log.md"]),
    (
        "commands/git_log.rs",
        &[
            "guide/git/commit-log.md",
            "guide/git/line-and-file-history.md",
        ],
    ),
    ("commands/changes.rs", &["guide/git/uncommitted-changes.md"]),
    ("commands/worktrees.rs", &["guide/git/worktrees.md"]),
    ("debug/panel.rs", &["guide/debugging/panel.md"]),
    (
        "codex/screen.rs",
        &[
            "guide/codex/README.md",
            "guide/codex/the-index.md",
            "guide/codex/atlas.md",
        ],
    ),
    ("codex/folio/keys.rs", &["guide/codex/folios.md"]),
    ("archive/keys.rs", &["guide/codex/archive.md"]),
];

/// The keys of a help's row (`"Enter C-g"`, `"gg ge, G"`, `"0-9"`), as the pages write them.
fn help_keys(row: &str) -> Option<Vec<String>> {
    let key = Regex::new(r"^((C|A|S)-)?(\S|[a-z][a-z]|[a-z]+|\]c|\[c)$").unwrap();
    (row.split([' ', '/']).map(|key| key.trim_end_matches(',')))
        .filter(|key| !key.is_empty() && *key != "...")
        .map(|part| {
            let part = match part {
                "1-5" => "1",
                "0-9" => "0",
                part => part,
            };
            let part = (part.replace("Enter", "ret").replace("Esc", "esc"))
                .replace("Tab", "tab")
                .replace("Home", "home")
                .replace("End", "end")
                .replace('↓', "down")
                .replace('↑', "up");
            (part == ":w" || key.is_match(&part)).then_some(part)
        })
        .collect()
}

#[test]
fn the_keys_of_every_screen_are_on_its_page() {
    let Some(code) = sources::tracked("vortex-term/src/*.rs") else {
        return;
    };
    let read = |file: &str| std::fs::read_to_string(root().join("docs").join(file)).unwrap();
    let row = Regex::new(r#"\(\s*"([^"]+)",\s*"[^"]*",?\s*\)"#).unwrap();
    let span = Regex::new("`` ([^`]|`[^`])+ ``|`[^`]+`").unwrap();
    let keymap = read("reference/keymap.md");
    let mut missing = Vec::new();
    for (file, text) in &code {
        let file = file.strip_prefix("vortex-term/src/").unwrap_or(file);
        let text = text.split("\n#[cfg(test)]").next().unwrap();
        // the box itself, and the boxes made of the keys of a keymap
        let has_help = (text.contains("KeyHelp::new(") || text.contains(".with_help("))
            && file != "ui/keyhelp.rs";
        let Some((_, pages)) = HELP.iter().find(|(source, _)| *source == file) else {
            if has_help {
                missing.push(format!("{file}: its `?` help isn't in HELP of this test"));
            }
            continue;
        };
        let page = pages[0];
        if !keymap.contains(&format!("](../{page})")) {
            missing.push(format!("{page}: not among the screens of {KEYMAP}"));
        }
        let pages: String = pages.iter().map(|page| read(page)).collect();
        let written: BTreeSet<&str> = (prose(&pages).into_iter())
            .flat_map(|(_, line)| span.find_iter(line))
            .flat_map(|span| span.as_str().trim_matches('`').split_whitespace())
            .collect();
        for keys in row.captures_iter(text).map(|row| row[1].to_string()) {
            for key in help_keys(&keys).into_iter().flatten() {
                // (this help has the terminal under the wrong key: it is `C-space`)
                if (file, key.as_str()) == ("debug/panel.rs", "C-t") {
                    continue;
                }
                if !written.contains(key.as_str()) {
                    missing.push(format!("{page}: `{key}` of {file} (`{keys}`)"));
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn the_pages_describe_vortex_not_its_history() {
    let Some(pages) = pages() else { return };
    let request = Regex::new(r"(^|[\s(\[])#\d+\b").unwrap();
    let mut hits = Vec::new();
    for (page, text) in &pages {
        if page == "docs/credits.md" {
            continue;
        }
        for (number, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            let phrase = (["this fork", "fork.md", "fork feature"].into_iter())
                .find(|phrase| lower.contains(phrase));
            if let Some(phrase) = phrase {
                hits.push(format!("{page}:{}: \"{phrase}\": {line}", number + 1));
            }
        }
        for (number, line) in prose(text) {
            if request.is_match(&without_code(line)) {
                hits.push(format!("{page}:{number}: a pull request: {line}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "say what Vortex does; the report of the work goes in the pull request:\n{}",
        hits.join("\n")
    );
}
