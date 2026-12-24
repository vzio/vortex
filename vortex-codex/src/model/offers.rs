//! What a package offers from outside: asked for level by level (the package, a module of it, a
//! type), when the Index shows the section, and kept for the session. No file of the repository
//! invalidates it.
//!
//! An offered node has its package (or its module, or its type) as its parent, but isn't among
//! its parent's children: what counts, weighs or lays out the repository never meets it. A part
//! of the package that the repository uses already is a node: it is offered as itself, marked.

use std::path::PathBuf;

use vortex_codex_layout::{Graph, Kind as GraphKind, NodeId as GraphId, Offered, SymbolKind};

use super::{EdgeKind, HashMap, Model, NodeId, NodeKind, Place};

/// A place in the repository's code where a server completes a level: right before a name of it
/// (`tokio::|spawn`), so that nothing is written to ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub place: Place,
    /// What stands between two names of a path there (`::`, `.`), if anything does.
    pub separator: Option<String>,
}

/// One thing a package offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub name: String,
    pub what: SymbolKind,
    pub signature: Option<String>,
    /// The first line of its documentation.
    pub doc: Option<String>,
    /// Where it is defined.
    pub place: Option<Place>,
    /// Its names from the package's, as the repository would write them.
    pub path: Vec<String>,
    /// Where what it holds completes, when the repository names something in it.
    pub spot: Option<Spot>,
    /// The repository uses it, or something in it.
    pub used: bool,
    /// The node it is already: a part the repository uses.
    pub part: Option<NodeId>,
}

/// Where the answer for a level is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offering {
    NotAsked,
    /// Asked: what has arrived is listed meanwhile.
    Loading,
    Ready,
    /// Nothing can answer, and why.
    Failed(String),
}

/// An answer for a level: all of it so far, in its order.
#[derive(Debug, Clone)]
pub struct Offers {
    pub holder: NodeId,
    pub offers: Vec<Offer>,
    pub state: Offering,
}

#[derive(Debug, Clone)]
pub(super) struct Held {
    state: Offering,
    items: Vec<NodeId>,
    /// How many places in the repository were known to ask at.
    sites: usize,
}

/// What to ask a level with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub id: NodeId,
    /// The package's folder.
    pub folder: PathBuf,
    /// The places of the repository that name a part of the package, with the part.
    pub sites: Vec<(Place, NodeId)>,
    /// The files of the repository that import something of the package.
    pub importers: Vec<PathBuf>,
    /// What is known of it: nothing for the package itself.
    pub offer: Option<Offer>,
}

impl Model {
    /// The package `id` is in, or is.
    pub fn package_of(&self, id: NodeId) -> Option<NodeId> {
        let mut at = Some(id);
        while let Some(id) = at {
            if matches!(self.node(id).kind, NodeKind::Dependency) {
                return Some(id);
            }
            at = self.node(id).parent;
        }
        None
    }

    /// Whether `id` is only something a package offers: the repository doesn't use it.
    pub fn is_only_offered(&self, id: NodeId) -> bool {
        self.offered.contains_key(&id) && !self.part_places.contains_key(&id)
    }

    /// What a package says of `id`, if it was offered.
    pub fn offered(&self, id: NodeId) -> Option<&Offer> {
        self.offered.get(&id)
    }

    /// Where the answer for what `holder` offers is.
    pub fn offering(&self, holder: NodeId) -> &Offering {
        let held = self.offers.get(&holder);
        held.map_or(&Offering::NotAsked, |held| &held.state)
    }

    /// Whether what `holder` lists is only the parts that the repository imports by strings of
    /// their own: it may offer others, which no server lists.
    pub fn offers_only_imported(&self, holder: NodeId) -> bool {
        let items = self.offers.get(&holder).map(|held| &held.items);
        items.is_some_and(|items| {
            let imported = |id| {
                self.offered
                    .get(id)
                    .is_some_and(|offer| offer.part.is_some())
            };
            !items.is_empty() && items.iter().all(imported)
        })
    }

    /// What to ask to know what `id` offers (a package, or something offered); `None` when it
    /// needn't be: it was asked, and no more of the repository's places are known since.
    pub fn ask_offers(&mut self, id: NodeId) -> Option<Holder> {
        let package = self.package_of(id)?;
        let parts = self.node(package).children.iter();
        let places: Vec<(NodeId, &super::PartPlace)> = parts
            .filter_map(|part| Some((*part, self.part_places.get(part)?)))
            .collect();
        // a part's file is inside the package's folder: as many names up
        let folder = places.iter().find_map(|(part, place)| {
            let file = self.node(*part).detail.as_deref()?;
            let path = &place.definition.path;
            path.ends_with(file)
                .then(|| path.ancestors().nth(file.split('/').count()))?
                .map(PathBuf::from)
        })?;
        let mut sites: Vec<(Place, NodeId)> = places
            .iter()
            .filter_map(|(part, place)| Some((place.site.clone()?, *part)))
            .collect();
        sites.sort_by(|(a, _), (b, _)| (&a.path, a.at).cmp(&(&b.path, b.at)));
        let known = sites.len();
        match self.offers.get_mut(&id) {
            Some(held) if held.state == Offering::Loading || held.sites == known => return None,
            // what it has stays listed meanwhile
            Some(held) => (held.state, held.sites) = (Offering::Loading, known),
            None => {
                let held = Held {
                    state: Offering::Loading,
                    items: Vec::new(),
                    sites: known,
                };
                self.offers.insert(id, held);
            }
        }
        let parts: Vec<NodeId> = sites.iter().map(|(_, part)| *part).collect();
        let mut importers: Vec<PathBuf> = self
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::Imports && parts.contains(&edge.to))
            .filter_map(|edge| Some(self.root.join(self.path(self.file_of(edge.from)?))))
            .collect();
        importers.sort();
        importers.dedup();
        Some(Holder {
            id,
            folder,
            sites,
            importers,
            offer: self.offered.get(&id).cloned(),
        })
    }

    /// What `holder` offers is to be asked again; what it lists stays until the answer.
    pub fn forget_offers(&mut self, holder: NodeId) {
        if let Some(held) = self.offers.get_mut(&holder) {
            (held.state, held.sites) = (Offering::NotAsked, usize::MAX);
        }
    }

    /// What `holder` offers is to be asked again if asking failed: whether it had.
    pub(super) fn forget_failed_offers(&mut self, holder: NodeId) -> bool {
        let held = self.offers.get(&holder);
        let failed = held.is_some_and(|held| matches!(held.state, Offering::Failed(_)));
        if failed {
            self.offers.remove(&holder);
        }
        failed
    }

    /// Forgets the levels without an answer: nobody answers any more, and what failed is asked
    /// again the next time.
    pub(super) fn reset_offers(&mut self) {
        self.offers.retain(|_, held| held.state == Offering::Ready);
    }

    /// Takes an answer. A thing listed already stays the node it is.
    pub fn set_offers(&mut self, answer: Offers) {
        let Offers {
            holder,
            offers,
            state,
        } = answer;
        let old = match self.offers.get(&holder) {
            Some(held) => held.items.clone(),
            None => return,
        };
        // asked again in vain: what it has stays
        let state = match state {
            Offering::Failed(_) if !old.is_empty() => {
                if let Some(held) = self.offers.get_mut(&holder) {
                    held.state = Offering::Ready;
                }
                return;
            }
            state => state,
        };
        let mut items: Vec<NodeId> = Vec::with_capacity(offers.len());
        for mut offer in offers {
            if let Some(place) = offer.part.and_then(|part| self.part_places.get(&part)) {
                offer.place = Some(place.definition.clone());
            }
            let known = offer.part.or_else(|| {
                old.iter().copied().find(|id| {
                    let same = self.offered.get(id);
                    same.is_some_and(|old| old.name == offer.name && old.what == offer.what)
                })
            });
            let id = known.unwrap_or_else(|| {
                let kind = match offer.what {
                    what if what == SymbolKind::Module || what.has_members() => NodeKind::Type,
                    what => NodeKind::Member {
                        callable: is_callable(what),
                    },
                };
                let id = self.push(holder, kind, &offer.name, 0);
                // no child of its parent
                self.nodes[holder.index()].children.pop();
                self.nodes[id.index()].what = offer.what;
                id
            });
            if !items.contains(&id) {
                items.push(id);
            }
            // asked again, its names come first: what was said of them stays meanwhile
            if let Some(old) = self.offered.get(&id).filter(|_| state == Offering::Loading) {
                offer.signature = offer.signature.or_else(|| old.signature.clone());
                offer.doc = offer.doc.or_else(|| old.doc.clone());
                offer.place = offer.place.or_else(|| old.place.clone());
            }
            self.offered.insert(id, offer);
        }
        if let Some(held) = self.offers.get_mut(&holder) {
            (held.items, held.state) = (items, state);
        }
    }

    /// Adds what packages offer to the graph of the model, after its layout was made: it has no
    /// place on the map.
    pub fn offers_to_graph(&self, graph: &mut Graph, ids: &mut HashMap<NodeId, GraphId>) {
        let mut holders: Vec<NodeId> = self.offers.keys().copied().collect();
        // a holder that is offered itself comes after what offers it
        holders.sort();
        let mut waiting = holders;
        loop {
            let before = waiting.len();
            waiting.retain(|holder| {
                let Some(&into) = ids.get(holder) else {
                    return true;
                };
                for &item in &self.offers[holder].items {
                    let node = self.node(item);
                    let offer = &self.offered[&item];
                    let offered = Offered {
                        what: offer.what,
                        signature: offer.signature.clone(),
                        doc: offer.doc.clone(),
                        used: offer.used,
                    };
                    let kind = match node.kind {
                        NodeKind::Type => GraphKind::Type,
                        _ => GraphKind::Member,
                    };
                    let known = ids.get(&item).copied();
                    let id = graph.offer(into, known, kind, &node.name, offered);
                    if known.is_none() {
                        graph.set_callable(id, is_callable(offer.what));
                        graph.set_what(id, offer.what);
                        ids.insert(item, id);
                    }
                }
                false
            });
            if waiting.is_empty() || waiting.len() == before {
                return;
            }
        }
    }
}

fn is_callable(what: SymbolKind) -> bool {
    matches!(
        what,
        SymbolKind::Function | SymbolKind::Method | SymbolKind::Macro
    )
}
