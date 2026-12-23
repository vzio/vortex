//! Looking for an item of a Folio in the code: nothing says a symbol is gone before its file was
//! read by whoever knows it best.

use std::collections::HashSet;
use std::path::Path;

use vortex_codex::model::{Load, Model, NodeId};
use vortex_codex_layout::folio::{Folio, Missing};
use vortex_view::Editor;

use super::is_code;
use crate::codex::session::{self, early::Early, Map, Owner, Session};

/// What Codex has read so far.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub map: &'a Map,
    pub model: &'a Model,
    /// See [`Session::maps_behind`].
    pub behind: u64,
    /// See [`Session::untold`].
    pub untold: &'a HashSet<NodeId>,
    /// See [`Session::early`].
    pub early: &'a Early,
    /// See [`Session::servers_started`].
    pub started: bool,
    /// The imports of the whole repository are in: a package nothing imports is gone.
    pub imports_in: bool,
}

/// Where an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    There(NodeId),
    /// The symbols of this file are still to come.
    File(NodeId),
    /// The repository at this folder is still to be scanned.
    Nested(NodeId),
    /// What was read is not in the map yet, or a server is still starting.
    Coming,
    Unknown,
    Gone,
}

impl Look {
    fn missing(self) -> Option<Missing> {
        match self {
            Look::There(_) => None,
            Look::File(_) | Look::Nested(_) | Look::Coming => Some(Missing::Loading),
            Look::Unknown => Some(Missing::Unknown),
            Look::Gone => Some(Missing::Gone),
        }
    }
}

impl<'a> Seen<'a> {
    /// `None` before the first scan is in.
    pub fn of(session: &'a Session) -> Option<Self> {
        Some(Self {
            map: session.map.as_ref()?,
            model: session.model.as_ref()?,
            behind: session.maps_behind(),
            untold: &session.untold,
            early: &session.early,
            started: session.servers_started,
            imports_in: session.wants(Owner::Index) && session.weights_in(),
        })
    }

    /// Looks for the item at `path` (as the graph names it).
    pub fn look(&self, editor: &Editor, path: &str) -> Look {
        let (map, model) = (self.map, self.model);
        let node = map.graph.find(path).and_then(|id| map.to_model.get(&id));
        if let Some(&node) = node.filter(|&&node| !model.node(node).gone) {
            return Look::There(node);
        }
        let (file, symbol) = match path.split_once(" > ") {
            // a package, or a part of one: known by who imports it
            Some(("", _)) => {
                return match (self.imports_in, self.behind) {
                    (true, 0) => Look::Gone,
                    (true, _) => Look::Coming,
                    (false, _) => Look::Unknown,
                }
            }
            Some((file, _)) => (file, true),
            None => (path, false),
        };
        let Some(id) = model.find(Path::new(file)) else {
            return match model.unscanned_holding(Path::new(file)) {
                Some(nested) => Look::Nested(nested),
                None if self.behind > 0 => Look::Coming,
                None => Look::Gone,
            };
        };
        if symbol && is_code(model, id) {
            match model.state(id).map(|state| &state.symbols) {
                None | Some(Load::NotAsked | Load::Loading) => return Look::File(id),
                Some(Load::Failed(_)) => return Look::Unknown,
                Some(Load::Ready { .. }) => {}
            }
            // its server may know of it once it has loaded the workspace
            if self.early.has(id) {
                return Look::Unknown;
            }
            if self.untold.contains(&id) {
                let path = model.root.join(file);
                // asked again once it is ready
                if session::is_starting(editor, self.started, &path) {
                    return Look::Coming;
                }
                if model.symbols(id).is_empty() {
                    return Look::Unknown;
                }
            }
        }
        match self.behind {
            0 => Look::Gone,
            _ => Look::Coming,
        }
    }

    /// Says on each card the graph lacks why it does; those gone or unknown only when `compared`
    /// (the Folio stands for the code as it is). Returns whether any changed.
    pub fn mark(&self, editor: &Editor, folio: &mut Folio, compared: bool) -> bool {
        let mut changed = false;
        for at in 0..folio.len() {
            match self.look(editor, &folio.items[at].path).missing() {
                Some(missing) if compared || missing == Missing::Loading => {
                    changed |= folio.set_missing(at, missing);
                }
                _ => {}
            }
        }
        changed
    }
}

/// Scans the repositories inside this one that hold items at `paths`: no
/// [plan](session::Wants) asks for them.
pub fn fetch(session: &mut Session, editor: &Editor, paths: &[String]) {
    let Some(seen) = Seen::of(session) else {
        return;
    };
    let nested: Vec<NodeId> = paths
        .iter()
        .filter_map(|path| match seen.look(editor, path) {
            Look::Nested(id) => Some(id),
            _ => None,
        })
        .collect();
    for id in nested {
        session.expand(id, editor);
    }
}
