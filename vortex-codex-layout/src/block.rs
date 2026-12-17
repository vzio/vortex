//! A Folio diagram as text (this fork): the body of a ```` ```codex ```` block in a Folio
//! document. Line-based, so that it can be written and fixed by hand, and diffed in git.
//!
//! ```text
//! codex 1
//! file 0,0 src/main.rs
//! file 1,0 src/auth.rs
//! fn 1,1 src/auth.rs > Session > open
//! fn 2,1 src/db.rs > query
//! rel imports src/main.rs -> src/auth.rs
//! rel calls src/auth.rs > Session > open -> src/db.rs > query
//!   label every request
//! rel uses src/main.rs -> src/log.rs
//!   hidden
//! mine uses src/main.rs -> src/db.rs
//!   note through the pool, which no server sees
//! ```
//!
//! - **The version line** comes first: `codex 1`.
//! - **An item** is its kind, its slot on the page (`column,row`, optional) and its path in
//!   Codex (the path last, as it may hold spaces): `fn 1,1 src/auth.rs > Session > open`. The
//!   kinds: `file`, `type`, `interface`, `fn`, `method`, `member`, `package`, `part`, and `item`
//!   when it isn't known (Codex's model tells it). A package is named alone (`package serde`),
//!   a part of one under it (`part serde > Serialize`).
//! - **A relation** is `rel` (the server's: found by a language server, tree-sitter or git) or
//!   `mine` (written by you), its kind (`imports`, `calls`, `implements`, `uses`, `type-of`,
//!   `changes-with`) and its two ends by their paths, `from -> to`.
//! - **Under a relation**, indented: `label <text>` (drawn on its line), `note <text>` (in the
//!   info line and the export), `hidden` (kept, not drawn).
//! - `#` starts a comment line.
//!
//! [`write`] puts items in slot order and relations sorted, so that a change makes a small diff,
//! and `parse` then `write` gives back what Vortex wrote. A line it doesn't understand is kept as
//! it is, where it was (after the line before it), and reported ([`Problem`]); never dropped.

use std::collections::BTreeMap;

use crate::folio::{ItemKind, RelationKind, Slot};

/// The version this Vortex writes, and reads in full.
pub const VERSION: u32 = 1;

/// An item of a diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockItem {
    /// `None` for `item`: the model tells.
    pub kind: Option<ItemKind>,
    pub slot: Option<Slot>,
    /// Its path in Codex's graph (a package's and a part's with their leading ` > `, as the
    /// graph has them).
    pub path: String,
}

/// A relation of a diagram.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockRelation {
    pub from: String,
    pub to: String,
    pub kind: RelationKind,
    /// Written by you, not found by a server.
    pub mine: bool,
    pub hidden: bool,
    pub label: Option<String>,
    pub note: Option<String>,
}

impl BlockRelation {
    /// What it is, apart from its annotations: two relations with the same key are one.
    pub fn key(&self) -> (String, String, RelationKind, bool) {
        (self.from.clone(), self.to.clone(), self.kind, self.mine)
    }
}

/// Where a line Vortex doesn't take as an item or a relation stays: after the line it followed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Anchor {
    /// Before every item (after the version line).
    Top,
    Item(String),
    Relation(String, String, RelationKind, bool),
}

/// A line kept as it is: a comment, a blank line, or one Vortex doesn't understand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub anchor: Anchor,
    pub text: String,
    /// Why it isn't understood; `None` for a comment or a blank line.
    pub problem: Option<String>,
}

/// A diagram: a Folio as a block's text says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    /// The version line's (a later one is read as far as this Vortex can).
    pub version: u32,
    pub items: Vec<BlockItem>,
    pub relations: Vec<BlockRelation>,
    pub kept: Vec<Kept>,
}

impl Default for Diagram {
    fn default() -> Self {
        Self {
            version: VERSION,
            items: Vec::new(),
            relations: Vec::new(),
            kept: Vec::new(),
        }
    }
}

/// A line of a block that isn't understood: its number in the block (0 is the version line) and
/// why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub text: String,
    pub why: String,
}

impl Diagram {
    pub fn item(&self, path: &str) -> Option<&BlockItem> {
        self.items.iter().find(|item| item.path == path)
    }

    /// The problems of its kept lines, and of what it says (a relation to a path that isn't
    /// an item), with their lines in the block as [`write`] writes it.
    pub fn problems(&self) -> Vec<Problem> {
        let text = write(self);
        let (_, problems) = parse(&text);
        problems
    }
}

/// An item kind's word in a block.
pub fn kind_word(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::File => "file",
        ItemKind::Type => "type",
        ItemKind::Interface => "interface",
        ItemKind::Function => "fn",
        ItemKind::Method => "method",
        ItemKind::Member => "member",
        ItemKind::Package => "package",
        ItemKind::Part => "part",
    }
}

fn kind_of_word(word: &str) -> Option<Option<ItemKind>> {
    Some(Some(match word {
        "file" => ItemKind::File,
        "type" => ItemKind::Type,
        "interface" => ItemKind::Interface,
        "fn" => ItemKind::Function,
        "method" => ItemKind::Method,
        "member" => ItemKind::Member,
        "package" => ItemKind::Package,
        "part" => ItemKind::Part,
        "item" => return Some(None),
        _ => return None,
    }))
}

/// A relation kind's word in a block.
pub fn relation_word(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::Implements => "implements",
        RelationKind::Calls => "calls",
        RelationKind::TypeOf => "type-of",
        RelationKind::Imports => "imports",
        RelationKind::Uses => "uses",
        RelationKind::ChangesWith => "changes-with",
    }
}

fn relation_of_word(word: &str) -> Option<RelationKind> {
    RelationKind::ALL
        .into_iter()
        .find(|&kind| relation_word(kind) == word)
}

/// A path as the block writes it: a package's and a part's without the graph's leading ` > `.
fn path_out(path: &str) -> &str {
    path.strip_prefix(" > ").unwrap_or(path)
}

/// A path of the block as the graph has it, for an item of `kind` (a package's and a part's
/// with the leading ` > `).
pub fn path_in(path: &str, kind: Option<ItemKind>) -> String {
    match kind {
        Some(ItemKind::Package | ItemKind::Part) if !path.starts_with(" > ") => {
            format!(" > {path}")
        }
        _ => path.to_string(),
    }
}

fn slot_of(word: &str) -> Option<Slot> {
    let (column, row) = word.split_once(',')?;
    Some(Slot {
        column: column.parse().ok()?,
        row: row.parse().ok()?,
    })
}

/// Reads a block's text: what it understands, and the lines it doesn't (kept, and reported).
pub fn parse(text: &str) -> (Diagram, Vec<Problem>) {
    let mut diagram = Diagram::default();
    let mut problems = Vec::new();
    let mut anchor = Anchor::Top;
    // the relation that attribute lines go to (an index into `relations`)
    let mut current: Option<usize> = None;
    let mut seen_version = false;
    // a relation's ends are checked once every item is read
    let mut relation_lines: Vec<(usize, usize, String)> = Vec::new();
    let keep = |diagram: &mut Diagram,
                problems: &mut Vec<Problem>,
                anchor: &Anchor,
                number: usize,
                line: &str,
                why: Option<String>| {
        if let Some(why) = &why {
            problems.push(Problem {
                line: number,
                text: line.to_string(),
                why: why.clone(),
            });
        }
        diagram.kept.push(Kept {
            anchor: anchor.clone(),
            text: line.to_string(),
            problem: why,
        });
    };
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if !seen_version && !trimmed.is_empty() && !trimmed.starts_with('#') {
            seen_version = true;
            if let Some(version) = trimmed.strip_prefix("codex ") {
                match version.trim().parse::<u32>() {
                    Ok(version) => {
                        diagram.version = version;
                        if version > VERSION {
                            problems.push(Problem {
                                line: number,
                                text: line.to_string(),
                                why: format!(
                                    "written for codex {version}: this Vortex reads codex {VERSION}"
                                ),
                            });
                        }
                    }
                    Err(_) => keep(
                        &mut diagram,
                        &mut problems,
                        &anchor,
                        number,
                        line,
                        Some("not a version: `codex 1`".into()),
                    ),
                }
                continue;
            }
            problems.push(Problem {
                line: number,
                text: line.to_string(),
                why: format!("no version line: read as `codex {VERSION}`"),
            });
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            keep(&mut diagram, &mut problems, &anchor, number, line, None);
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        if indented {
            let Some(at) = current else {
                keep(
                    &mut diagram,
                    &mut problems,
                    &anchor,
                    number,
                    line,
                    Some("an indented line belongs under a relation".into()),
                );
                continue;
            };
            let relation = &mut diagram.relations[at];
            let (word, rest) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
            let rest = rest.trim();
            match word {
                "hidden" if rest.is_empty() && !relation.hidden => relation.hidden = true,
                "label" if !rest.is_empty() && relation.label.is_none() => {
                    relation.label = Some(rest.to_string())
                }
                "note" if !rest.is_empty() && relation.note.is_none() => {
                    relation.note = Some(rest.to_string())
                }
                "hidden" | "label" | "note" => keep(
                    &mut diagram,
                    &mut problems,
                    &anchor,
                    number,
                    line,
                    Some(format!("a second or empty `{word}`")),
                ),
                _ => keep(
                    &mut diagram,
                    &mut problems,
                    &anchor,
                    number,
                    line,
                    Some(format!(
                        "not `label <text>`, `note <text>` or `hidden`: `{word}`"
                    )),
                ),
            }
            continue;
        }
        current = None;
        let (word, rest) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
        if word == "rel" || word == "mine" {
            match relation_of(rest.trim(), word == "mine") {
                Ok(relation) => {
                    let key = relation.key();
                    if diagram.relations.iter().any(|other| other.key() == key) {
                        keep(
                            &mut diagram,
                            &mut problems,
                            &anchor,
                            number,
                            line,
                            Some("the same relation twice".into()),
                        );
                        continue;
                    }
                    anchor = Anchor::Relation(key.0, key.1, key.2, key.3);
                    relation_lines.push((number, diagram.relations.len(), line.to_string()));
                    current = Some(diagram.relations.len());
                    diagram.relations.push(relation);
                }
                Err(why) => keep(
                    &mut diagram,
                    &mut problems,
                    &anchor,
                    number,
                    line,
                    Some(why),
                ),
            }
            continue;
        }
        match kind_of_word(word) {
            Some(kind) => {
                let rest = rest.trim();
                let (slot, path) = match rest.split_once(' ') {
                    Some((first, path)) => match slot_of(first) {
                        Some(slot) => (Some(slot), path.trim()),
                        None => (None, rest),
                    },
                    None => (None, rest),
                };
                if path.is_empty() {
                    keep(
                        &mut diagram,
                        &mut problems,
                        &anchor,
                        number,
                        line,
                        Some(format!("`{word}` without a path")),
                    );
                    continue;
                }
                let path = path_in(path, kind);
                if diagram.item(&path).is_some() {
                    keep(
                        &mut diagram,
                        &mut problems,
                        &anchor,
                        number,
                        line,
                        Some("the same item twice".into()),
                    );
                    continue;
                }
                anchor = Anchor::Item(path.clone());
                diagram.items.push(BlockItem { kind, slot, path });
            }
            None => keep(
                &mut diagram,
                &mut problems,
                &anchor,
                number,
                line,
                Some(format!(
                    "not an item (`file`, `fn`, `type`...) or a relation (`rel`, `mine`): `{word}`"
                )),
            ),
        }
    }
    // a relation whose end isn't an item is kept, and reported
    for (number, at, line) in relation_lines {
        let relation = &diagram.relations[at];
        for end in [&relation.from, &relation.to] {
            let known = diagram
                .items
                .iter()
                .any(|item| &item.path == end || path_out(&item.path) == end);
            if !known {
                problems.push(Problem {
                    line: number,
                    text: line.clone(),
                    why: format!("{end} isn't an item of the diagram"),
                });
            }
        }
    }
    // relations name packages as items do
    let packages: BTreeMap<String, String> = diagram
        .items
        .iter()
        .filter(|item| item.path.starts_with(" > "))
        .map(|item| (path_out(&item.path).to_string(), item.path.clone()))
        .collect();
    for relation in &mut diagram.relations {
        for end in [&mut relation.from, &mut relation.to] {
            if let Some(path) = packages.get(end.as_str()) {
                *end = path.clone();
            }
        }
    }
    for kept in &mut diagram.kept {
        if let Anchor::Relation(from, to, _, _) = &mut kept.anchor {
            for end in [from, to] {
                if let Some(path) = packages.get(end.as_str()) {
                    *end = path.clone();
                }
            }
        }
    }
    problems.sort_by_key(|problem| problem.line);
    (diagram, problems)
}

fn relation_of(rest: &str, mine: bool) -> Result<BlockRelation, String> {
    let Some((word, ends)) = rest.split_once(' ') else {
        return Err("a relation is `rel <kind> <from> -> <to>`".into());
    };
    let Some(kind) = relation_of_word(word) else {
        return Err(format!(
            "not a relation kind: `{word}` (imports, calls, implements, uses, type-of, changes-with)"
        ));
    };
    let Some((from, to)) = ends.split_once(" -> ") else {
        return Err("a relation's ends are `<from> -> <to>`".into());
    };
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() || to.is_empty() {
        return Err("a relation's ends are `<from> -> <to>`".into());
    }
    if from == to {
        return Err("a relation joins two items".into());
    }
    Ok(BlockRelation {
        from: from.to_string(),
        to: to.to_string(),
        kind,
        mine,
        hidden: false,
        label: None,
        note: None,
    })
}

/// The items in slot order (by column, then row; those without a slot last, in their order).
fn sorted_items(diagram: &Diagram) -> Vec<&BlockItem> {
    let mut items: Vec<(usize, &BlockItem)> = diagram.items.iter().enumerate().collect();
    items.sort_by_key(|&(at, item)| match item.slot {
        Some(slot) => (0, slot.column, slot.row, 0),
        None => (1, 0, 0, at),
    });
    items.into_iter().map(|(_, item)| item).collect()
}

/// The relations sorted: the server's first, then yours; each by its ends, then its kind.
fn sorted_relations(diagram: &Diagram) -> Vec<&BlockRelation> {
    let mut relations: Vec<&BlockRelation> = diagram.relations.iter().collect();
    relations.sort_by(|a, b| {
        (a.mine, path_out(&a.from), path_out(&a.to), a.kind).cmp(&(
            b.mine,
            path_out(&b.from),
            path_out(&b.to),
            b.kind,
        ))
    });
    relations
}

/// The block's text: the version line, the items in slot order, the relations sorted, each
/// kept line after the line it followed (or at the end when that line is gone).
pub fn write(diagram: &Diagram) -> String {
    let mut out = format!("codex {}\n", diagram.version);
    let mut placed = vec![false; diagram.kept.len()];
    let kept_after = |out: &mut String, anchor: &Anchor, placed: &mut Vec<bool>| {
        for (at, kept) in diagram.kept.iter().enumerate() {
            if !placed[at] && &kept.anchor == anchor {
                placed[at] = true;
                out.push_str(&kept.text);
                out.push('\n');
            }
        }
    };
    kept_after(&mut out, &Anchor::Top, &mut placed);
    for item in sorted_items(diagram) {
        let word = item.kind.map_or("item", kind_word);
        match item.slot {
            Some(slot) => out.push_str(&format!(
                "{word} {},{} {}\n",
                slot.column,
                slot.row,
                path_out(&item.path)
            )),
            None => out.push_str(&format!("{word} {}\n", path_out(&item.path))),
        }
        kept_after(&mut out, &Anchor::Item(item.path.clone()), &mut placed);
    }
    for relation in sorted_relations(diagram) {
        out.push_str(&format!(
            "{} {} {} -> {}\n",
            if relation.mine { "mine" } else { "rel" },
            relation_word(relation.kind),
            path_out(&relation.from),
            path_out(&relation.to)
        ));
        if let Some(label) = &relation.label {
            out.push_str(&format!("  label {label}\n"));
        }
        if let Some(note) = &relation.note {
            out.push_str(&format!("  note {note}\n"));
        }
        if relation.hidden {
            out.push_str("  hidden\n");
        }
        let (from, to, kind, mine) = relation.key();
        kept_after(
            &mut out,
            &Anchor::Relation(from, to, kind, mine),
            &mut placed,
        );
    }
    // what followed a line that is gone
    for (at, kept) in diagram.kept.iter().enumerate() {
        if !placed[at] {
            out.push_str(&kept.text);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "codex 1
file 0,0 src/main.rs
file 1,0 src/auth.rs
fn 1,1 src/auth.rs > Session > open
fn 2,1 src/db.rs > query
package 2,2 serde
part 3,2 serde > Serialize
rel calls src/auth.rs > Session > open -> src/db.rs > query
  label every request
rel imports src/main.rs -> serde
rel imports src/main.rs -> src/auth.rs
rel uses src/main.rs -> src/db.rs > query
  hidden
mine uses src/main.rs -> src/db.rs > query
  note through the pool, which no server sees
";

    #[test]
    fn what_vortex_wrote_round_trips() {
        let (diagram, problems) = parse(EXAMPLE);
        assert_eq!(problems, Vec::new());
        assert_eq!(diagram.items.len(), 6);
        assert_eq!(diagram.relations.len(), 5);
        assert_eq!(write(&diagram), EXAMPLE);
        // a package keeps the graph's form inside, and its name in the text
        assert_eq!(diagram.items[4].path, " > serde");
        assert_eq!(diagram.relations[1].to, " > serde");
        let (again, _) = parse(&write(&diagram));
        assert_eq!(again, diagram);
    }

    #[test]
    fn writing_sorts_items_by_slot_and_relations_by_ends() {
        let text = "codex 1
mine calls b.rs > g -> a.rs > f
rel calls b.rs > g -> a.rs > f
fn 1,0 b.rs > g
item a.rs > f
fn 0,0 a.rs > h
rel calls a.rs > h -> b.rs > g
";
        let (diagram, problems) = parse(text);
        assert_eq!(problems, Vec::new());
        assert_eq!(
            write(&diagram),
            "codex 1
fn 0,0 a.rs > h
fn 1,0 b.rs > g
item a.rs > f
rel calls a.rs > h -> b.rs > g
rel calls b.rs > g -> a.rs > f
mine calls b.rs > g -> a.rs > f
"
        );
    }

    #[test]
    fn lines_not_understood_are_kept_where_they_were_and_reported() {
        let text = "codex 1
file 0,0 src/a.rs
filee 0,1 src/b.rs
# why these two
rel imports src/a.rs -> src/c.rs
  lable hot
rel uses src/a.rs src/b.rs
";
        let (diagram, problems) = parse(text);
        let whys: Vec<(usize, &str)> = problems
            .iter()
            .map(|problem| (problem.line, problem.why.as_str()))
            .collect();
        assert_eq!(whys.len(), 4, "{whys:?}");
        assert_eq!(whys[0].0, 2);
        assert!(whys[0].1.starts_with("not an item"));
        assert_eq!(whys[1], (4, "src/c.rs isn't an item of the diagram"));
        assert_eq!(whys[2].0, 5);
        assert_eq!(whys[3], (6, "a relation's ends are `<from> -> <to>`"));
        // written back as it was: nothing dropped, nothing moved
        assert_eq!(write(&diagram), text);
    }

    #[test]
    fn a_kept_line_follows_its_line_when_the_order_changes_and_goes_last_when_it_is_gone() {
        let text = "codex 1
file 1,0 b.rs
# about b
file 0,0 a.rs
# about a
";
        let (mut diagram, _) = parse(text);
        assert_eq!(
            write(&diagram),
            "codex 1\nfile 0,0 a.rs\n# about a\nfile 1,0 b.rs\n# about b\n"
        );
        diagram.items.retain(|item| item.path != "a.rs");
        assert_eq!(
            write(&diagram),
            "codex 1\nfile 1,0 b.rs\n# about b\n# about a\n"
        );
    }

    #[test]
    fn hand_written_blocks_need_no_slots_or_kinds() {
        let text = "codex 1\nitem src/a.rs\nfile src/b.rs\nrel imports src/a.rs -> src/b.rs\n";
        let (diagram, problems) = parse(text);
        assert!(problems.is_empty());
        assert_eq!(diagram.items[0].kind, None);
        assert_eq!(diagram.items[1].kind, Some(ItemKind::File));
        assert_eq!(diagram.items[1].slot, None);
        assert_eq!(write(&diagram), text);
    }

    #[test]
    fn versions() {
        let (diagram, problems) = parse("file a.rs\n");
        assert_eq!(diagram.version, 1);
        assert_eq!(problems[0].why, "no version line: read as `codex 1`");
        assert_eq!(write(&diagram), "codex 1\nfile a.rs\n");
        let (diagram, problems) = parse("codex 2\nfile a.rs\nshape a.rs round\n");
        assert_eq!(diagram.version, 2);
        assert_eq!(
            problems[0].why,
            "written for codex 2: this Vortex reads codex 1"
        );
        assert_eq!(problems.len(), 2);
        // written as the version it was, with what it didn't understand
        assert_eq!(write(&diagram), "codex 2\nfile a.rs\nshape a.rs round\n");
    }

    #[test]
    fn attributes_belong_to_the_relation_above() {
        let (diagram, problems) = parse(
            "codex 1\nfile a.rs\nfile b.rs\n  hidden\nrel imports a.rs -> b.rs\n  hidden\n  label x\n  label y\n",
        );
        assert_eq!(problems.len(), 2);
        assert_eq!(problems[0].why, "an indented line belongs under a relation");
        assert_eq!(problems[1].why, "a second or empty `label`");
        assert!(diagram.relations[0].hidden);
        assert_eq!(diagram.relations[0].label.as_deref(), Some("x"));
    }
}
