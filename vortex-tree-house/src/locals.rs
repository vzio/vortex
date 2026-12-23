use std::{
    borrow::Cow,
    cell::Cell,
    mem::take,
    ops::{Index, IndexMut},
    sync::Arc,
};

use hashbrown::HashMap;
use kstring::KString;
use ropey::RopeSlice;
use tree_sitter::{query::Pattern, Capture, MatchedNode, Tree};

use crate::{
    highlighter::Highlight,
    incremental::{Cursor, Found, Mapper, Regions},
    parse::Change,
    InjectionsQuery, LanguageConfig, LanguageLoader, Layer, Range, Syntax,
};

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct Scope(u32);

impl Scope {
    const ROOT: Scope = Scope(0);
    fn idx(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Locals {
    scopes: Vec<ScopeData>,
    /// The scopes and definitions as the query finds them, by where they start: what `scopes`
    /// is made of.
    captures: Vec<LocalCapture>,
    /// The definitions that were looked for: those the theme had a style for.
    definition_captures: Option<Arc<HashMap<Capture, Highlight>>>,
}

#[derive(Debug, Clone, PartialEq)]
struct LocalCapture {
    range: Range,
    kind: LocalKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LocalKind {
    Scope { inherit: bool },
    Definition { capture: Capture, name: KString },
}

impl LocalKind {
    /// Tells it from the others, with an order.
    fn key(self) -> (Option<usize>, bool, KString) {
        match self {
            LocalKind::Scope { inherit } => (None, inherit, KString::new()),
            LocalKind::Definition { capture, name } => (Some(capture.idx()), false, name),
        }
    }
}

impl Default for Locals {
    fn default() -> Self {
        let mut scopes = Vec::with_capacity(4);
        scopes.push(ScopeData {
            definitions: HashMap::new(),
            range: 0..u32::MAX,
            inherit: false,
            children: Vec::new(),
            parent: None,
        });

        Self {
            scopes,
            captures: Vec::new(),
            definition_captures: None,
        }
    }
}

impl Locals {
    fn push(&mut self, scope: ScopeData) -> Scope {
        let new_scope_id = Scope(self.scopes.len() as u32);
        let parent = scope
            .parent
            .expect("push cannot be used for the root layer");
        self[parent].children.push(new_scope_id);
        self.scopes.push(scope);
        new_scope_id
    }

    pub fn lookup_reference(&self, mut scope: Scope, name: &str) -> Option<&Definition> {
        loop {
            let scope_data = &self[scope];
            if let Some(def) = scope_data.definitions.get(name) {
                return Some(def);
            }
            if !scope_data.inherit {
                break;
            }
            scope = scope_data.parent?;
        }

        None
    }

    pub fn scope_cursor(&self, pos: u32) -> ScopeCursor<'_> {
        let mut scope = Scope::ROOT;
        let mut scope_stack = Vec::with_capacity(8);
        loop {
            let scope_data = &self[scope];
            let child_idx = scope_data
                .children
                .partition_point(|&child| self[child].range.end < pos);
            scope_stack.push((scope, child_idx as u32));
            let Some(&child) = scope_data.children.get(child_idx) else {
                break;
            };
            if pos < self[child].range.start {
                break;
            }
            scope = child;
        }
        ScopeCursor {
            locals: self,
            scope_stack,
        }
    }
}

impl Index<Scope> for Locals {
    type Output = ScopeData;

    fn index(&self, scope: Scope) -> &Self::Output {
        &self.scopes[scope.idx()]
    }
}

impl IndexMut<Scope> for Locals {
    fn index_mut(&mut self, scope: Scope) -> &mut Self::Output {
        &mut self.scopes[scope.idx()]
    }
}

#[derive(Debug)]
pub struct ScopeCursor<'a> {
    pub locals: &'a Locals,
    scope_stack: Vec<(Scope, u32)>,
}

impl ScopeCursor<'_> {
    pub fn advance(&mut self, to: u32) -> Scope {
        let (mut active_scope, mut child_idx) = self.scope_stack.pop().unwrap();
        loop {
            let scope_data = &self.locals[active_scope];
            if to < scope_data.range.end {
                break;
            }
            (active_scope, child_idx) = self.scope_stack.pop().unwrap();
            child_idx += 1;
        }
        'outer: loop {
            let scope_data = &self.locals[active_scope];
            loop {
                let Some(&child) = scope_data.children.get(child_idx as usize) else {
                    break 'outer;
                };
                if self.locals[child].range.start > to {
                    break 'outer;
                }
                if to < self.locals[child].range.end {
                    self.scope_stack.push((active_scope, child_idx));
                    active_scope = child;
                    child_idx = 0;
                    break;
                }
                child_idx += 1;
            }
        }
        self.scope_stack.push((active_scope, child_idx));
        active_scope
    }

    pub fn current_scope(&self) -> Scope {
        // The root scope is always active so `scope_stack` is never empty.
        self.scope_stack.last().unwrap().0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    pub capture: Capture,
    pub range: Range,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScopeData {
    definitions: HashMap<KString, Definition>,
    range: Range,
    inherit: bool,
    /// A list of sorted, non-overlapping child scopes.
    ///
    /// See the docs of the `Locals` type: locals information is laid out like a tree - similar
    /// to injections - per injection layer.
    children: Vec<Scope>,
    parent: Option<Scope>,
}

impl Locals {
    /// The scopes and what they define, of the captures of a layer.
    fn new(
        captures: Vec<LocalCapture>,
        definition_captures: Arc<HashMap<Capture, Highlight>>,
    ) -> Self {
        let mut locals = Self::default();
        let mut scope = Scope::ROOT;
        for LocalCapture { range, kind } in &captures {
            while range.start >= locals[scope].range.end {
                scope = locals[scope].parent.expect("root node covers entire range");
            }
            match kind {
                LocalKind::Scope { inherit } => {
                    scope = locals.push(ScopeData {
                        definitions: HashMap::new(),
                        range: range.clone(),
                        inherit: *inherit,
                        children: Vec::new(),
                        parent: Some(scope),
                    });
                }
                LocalKind::Definition { capture, name } => {
                    let definition = Definition {
                        capture: *capture,
                        range: range.clone(),
                    };
                    locals[scope].definitions.insert(name.clone(), definition);
                }
            }
        }
        locals.captures = captures;
        locals.definition_captures = Some(definition_captures);
        locals
    }
}

impl InjectionsQuery {
    /// The scopes and definitions with something in `within` of the matches rooted there.
    fn locals(
        &self,
        tree: &Tree,
        within: Range,
        source: RopeSlice,
        definition_captures: &HashMap<Capture, Highlight>,
        gave_up: &Cell<bool>,
    ) -> Vec<LocalCapture> {
        let query = &self.local_query;
        let mut cursor = Cursor::new(query, &tree.root_node(), within, source, gave_up);
        let mut captures = Vec::new();
        while let Some((query_match, node_idx)) = cursor.next_matched_node() {
            let matched_node = query_match.matched_node(node_idx);
            let kind = self.local_kind(
                matched_node,
                query_match.pattern(),
                source,
                definition_captures,
            );
            // NOTE: `local.reference` captures are handled by the highlighter and are not
            // considered during parsing.
            captures.extend(kind.map(|kind| LocalCapture {
                range: matched_node.node.byte_range(),
                kind,
            }));
        }
        captures
    }

    /// All the scopes and definitions of the matches rooted in `within`, in no order.
    fn found_locals(
        &self,
        tree: &Tree,
        within: Range,
        source: RopeSlice,
        definition_captures: &HashMap<Capture, Highlight>,
        gave_up: &Cell<bool>,
    ) -> Vec<Found<(Option<usize>, bool, KString)>> {
        let query = &self.local_query;
        let mut cursor = Cursor::new(query, &tree.root_node(), within, source, gave_up);
        let mut found = Vec::new();
        while let Some(query_match) = cursor.next_match() {
            for node in query_match.matched_nodes() {
                let kind =
                    self.local_kind(node, query_match.pattern(), source, definition_captures);
                found.extend(kind.map(|what| Found {
                    start: node.node.start_byte(),
                    end: node.node.end_byte(),
                    what: what.key(),
                }));
            }
        }
        found
    }

    fn local_kind(
        &self,
        node: &MatchedNode,
        pattern: Pattern,
        source: RopeSlice,
        definition_captures: &HashMap<Capture, Highlight>,
    ) -> Option<LocalKind> {
        if Some(node.capture) == self.local_scope_capture {
            return Some(LocalKind::Scope {
                inherit: !self.not_scope_inherits.contains(&pattern),
            });
        }
        if !definition_captures.contains_key(&node.capture) {
            return None;
        }
        let range = node.node.byte_range();
        if range.is_empty() {
            // a name the parser misses
            return None;
        }
        let name = match source
            .byte_slice(range.start as usize..range.end as usize)
            .into()
        {
            Cow::Borrowed(inner) => KString::from_ref(inner),
            Cow::Owned(inner) => KString::from_string(inner),
        };
        let capture = node.capture;
        Some(LocalKind::Definition { capture, name })
    }
}

impl Syntax {
    /// Brings the locals of a layer up to date with its new tree: those in the regions that
    /// changed are looked up again, the others only move.
    pub(crate) fn run_local_query(
        &mut self,
        layer: Layer,
        change: &Change,
        source: RopeSlice<'_>,
        loader: &impl LanguageLoader,
    ) {
        let layer_data = self.layer_mut(layer);
        let Some(LanguageConfig {
            injection_query: query,
            ..
        }) = loader.get_config(layer_data.language)
        else {
            return;
        };
        let definition_captures = query.local_definition_captures.load_full();
        if definition_captures.is_empty() {
            return;
        }

        let tree = layer_data.parse_tree.as_ref().unwrap();
        let mut old = take(&mut layer_data.locals);
        // another theme may have a style for other definitions
        let same_definitions = old
            .definition_captures
            .is_some_and(|old| Arc::ptr_eq(&old, &definition_captures));
        let mut regions = match same_definitions {
            true if query.locals_use_supertypes => change.regions.for_supertypes(),
            true => change.regions.clone(),
            false => Regions::all(),
        };
        let edits = change.edits;
        let gave_up = Cell::new(false);
        if let Some((old_tree, old_source)) = &change.before {
            regions.settle(
                edits,
                tree,
                false,
                |range| {
                    let mut found = query.found_locals(
                        old_tree,
                        range,
                        *old_source,
                        &definition_captures,
                        &gave_up,
                    );
                    for found in &mut found {
                        found.start = edits.map_start(found.start);
                        found.end = edits.map_end(found.end).max(found.start);
                    }
                    found
                },
                |range| query.found_locals(tree, range, source, &definition_captures, &gave_up),
            );
        }
        let mut mapper = Mapper::new(edits);
        for capture in &mut old.captures {
            capture.range = mapper.map(&capture.range).range;
        }

        let mut captures = Vec::with_capacity(old.captures.len() + 1);
        let mut kept = old.captures.into_iter().peekable();
        for region in regions.iter() {
            while let Some(capture) = kept.next_if(|old| old.range.start < region.start) {
                captures.push(capture);
            }
            while kept.next_if(|old| old.range.start < region.end).is_some() {}
            let found = query.locals(tree, region.clone(), source, &definition_captures, &gave_up);
            // a match that isn't over at the end of the region has captures behind it: those are
            // in `kept`
            captures.extend(
                found
                    .into_iter()
                    .filter(|new| region.contains(&new.range.start)),
            );
        }
        captures.extend(kept);
        // two patterns may say the same of a node
        captures.dedup();
        layer_data.locals = Locals::new(captures, definition_captures);
        layer_data.incomplete |= gave_up.get();
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn cursor() {
        let mut locals = Locals::default();
        let scope1 = locals.push(ScopeData {
            definitions: Default::default(),
            range: 5..105,
            inherit: true,
            // NOTE: the subsequent call to `push` below will add scope2 to scope1's children.
            children: Default::default(),
            parent: Some(Scope::ROOT),
        });
        let scope2 = locals.push(ScopeData {
            definitions: Default::default(),
            range: 10..100,
            inherit: true,
            children: Default::default(),
            parent: Some(scope1),
        });

        let mut cursor = locals.scope_cursor(0);
        assert_eq!(cursor.current_scope(), Scope::ROOT);
        assert_eq!(cursor.advance(3), Scope::ROOT);
        assert_eq!(cursor.advance(5), scope1);
        assert_eq!(cursor.advance(8), scope1);
        assert_eq!(cursor.advance(10), scope2);
        assert_eq!(cursor.advance(50), scope2);
        assert_eq!(cursor.advance(100), scope1);
        assert_eq!(cursor.advance(105), Scope::ROOT);
        assert_eq!(cursor.advance(110), Scope::ROOT);

        let mut cursor = locals.scope_cursor(8);
        assert_eq!(cursor.current_scope(), scope1);
        assert_eq!(cursor.advance(10), scope2);
        assert_eq!(cursor.advance(100), scope1);
        assert_eq!(cursor.advance(110), Scope::ROOT);

        let mut cursor = locals.scope_cursor(10);
        assert_eq!(cursor.current_scope(), scope2);
        assert_eq!(cursor.advance(100), scope1);
        assert_eq!(cursor.advance(110), Scope::ROOT);
    }
}
