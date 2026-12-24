//! `:folio-export` (see docs/guide/codex/folio-documents.md): a Folio document as plain Markdown
//! that any viewer shows. Each diagram block becomes a Mermaid flowchart, generated as text; each
//! snippet a fenced block of what it shows, under its caption; the pin a sentence. The rest passes
//! through as it is, inline references included.

use std::fmt::Write as _;
use std::path::Path;

use vortex_codex_layout::block::{self, BlockItem, Diagram};
use vortex_codex_layout::folio::{ItemKind, RelationKind};
use vortex_view::Editor;

use super::doc::{self, Reference};
use super::pin::{self, Git, Mark};

/// The document `text` (in the repository at `root`) as plain Markdown.
pub fn export(editor: &Editor, root: &Path, text: &str) -> String {
    let parsed = doc::parse(text);
    let git = Git::of(editor, root);
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < lines.len() {
        if parsed.pin.as_ref().is_some_and(|pin| pin.line == at) {
            let pin = parsed.pin.as_ref().expect("just checked");
            out.push_str(&pinned(pin));
            out.push('\n');
            at += 1;
            continue;
        }
        if let Some(diagram) = parsed.diagrams.iter().find(|diagram| diagram.fence == at) {
            let (parsed_block, _) = block::parse(&diagram.text);
            out.push_str("```mermaid\n");
            out.push_str(&mermaid(&parsed_block));
            out.push_str("```\n");
            let notes = notes(&parsed_block);
            if !notes.is_empty() {
                out.push('\n');
                out.push_str(&notes);
            }
            at = diagram.body.end + 1;
            continue;
        }
        if let Some(snippet) = parsed.snippets.iter().find(|snippet| snippet.line == at) {
            let symbol = match &snippet.reference {
                Reference::Symbol { path } => super::commands::symbol_lines(editor, root, path),
                Reference::Lines { .. } => None,
            };
            let shown = pin::show(editor, &git, parsed.pin.as_ref(), snippet, symbol);
            let language = snippet
                .captured
                .as_ref()
                .map(|captured| captured.language.clone())
                .filter(|language| !language.is_empty())
                .or_else(|| pin::language_of(editor, &shown.file))
                .unwrap_or_default();
            out.push_str(&snippet_block(&shown, &language));
            at = snippet
                .captured
                .as_ref()
                .map_or(at + 1, |captured| captured.lines.end);
            continue;
        }
        out.push_str(lines[at]);
        out.push('\n');
        at += 1;
    }
    out
}

/// The pin as a sentence.
fn pinned(pin: &doc::Pin) -> String {
    match pin.uncommitted {
        true => format!(
            "Pinned at commit {}, with uncommitted changes.",
            pin.short()
        ),
        false => format!("Pinned at commit {}.", pin.short()),
    }
}

/// A snippet: its caption (the reference and the pin, and its mark), then what it shows.
fn snippet_block(shown: &pin::Shown, language: &str) -> String {
    let mark = match &shown.mark {
        Some(Mark::Changed(_)) => " (changed since)".to_string(),
        Some(Mark::Gone(_)) => " (gone since)".to_string(),
        Some(Mark::Missing(why)) => format!(" ({why})"),
        None => String::new(),
    };
    let fence = if shown.text.contains("```") {
        "~~~~"
    } else {
        "```"
    };
    let mut out = format!("`{}`{mark}\n\n{fence}{language}\n", shown.caption);
    out.push_str(&shown.text);
    if !shown.text.is_empty() && !shown.text.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(fence);
    out.push('\n');
    out
}

/// A Mermaid flowchart of a diagram: a node per item with a readable label, an edge per
/// relation shown with its kind (and its label): the server's solid, yours dotted and marked
/// "mine"; hidden ones left out. `changes with` has no arrow.
pub fn mermaid(diagram: &Diagram) -> String {
    let mut out = String::from("flowchart LR\n");
    for (at, item) in diagram.items.iter().enumerate() {
        let _ = writeln!(out, "    n{at}[\"{}\"]", clean(&node_label(item)));
    }
    let index = |path: &str| diagram.items.iter().position(|item| item.path == path);
    for relation in &diagram.relations {
        if relation.hidden {
            continue;
        }
        let (Some(from), Some(to)) = (index(&relation.from), index(&relation.to)) else {
            continue;
        };
        let mut label = relation_words(relation.kind);
        if relation.mine {
            label.push_str(" (mine)");
        }
        if let Some(text) = &relation.label {
            let _ = write!(label, ": {text}");
        }
        let arrow = match (relation.mine, relation.kind == RelationKind::ChangesWith) {
            (false, false) => "-->",
            (false, true) => "---",
            (true, false) => "-.->",
            (true, true) => "-.-",
        };
        let _ = writeln!(out, "    n{from} {arrow}|\"{}\"| n{to}", clean(&label));
    }
    out
}

/// The notes of a diagram's relations, as a list under the chart.
fn notes(diagram: &Diagram) -> String {
    let mut out = String::new();
    for relation in diagram.relations.iter().filter(|relation| !relation.hidden) {
        if let Some(note) = &relation.note {
            let name = |path: &str| {
                diagram
                    .item(path)
                    .map(node_label)
                    .unwrap_or_else(|| path.to_string())
            };
            let _ = writeln!(
                out,
                "- {} {} {}: {note}",
                name(&relation.from),
                relation_words(relation.kind),
                name(&relation.to)
            );
        }
    }
    out
}

/// An item's label: a symbol's name with its kind and file, a file's path, a package's name.
fn node_label(item: &BlockItem) -> String {
    let parts: Vec<&str> = item.path.split(" > ").collect();
    let name = parts.last().copied().unwrap_or(&item.path);
    match item.kind {
        Some(ItemKind::File) | None if parts.len() == 1 => item.path.clone(),
        Some(ItemKind::Package) => format!("package {}", item.path.trim_start_matches(" > ")),
        Some(ItemKind::Part) => format!("{} (package)", parts[1..].join(" > ")),
        Some(kind) => {
            let file = parts.first().copied().unwrap_or_default();
            match file.is_empty() {
                true => format!("{} {name}", block::kind_word(kind)),
                false => format!("{} {name} · {file}", block::kind_word(kind)),
            }
        }
        None => format!("{name} · {}", parts[0]),
    }
}

/// A relation's kind in words: `calls`, `type of`, `changes with`.
fn relation_words(kind: RelationKind) -> String {
    block::relation_word(kind).replace('-', " ")
}

/// A label as Mermaid reads it inside quotes: no quotes or pipes of its own.
fn clean(text: &str) -> String {
    text.replace('"', "'").replace('|', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = "codex 1
file 0,0 src/main.rs
fn 1,0 src/main.rs > main
type 2,0 src/auth.rs > Session
method 2,1 src/auth.rs > Session > open
interface 3,0 src/auth.rs > Store
member 3,1 src/auth.rs > Session > id
package serde
part serde > Serialize
rel imports src/main.rs -> src/auth.rs > Session
rel calls src/main.rs > main -> src/auth.rs > Session > open
  label entry
rel implements src/auth.rs > Session -> src/auth.rs > Store
rel uses src/main.rs > main -> serde > Serialize
rel type-of src/auth.rs > Session > id -> src/auth.rs > Store
rel changes-with src/main.rs -> src/auth.rs > Session
mine calls src/main.rs > main -> src/auth.rs > Store
  note through a callback
mine changes-with src/auth.rs > Session -> serde
rel uses src/main.rs -> serde
  hidden
";

    #[test]
    fn every_kind_and_provenance_renders_as_mermaid() {
        let (diagram, problems) = block::parse(BLOCK);
        assert!(problems.is_empty(), "{problems:?}");
        let chart = mermaid(&diagram);
        // the server's solid, yours dotted and marked, the hidden one left out
        assert!(chart.contains("-->|\"calls: entry\"|"), "{chart}");
        assert!(chart.contains("-.->|\"calls (mine)\"|"), "{chart}");
        assert!(chart.contains("---|\"changes with\"|"), "{chart}");
        assert!(chart.contains("-.-|\"changes with (mine)\"|"), "{chart}");
        assert_eq!(chart.matches("|\"uses").count(), 1, "{chart}");
        assert!(chart.contains("[\"method open · src/auth.rs\"]"), "{chart}");
        assert!(chart.contains("[\"package serde\"]"), "{chart}");
        let options = vortex_mermaid::Options {
            width: 100,
            charset: Default::default(),
        };
        let drawn = vortex_mermaid::draw(&chart, &options)
            .expect("Mermaid reads it")
            .to_text();
        for label in ["open", "Session", "Store", "serde", "main"] {
            assert!(drawn.contains(label), "{label} not drawn:\n{drawn}");
        }
        // the lines of the server's and yours differ in the drawing too
        for line in [
            "── calls: entry",
            "── uses ──",
            "── changes with ─",
            "┄ calls (mine) ┄",
            "┄ changes with ┄",
        ] {
            assert!(drawn.contains(line), "no {line}:\n{drawn}");
        }
        assert_eq!(
            notes(&diagram),
            "- fn main · src/main.rs calls interface Store · src/auth.rs: through a callback\n"
        );
    }
}
