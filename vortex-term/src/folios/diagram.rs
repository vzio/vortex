//! A diagram block and the Folio it draws (this fork): the block's text is the truth; the Folio
//! is made from it, and what the Folio window does to the Folio is written back into it.
//!
//! **Against today's facts.** A block stores the relations found when it was written (language
//! servers can't answer for an old commit). When Codex's model has the facts of every item on it
//! ([`Today::complete`]), the drawing marks only what changed: a stored relation of the server's
//! that isn't found today is [`Origin::Gone`] (dimmed and marked), a relation found today between
//! two of its items that it didn't store is [`Origin::New`] (its own style, marked, never merged
//! into the stored ones), and an item the code doesn't have is a dimmed card. Your relations
//! ([`Origin::Mine`]) are never compared: they say what no server sees.

use std::collections::{HashMap, HashSet};

use vortex_codex_layout::block::{BlockItem, BlockRelation, Diagram};
use vortex_codex_layout::folio::{self, Folio, Link, Origin, RelationKind};
use vortex_codex_layout::Graph;

/// Today's facts a diagram is drawn against.
#[derive(Clone, Copy)]
pub struct Today<'a> {
    pub graph: &'a Graph,
    /// The facts of every item are in (each answered, or no server answers it): the diagram is
    /// compared with them. Until then it is drawn as it stored.
    pub complete: bool,
}

/// A relation's ends and kind; a `changes with`'s ends in order, as it has no direction.
fn key(from: &str, to: &str, kind: RelationKind) -> (String, String, RelationKind) {
    if kind == RelationKind::ChangesWith && to < from {
        (to.to_string(), from.to_string(), kind)
    } else {
        (from.to_string(), to.to_string(), kind)
    }
}

/// The Folio `diagram` draws: its items (with the graph's facts when there is one, at their
/// slots, the others laid out), its relations but the hidden ones (counted), and with complete
/// facts what changed since it was stored.
pub fn folio_of(diagram: &Diagram, today: Option<Today>) -> Folio {
    let graph = today.map(|today| today.graph);
    let compare = today.is_some_and(|today| today.complete);
    let mut folio = Folio::new();
    for item in &diagram.items {
        let mut card = Folio::item_for(graph, &item.path, item.kind);
        if graph.is_none_or(|graph| graph.find(&item.path).is_none()) {
            card.kind = item.kind.unwrap_or(card.kind);
        }
        card.slot = item.slot;
        // without facts to compare with, nothing is marked gone
        if !compare {
            card.present = true;
        }
        if !folio.contains(&card.path) {
            folio.items.push(card);
        }
    }
    let on: HashSet<&str> = folio.items.iter().map(|item| item.path.as_str()).collect();
    // what the graph has among the items today
    let (all_today, best_today) = match (graph, compare) {
        (Some(graph), true) => {
            let ids = folio.ids(graph);
            let path = |at: usize| folio.items[at].path.clone();
            let all: HashSet<(String, String, RelationKind)> = folio::all_relations(graph, &ids)
                .into_iter()
                .map(|(from, to, kind)| key(&path(from), &path(to), kind))
                .collect();
            let best: Vec<Link> = folio.found(graph);
            (all, best)
        }
        _ => (HashSet::new(), Vec::new()),
    };
    let mut links = Vec::new();
    for relation in &diagram.relations {
        if !on.contains(relation.from.as_str()) || !on.contains(relation.to.as_str()) {
            continue;
        }
        if relation.hidden {
            folio.hidden += 1;
            continue;
        }
        let origin = if relation.mine {
            Origin::Mine
        } else if compare && !all_today.contains(&key(&relation.from, &relation.to, relation.kind))
        {
            Origin::Gone
        } else {
            Origin::Found
        };
        links.push(Link {
            from: relation.from.clone(),
            to: relation.to.clone(),
            kind: relation.kind,
            count: 1,
            origin,
            label: relation.label.clone(),
            note: relation.note.clone(),
        });
    }
    // found today, not stored (hidden ones count as stored: they were found and set aside)
    let stored: HashSet<(String, String)> = diagram
        .relations
        .iter()
        .filter(|relation| !relation.mine)
        .flat_map(|relation| {
            let pair = (relation.from.clone(), relation.to.clone());
            let back = (relation.to.clone(), relation.from.clone());
            match relation.kind {
                RelationKind::ChangesWith => vec![pair, back],
                _ => vec![pair],
            }
        })
        .collect();
    for link in best_today {
        if !stored.contains(&(link.from.clone(), link.to.clone())) {
            links.push(Link {
                origin: Origin::New,
                ..link
            });
        }
    }
    links.sort();
    folio.links = links;
    folio.arrange();
    folio
}

/// Which relations found today a write takes into the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Take {
    /// None: the block keeps what it stored.
    Nothing,
    /// Those with an end among these items (just added by the window).
    Touching(HashSet<String>),
    /// All of them (the document's pin is today: it describes the code as it is).
    All,
}

/// The diagram after the Folio window changed `folio`: its items in the Folio's order with
/// their kinds and slots; the relations `old` stored whose ends are still on it (yours, labels,
/// notes and hidden ones kept as they are); and the server's relations found today that `take`
/// takes, for pairs it stored nothing for. The lines kept as they were stay.
pub fn merged(old: &Diagram, folio: &Folio, graph: Option<&Graph>, take: &Take) -> Diagram {
    let items: Vec<BlockItem> = folio
        .items
        .iter()
        .map(|item| {
            // an item the graph doesn't know keeps the kind the block gave it
            let known = graph.is_some_and(|graph| graph.find(&item.path).is_some());
            let kind = match old.item(&item.path) {
                Some(stored) if !known => stored.kind,
                _ => Some(item.kind),
            };
            BlockItem {
                kind,
                slot: item.slot,
                path: item.path.clone(),
            }
        })
        .collect();
    let on: HashSet<&str> = items.iter().map(|item| item.path.as_str()).collect();
    let mut relations: Vec<BlockRelation> = old
        .relations
        .iter()
        .filter(|relation| on.contains(relation.from.as_str()) && on.contains(relation.to.as_str()))
        .cloned()
        .collect();
    if let Some(graph) = graph {
        if *take != Take::Nothing {
            let stored: HashSet<(String, String)> = relations
                .iter()
                .filter(|relation| !relation.mine)
                .flat_map(|relation| {
                    [
                        (relation.from.clone(), relation.to.clone()),
                        (relation.to.clone(), relation.from.clone()),
                    ]
                    .into_iter()
                    .take(if relation.kind == RelationKind::ChangesWith {
                        2
                    } else {
                        1
                    })
                })
                .collect();
            let present: HashMap<&str, bool> = folio
                .items
                .iter()
                .map(|item| (item.path.as_str(), item.present))
                .collect();
            for link in folio.found(graph) {
                let wanted = match take {
                    Take::All => true,
                    Take::Touching(paths) => paths.contains(&link.from) || paths.contains(&link.to),
                    Take::Nothing => false,
                };
                let both = present.get(link.from.as_str()).copied().unwrap_or(false)
                    && present.get(link.to.as_str()).copied().unwrap_or(false);
                if wanted && both && !stored.contains(&(link.from.clone(), link.to.clone())) {
                    relations.push(BlockRelation {
                        from: link.from,
                        to: link.to,
                        kind: link.kind,
                        mine: false,
                        hidden: false,
                        label: None,
                        note: None,
                    });
                }
            }
        }
    }
    Diagram {
        version: old.version,
        items,
        relations,
        kept: old.kept.clone(),
    }
}

/// The diagram as if written today, for `:folio-repin` (the graph having all of its items'
/// facts): the server's relations that are gone dropped, those found today added, yours and
/// the attributes of those still found (labels, notes, hidden) kept.
pub fn as_today(old: &Diagram, graph: &Graph) -> Diagram {
    let folio = folio_of(
        old,
        Some(Today {
            graph,
            complete: true,
        }),
    );
    let ids = folio.ids(graph);
    let path = |at: usize| folio.items[at].path.clone();
    let all: HashSet<(String, String, RelationKind)> = folio::all_relations(graph, &ids)
        .into_iter()
        .map(|(from, to, kind)| key(&path(from), &path(to), kind))
        .collect();
    let mut relations: Vec<BlockRelation> = old
        .relations
        .iter()
        .filter(|relation| {
            relation.mine || all.contains(&key(&relation.from, &relation.to, relation.kind))
        })
        .cloned()
        .collect();
    for link in folio.links.iter().filter(|link| link.origin == Origin::New) {
        relations.push(BlockRelation {
            from: link.from.clone(),
            to: link.to.clone(),
            kind: link.kind,
            mine: false,
            hidden: false,
            label: None,
            note: None,
        });
    }
    Diagram {
        version: old.version,
        items: old.items.clone(),
        relations,
        kept: old.kept.clone(),
    }
}

/// The paths of the items whose files a diagram names (packages left out), for the Index's marks.
pub fn item_paths(diagram: &Diagram) -> Vec<String> {
    diagram.items.iter().map(|item| item.path.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_codex_layout::block;

    fn graph() -> Graph {
        Graph::parse(
            "repo\tdemo
file\tsrc/main.rs\t40
member\tsrc/main.rs > main\t10\tf\tfn main()
file\tsrc/auth.rs\t80
member\tsrc/auth.rs > login\t20\tf\tfn login()
member\tsrc/auth.rs > check\t20\tf\tfn check()
file\tsrc/db.rs\t30
edge\tcalls\tsrc/main.rs > main\tsrc/auth.rs > login\t1
edge\tcalls\tsrc/auth.rs > login\tsrc/auth.rs > check\t1
edge\timports\tsrc/main.rs\tsrc/auth.rs\t1
",
        )
        .unwrap()
    }

    fn origins(folio: &Folio) -> Vec<String> {
        folio
            .links
            .iter()
            .map(|link| {
                format!(
                    "{} {} {} {:?}",
                    link.from,
                    block::relation_word(link.kind),
                    link.to,
                    link.origin
                )
            })
            .collect()
    }

    const STORED: &str = "codex 1
fn 0,0 src/main.rs > main
fn 1,0 src/auth.rs > login
fn 2,0 src/auth.rs > check
fn 2,1 src/auth.rs > gone
rel calls src/auth.rs > login -> src/auth.rs > gone
rel calls src/main.rs > main -> src/auth.rs > login
  label entry
mine uses src/main.rs > main -> src/auth.rs > check
  note through a callback
rel uses src/main.rs > main -> src/auth.rs > check
  hidden
";

    #[test]
    fn without_facts_a_diagram_draws_what_it_stored() {
        let (diagram, _) = block::parse(STORED);
        let folio = folio_of(&diagram, None);
        assert_eq!(folio.items.len(), 4);
        assert!(folio.items.iter().all(|item| item.present));
        assert_eq!(folio.hidden, 1);
        assert_eq!(
            origins(&folio),
            [
                "src/auth.rs > login calls src/auth.rs > gone Found",
                "src/main.rs > main uses src/auth.rs > check Mine",
                "src/main.rs > main calls src/auth.rs > login Found",
            ]
        );
        // facts that aren't all in yet compare nothing
        let graph = graph();
        let folio = folio_of(
            &diagram,
            Some(Today {
                graph: &graph,
                complete: false,
            }),
        );
        assert!(folio.links.iter().all(|link| link.origin != Origin::Gone));
        assert!(folio.links.iter().all(|link| link.origin != Origin::New));
    }

    #[test]
    fn with_todays_facts_only_what_changed_is_marked_and_yours_never() {
        let (diagram, _) = block::parse(STORED);
        let graph = graph();
        let folio = folio_of(
            &diagram,
            Some(Today {
                graph: &graph,
                complete: true,
            }),
        );
        assert_eq!(
            origins(&folio),
            [
                "src/auth.rs > login calls src/auth.rs > check New",
                "src/auth.rs > login calls src/auth.rs > gone Gone",
                "src/main.rs > main uses src/auth.rs > check Mine",
                "src/main.rs > main calls src/auth.rs > login Found",
            ]
        );
        let gone = folio.position("src/auth.rs > gone").unwrap();
        assert!(!folio.items[gone].present);
        // labels and notes come along
        let entry = folio
            .links
            .iter()
            .find(|link| link.label.is_some())
            .unwrap();
        assert_eq!(entry.label.as_deref(), Some("entry"));
    }

    #[test]
    fn a_write_keeps_what_was_stored_and_takes_what_it_is_told() {
        let (diagram, _) = block::parse(STORED);
        let graph = graph();
        let mut folio = folio_of(
            &diagram,
            Some(Today {
                graph: &graph,
                complete: true,
            }),
        );
        // the window took the gone card off
        folio.remove("src/auth.rs > gone");
        let kept = merged(&diagram, &folio, Some(&graph), &Take::Nothing);
        assert_eq!(
            block::write(&kept),
            "codex 1
fn 0,0 src/main.rs > main
fn 1,0 src/auth.rs > login
fn 2,0 src/auth.rs > check
rel uses src/main.rs > main -> src/auth.rs > check
  hidden
rel calls src/main.rs > main -> src/auth.rs > login
  label entry
mine uses src/main.rs > main -> src/auth.rs > check
  note through a callback
"
        );
        // live: today's relations come in, for pairs nothing was stored for
        let all = merged(&diagram, &folio, Some(&graph), &Take::All);
        let text = block::write(&all);
        assert!(text.contains("rel calls src/auth.rs > login -> src/auth.rs > check\n"));
        // the hidden one stays hidden: its pair is stored
        assert_eq!(
            text.matches("src/main.rs > main -> src/auth.rs > check")
                .count(),
            2
        );
    }
}
