//! `cargo xtask docs`: the tables of `docs/reference/` that come from the code.
//!
//! A page holds its prose, and between `<!-- generated: NAME -->` and `<!-- end -->` a table this
//! writes. [`outdated`] is what the test at the end asks: does a committed table differ from the
//! code?

use std::{collections::BTreeSet, fs};

use vortex_core::syntax::config::Configuration;
use vortex_term::{
    commands::{MappableCommand, TYPABLE_COMMAND_LIST},
    health::TsFeature,
    keymap::{self, KeyTrie, KeyTrieNode, Layer},
};
use vortex_view::{document::Mode, input::KeyEvent, keyboard::KeyCode};

use crate::{path, DynError};

/// The pages with generated tables.
const PAGES: &[&str] = &[
    "docs/reference/keymap.md",
    "docs/reference/commands.md",
    "docs/reference/language-support.md",
];

const START: &str = "<!-- generated: ";
const START_END: &str = " -->";
const END: &str = "<!-- end -->";

/// Menus with the keys of another one: `(menu, the one the page has)`.
const SAME: &[(&str, &str)] = &[("space w", "C-w"), ("Z", "z")];

/// Writes the tables of every page again.
pub fn write() -> Result<(), DynError> {
    for page in PAGES {
        let file = path::project_root().join(page);
        let text = fs::read_to_string(&file)?;
        let new = render(&text)?;
        if new != text {
            fs::write(&file, new)?;
            println!("{page} written");
        }
    }
    Ok(())
}

/// `text` with its tables as the code has them.
fn render(text: &str) -> Result<String, DynError> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(START) {
        let name = &rest[at + START.len()..];
        let name = &name[..name.find(START_END).ok_or("a marker isn't closed")?];
        let body = at + START.len() + name.len() + START_END.len();
        let end = (rest[body..].find(END)).ok_or_else(|| format!("no {END} after {name}"))?;
        out += &rest[..body];
        out += "\n\n";
        out += table(name)?.trim_end();
        out += "\n\n";
        out += END;
        rest = &rest[body + end + END.len()..];
    }
    Ok(out + rest)
}

/// The table called `name`.
fn table(name: &str) -> Result<String, DynError> {
    let mut words = name.split(' ');
    let table = match (words.next(), words.next()) {
        (Some("typed-commands"), None) => typed_commands(),
        (Some("bindable-commands"), None) => bindable_commands(),
        (Some("languages"), None) => languages()?,
        (Some("keys"), Some("select")) => select_keys(),
        (Some("keys"), Some(map)) => {
            let menu: Vec<&str> = words.collect();
            let maps = Maps::new();
            let root = maps.get(map).ok_or_else(|| format!("no keymap {map}"))?;
            match menu.is_empty() {
                true => root_keys(root),
                false => {
                    let keys = (menu.iter().map(|key| key.parse()))
                        .collect::<Result<Vec<KeyEvent>, _>>()
                        .map_err(|err| err.to_string())?;
                    let node = (root.search(&keys).and_then(KeyTrie::node))
                        .ok_or_else(|| format!("no menu {}", menu.join(" ")))?;
                    menu_keys(node, &keys)
                }
            }
        }
        _ => return Err(format!("no table {name}").into()),
    };
    Ok(table)
}

/// The default keymaps by the name of their table under `[keys]`.
struct Maps(Vec<(&'static str, KeyTrie)>);

impl Maps {
    fn new() -> Self {
        let mut modes = keymap::default();
        let mut layers = keymap::layers();
        let mut maps = Vec::new();
        for (name, mode) in [
            ("normal", Mode::Normal),
            ("select", Mode::Select),
            ("insert", Mode::Insert),
        ] {
            maps.extend(modes.remove(&mode).map(|map| (name, map)));
        }
        for layer in Layer::ALL {
            maps.extend(layers.remove(&layer).map(|map| (layer.name(), map)));
        }
        Self(maps)
    }

    fn get(&self, name: &str) -> Option<&KeyTrie> {
        (self.0.iter()).find_map(|(map, trie)| (*map == name).then_some(trie))
    }
}

/// One line of a table of keys: the keys that run a command.
struct Line {
    group: &'static str,
    keys: Vec<String>,
    doc: String,
    command: String,
}

/// The lines of `node`, whose menu is opened by `path`: those of the menus inside it too.
fn lines(node: &KeyTrieNode, path: &[KeyEvent], nested: bool) -> Vec<Line> {
    let mut found: Vec<Line> = Vec::new();
    for (key, trie) in node.iter() {
        let mut path = path.to_vec();
        path.push(*key);
        let group = node.groups.get(key).copied().unwrap_or_default();
        match trie {
            // the page says which menu has the same keys
            KeyTrie::Node(_) if SAME.iter().any(|(menu, _)| *menu == sequence(&path)) => (),
            KeyTrie::Node(inner) if nested => {
                found.extend(lines(inner, &path, nested).into_iter().map(|mut line| {
                    line.group = group;
                    line
                }))
            }
            KeyTrie::Node(_) => (),
            KeyTrie::MappableCommand(command) if command.name() == "no_op" => (),
            KeyTrie::MappableCommand(command) => {
                let keys = code(&sequence(&path));
                match (found.iter_mut())
                    .find(|line| line.command == command.name() && line.group == group)
                {
                    Some(line) => line.keys.push(keys),
                    None => found.push(Line {
                        group,
                        keys: vec![keys],
                        doc: cell(command.doc()),
                        command: command.name().to_string(),
                    }),
                }
            }
            KeyTrie::Sequence(_) => unreachable!("a default key runs one command"),
        }
    }
    found
}

fn keys_table(lines: &[Line]) -> String {
    let rows = lines
        .iter()
        .map(|line| vec![line.keys.join(", "), line.doc.clone(), code(&line.command)]);
    markdown_table(&["Key", "What it does", "Command"], rows)
}

/// The keys of a menu, a table for each of its groups.
fn menu_keys(node: &KeyTrieNode, path: &[KeyEvent]) -> String {
    grouped(lines(node, path, true))
}

/// The keys of a mode that aren't in a menu, a table for each subject when it has many.
fn root_keys(root: &KeyTrie) -> String {
    let node = root.node().expect("a keymap is a menu");
    let mut lines = lines(node, &[], false);
    if lines.len() > 60 {
        for line in &mut lines {
            line.group = subject(&line.command);
        }
        lines.sort_by_key(|line| SUBJECTS.iter().position(|(label, _)| *label == line.group));
    }
    grouped(lines)
}

fn grouped(lines: Vec<Line>) -> String {
    let mut groups: Vec<(&str, Vec<Line>)> = Vec::new();
    for line in lines {
        match groups.iter_mut().find(|(label, _)| *label == line.group) {
            Some((_, group)) => group.push(line),
            None => groups.push((line.group, vec![line])),
        }
    }
    let tables = groups.iter().map(|(label, lines)| match *label {
        "" => keys_table(lines),
        label => {
            let mut label = label.chars();
            let first = label.next().unwrap_or_default().to_uppercase();
            format!("**{first}{}**\n\n{}", label.as_str(), keys_table(lines))
        }
    });
    tables.collect::<Vec<_>>().join("\n")
}

/// The subjects of normal mode's keys, in the order of the page, and the commands of each: a name,
/// or the start of one with a `*`. A command that none has is among the last.
const SUBJECTS: &[(&str, &[&str])] = &[
    (
        "moving",
        &[
            "move_*",
            "find_*",
            "till_*",
            "goto_*",
            "page_*",
            "repeat_last_motion",
        ],
    ),
    (
        "history and bookmarks",
        &[
            "history_*",
            "next_bookmark",
            "prev_bookmark",
            "toggle_bookmark",
        ],
    ),
    (
        "changing text",
        &[
            "replace*",
            "switch_*",
            "insert_*",
            "append_mode",
            "open_below",
            "open_above",
            "delete_*",
            "change_*",
            "undo",
            "redo",
            "earlier",
            "later",
            "yank",
            "paste_*",
            "indent",
            "unindent",
            "format_selections",
            "join_*",
            "increment",
            "decrement",
            "toggle_comments",
            "select_register",
            "record_macro",
            "replay_macro",
        ],
    ),
    (
        "selecting",
        &[
            "select_mode",
            "select_regex",
            "select_all",
            "split_*",
            "merge_*",
            "collapse_selection",
            "flip_selections",
            "ensure_*",
            "copy_selection_*",
            "keep_*",
            "remove_*",
            "align_selections",
            "trim_selections",
            "rotate_*",
            "extend_*",
            "shrink_to_line_bounds",
        ],
    ),
    (
        "the syntax tree",
        &["expand_selection", "shrink_selection", "select_*"],
    ),
    ("searching", &["search*", "rsearch"]),
    ("shell commands", &["shell_*"]),
    ("everything else", &["*"]),
];

fn subject(command: &str) -> &'static str {
    let is = |pattern: &&str| match pattern.strip_suffix('*') {
        Some(start) => command.starts_with(start),
        None => command == *pattern,
    };
    // the syntax tree's motions are moves by their names
    if command.contains("parent_node") {
        return "the syntax tree";
    }
    let exact = |patterns: &[&str]| patterns.contains(&command);
    let found = (SUBJECTS.iter().find(|(_, patterns)| exact(patterns)))
        .or_else(|| (SUBJECTS.iter()).find(|(_, patterns)| patterns.iter().any(is)));
    found.expect("the last subject takes them all").0
}

/// Every key of `node` with its path and its command.
fn all_keys<'a>(
    node: &'a KeyTrieNode,
    path: &[KeyEvent],
    each: &mut impl FnMut(&[KeyEvent], &'a MappableCommand),
) {
    for (key, trie) in node.iter() {
        let mut path = path.to_vec();
        path.push(*key);
        match trie {
            KeyTrie::Node(inner) => all_keys(inner, &path, each),
            KeyTrie::MappableCommand(command) => each(&path, command),
            KeyTrie::Sequence(_) => unreachable!("a default key runs one command"),
        }
    }
}

/// The keys of select mode that do something else than in normal mode.
fn select_keys() -> String {
    let maps = Maps::new();
    let (normal, select) = (maps.get("normal").unwrap(), maps.get("select").unwrap());
    let mut lines: Vec<Line> = Vec::new();
    all_keys(select.node().unwrap(), &[], &mut |path, command| {
        let same = matches!(normal.search(path),
            Some(KeyTrie::MappableCommand(other)) if other.name() == command.name());
        if same {
            return;
        }
        let keys = code(&sequence(path));
        match lines.iter_mut().find(|line| line.command == command.name()) {
            Some(line) => line.keys.push(keys),
            None => lines.push(Line {
                group: "",
                keys: vec![keys],
                doc: cell(command.doc()),
                command: command.name().to_string(),
            }),
        }
    });
    keys_table(&lines)
}

fn typed_commands() -> String {
    let mut commands: Vec<_> = TYPABLE_COMMAND_LIST.iter().collect();
    commands.sort_by_key(|command| command.name);
    let rows = commands.iter().map(|command| {
        let aliases = command
            .aliases
            .iter()
            .map(|alias| code(&format!(":{alias}")));
        let mut doc = cell(command.doc);
        for flag in command.signature.flags {
            let short = flag.alias.map(|short| format!(", `-{short}`"));
            let short = short.unwrap_or_default();
            doc += &format!("<br>`--{}`{short}: {}", flag.name, cell(flag.doc));
        }
        vec![
            code(&format!(":{}", command.name)),
            aliases.collect::<Vec<_>>().join(", "),
            doc,
        ]
    });
    markdown_table(&["Command", "Short forms", "What it does"], rows)
}

fn bindable_commands() -> String {
    let maps = Maps::new();
    let mut bound: Vec<(&str, &str, String)> = Vec::new();
    for (map, trie) in &maps.0 {
        all_keys(trie.node().unwrap(), &[], &mut |path, command| {
            let name = MappableCommand::STATIC_COMMAND_LIST
                .iter()
                .map(|command| command.name())
                .find(|name| *name == command.name());
            bound.extend(name.map(|name| (name, *map, code(&sequence(path)))));
        });
    }
    let keys_of = |name: &str, map: &str| -> Vec<String> {
        let mut keys: Vec<String> = (bound.iter())
            .filter(|(command, its, _)| *command == name && *its == map)
            .map(|(_, _, keys)| keys.clone())
            .collect();
        // the simplest first
        keys.sort_by_key(|keys| (keys.len(), keys.clone()));
        keys
    };
    let mut commands: Vec<_> = MappableCommand::STATIC_COMMAND_LIST.iter().collect();
    commands.sort_by_key(|command| command.name());
    let rows = commands.iter().map(|command| {
        let name = command.name();
        let mut cells = Vec::new();
        let (normal, select) = (keys_of(name, "normal"), keys_of(name, "select"));
        match normal == select {
            true => cells.extend((!normal.is_empty()).then(|| normal.join(", "))),
            false => {
                for (mode, keys) in [("normal", normal), ("select", select)] {
                    cells
                        .extend((!keys.is_empty()).then(|| format!("{mode}: {}", keys.join(", "))));
                }
            }
        }
        for map in ["insert", "watch", "debug"] {
            let keys = keys_of(name, map);
            cells.extend((!keys.is_empty()).then(|| format!("{map}: {}", keys.join(", "))));
        }
        vec![code(name), cell(command.doc()), cells.join("; ")]
    });
    markdown_table(&["Command", "What it does", "Default keys"], rows)
}

fn languages() -> Result<String, DynError> {
    let features = TsFeature::all();
    let mut columns = vec!["Language"];
    columns.extend(features.iter().map(|feature| title(*feature)));
    columns.push("Language servers");
    let config: Configuration = vortex_core::config::default_lang_config();
    let ids: BTreeSet<&str> = (config.language.iter())
        .map(|language| language.language_id.as_str())
        .collect();
    let rows = ids.into_iter().map(|id| {
        let language = (config.language.iter())
            .find(|language| language.language_id == id)
            .expect("an id of the list");
        let mut row = vec![code(id)];
        for feature in features {
            let queries = path::ts_queries().join(id).join(feature.runtime_filename());
            row.push(if queries.exists() { "✓" } else { "" }.to_string());
        }
        let mut servers: Vec<String> = Vec::new();
        for server in &language.language_servers {
            let command = config.language_server.get(&server.name);
            let command = command.map(|server| code(&server.command));
            servers.extend(command.filter(|command| !servers.contains(command)));
        }
        row.push(servers.join(", "));
        row
    });
    Ok(markdown_table(&columns, rows))
}

fn title(feature: TsFeature) -> &'static str {
    match feature {
        TsFeature::Highlight => "Highlighting",
        TsFeature::TextObject => "Text objects",
        TsFeature::AutoIndent => "Indentation",
        TsFeature::Tags => "Symbols",
        TsFeature::RainbowBracket => "Rainbow brackets",
    }
}

/// Keys pressed one after another, as the documentation writes them: `gd`, but `space f`, `C-w n s`.
fn sequence(keys: &[KeyEvent]) -> String {
    let names = keys.iter().map(|key| match key.code {
        KeyCode::Char(char @ ('<' | '>' | '-')) if key.modifiers.is_empty() => char.to_string(),
        _ => key.to_string(),
    });
    let names: Vec<String> = names.collect();
    let plain = names.iter().all(|name| name.chars().count() == 1);
    names.join(if plain { "" } else { " " })
}

/// `text` as code in the cell of a table.
fn code(text: &str) -> String {
    let text = text.replace('|', "\\|");
    match text.contains('`') {
        true => format!("`` {text} ``"),
        false => format!("`{text}`"),
    }
}

/// `text` in the cell of a table: what looks like a tag isn't one, but in code it is written as is.
fn cell(text: &str) -> String {
    let pieces = text.trim().split('`').enumerate();
    let pieces = pieces.map(|(at, piece)| match at % 2 {
        0 => piece.replace('<', "&lt;").replace('\n', "<br>"),
        _ => piece.to_string(),
    });
    let text = pieces.collect::<Vec<_>>().join("`");
    text.replace('|', "\\|")
}

fn markdown_table(columns: &[&str], rows: impl Iterator<Item = Vec<String>>) -> String {
    let line = |cells: &[String]| {
        let cells = cells.iter().map(|cell| match cell.is_empty() {
            true => "  ".to_string(),
            false => format!(" {cell} "),
        });
        format!("|{}|\n", cells.collect::<Vec<_>>().join("|"))
    };
    let mut out = line(
        &columns
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>(),
    );
    out += &line(&vec!["---".to_string(); columns.len()]);
    rows.for_each(|row| out += &line(&row));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generated_tables_are_those_of_the_code() {
        for page in PAGES {
            let text = fs::read_to_string(path::project_root().join(page)).unwrap();
            assert!(
                render(&text).unwrap() == text,
                "{page} is out of date: run `cargo xtask docs`"
            );
        }
    }

    /// A menu that has no table on the page has the keys of one that does.
    #[test]
    fn every_default_key_is_in_the_reference() {
        let page = path::project_root().join("docs/reference/keymap.md");
        let page = fs::read_to_string(page).unwrap();
        let maps = Maps::new();
        let normal = maps.get("normal").unwrap();
        let menu = |keys: &str| {
            let keys: Vec<KeyEvent> = (keys.split(' ').map(|key| key.parse().unwrap())).collect();
            normal.search(&keys).unwrap()
        };
        for (menu_like, other) in SAME {
            let commands = |trie: &KeyTrie| {
                let mut commands = Vec::new();
                all_keys(trie.node().unwrap(), &[], &mut |path, command| {
                    commands.push((sequence(path), command.name().to_string()))
                });
                commands
            };
            assert_eq!(
                commands(menu(menu_like)),
                commands(menu(other)),
                "`{menu_like}` and `{other}` have the same keys, as docs/reference/keymap.md says"
            );
            assert!(page.contains(&format!("`{menu_like}`")), "{menu_like}");
        }
        for (map, trie) in &maps.0 {
            assert!(page.contains(&format!("{START}keys {map}")), "{map} mode");
            all_keys(trie.node().unwrap(), &[], &mut |path, command| {
                let keys = sequence(path);
                let same = SAME.iter().any(|(menu, _)| {
                    keys.starts_with(&format!("{menu} "))
                        || (keys.starts_with(menu) && *menu == "Z")
                });
                assert!(
                    same || command.name() == "no_op" || page.contains(&code(&keys)),
                    "{map} mode's `{keys}` ({}) is not in docs/reference/keymap.md",
                    command.name()
                );
            });
        }
    }
}
