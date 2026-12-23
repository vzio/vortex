use std::cmp::Reverse;
use std::iter::{self, from_fn, Peekable};
use std::mem::take;
use std::sync::Arc;

use arc_swap::ArcSwap;
use hashbrown::{HashMap, HashSet};
use once_cell::sync::Lazy;
use regex_cursor::engines::meta::Regex;
use ropey::RopeSlice;

use crate::config::{LanguageConfig, LanguageLoader};
use crate::highlighter::Highlight;
use crate::incremental::{uses_supertypes, Edits, Found, Mapper};
use crate::locals::Locals;
use crate::parse::{Change, LayerUpdateFlags};
use crate::{Injection, Language, Layer, LayerData, Range, Syntax, TREE_SITTER_MATCH_LIMIT};
use tree_sitter::{
    query::{self, InvalidPredicateError, UserPredicate},
    Capture, Grammar, InactiveQueryCursor, MatchedNodeIdx, Node, Pattern, Query, QueryMatch, Tree,
};

const SHEBANG: &str = r"#!\s*(?:\S*[/\\](?:env\s+(?:\-\S+\s+)*)?)?([^\s\.\d]+)";
static SHEBANG_REGEX: Lazy<Regex> = Lazy::new(|| Regex::new(SHEBANG).unwrap());

#[derive(Clone, Default, Debug)]
pub struct InjectionProperties {
    include_children: IncludedChildren,
    language: Option<Box<str>>,
    combined: bool,
}

/// An indicator in the document or query source file which used by the loader to know which
/// language an injection should use.
///
/// For example if a query sets a property `(#set! injection.language "rust")` then the loader
/// should load the Rust language. Alternatively the loader might be asked to load a language
/// based on some text in the document, for example a markdown code fence language name.
#[derive(Debug, Clone, Copy)]
pub enum InjectionLanguageMarker<'a> {
    /// The language is specified by name in the injection query itself.
    ///
    /// For example `(#set! injection.language "rust")`. These names should match exactly and so
    /// they can be looked up by equality - very efficiently.
    Name(&'a str),
    /// The language is specified by name - or similar - within the parsed document.
    ///
    /// This is slightly different than the `ExactName` variant: within a document you might
    /// specify Markdown as "md" or "markdown" for example. The loader should look up the language
    /// name by longest matching regex.
    Match(RopeSlice<'a>),
    Filename(RopeSlice<'a>),
    Shebang(RopeSlice<'a>),
}

#[derive(Clone, Debug)]
pub struct InjectionQueryMatch<'tree> {
    include_children: IncludedChildren,
    language: Language,
    scope: Option<InjectionScope>,
    node: Node<'tree>,
    last_match: bool,
    pattern: Pattern,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum InjectionScope {
    Match {
        id: u32,
    },
    Pattern {
        pattern: Pattern,
        language: Language,
    },
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum IncludedChildren {
    #[default]
    None,
    All,
    Unnamed,
}

#[derive(Debug)]
pub struct InjectionsQuery {
    injection_query: Query,
    injection_properties: HashMap<Pattern, InjectionProperties>,
    injection_content_capture: Option<Capture>,
    injection_language_capture: Option<Capture>,
    injection_filename_capture: Option<Capture>,
    injection_shebang_capture: Option<Capture>,
    // Note that the injections query is concatenated with the locals query.
    pub(crate) local_query: Query,
    /// Whether they ask for supertypes: see [`crate::incremental`].
    injections_use_supertypes: bool,
    pub(crate) locals_use_supertypes: bool,
    // TODO: Use a Vec<bool> instead?
    pub(crate) not_scope_inherits: HashSet<Pattern>,
    pub(crate) local_scope_capture: Option<Capture>,
    pub(crate) local_definition_captures: ArcSwap<HashMap<Capture, Highlight>>,
}

impl InjectionsQuery {
    pub fn new(
        grammar: Grammar,
        injection_query_text: &str,
        local_query_text: &str,
    ) -> Result<Self, query::ParseError> {
        let mut query_source =
            String::with_capacity(injection_query_text.len() + local_query_text.len());
        query_source.push_str(injection_query_text);
        query_source.push_str(local_query_text);

        let mut injection_properties: HashMap<Pattern, InjectionProperties> = HashMap::new();
        let mut not_scope_inherits = HashSet::new();
        let injection_query = Query::new(grammar, injection_query_text, |pattern, predicate| {
            match predicate {
                // injections
                UserPredicate::SetProperty {
                    key: "injection.include-unnamed-children",
                    val: None,
                } => {
                    injection_properties
                        .entry(pattern)
                        .or_default()
                        .include_children = IncludedChildren::Unnamed
                }
                UserPredicate::SetProperty {
                    key: "injection.include-children",
                    val: None,
                } => {
                    injection_properties
                        .entry(pattern)
                        .or_default()
                        .include_children = IncludedChildren::All
                }
                UserPredicate::SetProperty {
                    key: "injection.language",
                    val: Some(lang),
                } => injection_properties.entry(pattern).or_default().language = Some(lang.into()),
                UserPredicate::SetProperty {
                    key: "injection.combined",
                    val: None,
                } => injection_properties.entry(pattern).or_default().combined = true,
                predicate => {
                    return Err(InvalidPredicateError::unknown(predicate));
                }
            }
            Ok(())
        })?;
        let mut local_query = Query::new(grammar, local_query_text, |pattern, predicate| {
            match predicate {
                UserPredicate::SetProperty {
                    key: "local.scope-inherits",
                    val,
                } => {
                    if val.is_some_and(|val| val != "true") {
                        not_scope_inherits.insert(pattern);
                    }
                }
                predicate => {
                    return Err(InvalidPredicateError::unknown(predicate));
                }
            }
            Ok(())
        })?;

        // The injection queries do not track references - these are read by the highlight
        // query instead.
        local_query.disable_capture("local.reference");

        Ok(InjectionsQuery {
            injection_properties,
            injection_content_capture: injection_query.get_capture("injection.content"),
            injection_language_capture: injection_query.get_capture("injection.language"),
            injection_filename_capture: injection_query.get_capture("injection.filename"),
            injection_shebang_capture: injection_query.get_capture("injection.shebang"),
            injection_query,
            not_scope_inherits,
            local_scope_capture: local_query.get_capture("local.scope"),
            local_definition_captures: ArcSwap::from_pointee(HashMap::new()),
            local_query,
            injections_use_supertypes: uses_supertypes(injection_query_text),
            locals_use_supertypes: uses_supertypes(local_query_text),
        })
    }

    pub(crate) fn configure(&self, f: &mut impl FnMut(&str) -> Option<Highlight>) {
        let local_definition_captures = self
            .local_query
            .captures()
            .filter_map(|(capture, name)| {
                let suffix = name.strip_prefix("local.definition.")?;
                Some((capture, f(suffix)?))
            })
            .collect();
        self.local_definition_captures
            .store(Arc::new(local_definition_captures));
    }

    /// Whether a query over the whole tree has more matches under way than a cursor follows: it
    /// then leaves some out, which one that runs over a part finds.
    pub(crate) fn overflows(&self, tree: &Tree, source: RopeSlice) -> bool {
        [&self.injection_query, &self.local_query]
            .into_iter()
            .any(|query| {
                let mut cursor = InactiveQueryCursor::new(0..u32::MAX, TREE_SITTER_MATCH_LIMIT)
                    .execute_query(query, &tree.root_node(), source);
                while cursor.next_match().is_some() {}
                cursor.reuse().did_exceed_match_limit()
            })
    }

    /// The language of the injections of a match, if there is one for it.
    fn language_of<'a>(
        &self,
        query_match: &QueryMatch<'_, '_>,
        source: RopeSlice<'a>,
        loader: &impl LanguageLoader,
    ) -> Option<Language> {
        let mut marker = None;
        for matched_node in query_match.matched_nodes() {
            let capture = Some(matched_node.capture);
            if capture == self.injection_language_capture {
                let range = matched_node.node.byte_range();
                marker = Some(InjectionLanguageMarker::Match(
                    source.byte_slice(range.start as usize..range.end as usize),
                ));
            } else if capture == self.injection_filename_capture {
                let range = matched_node.node.byte_range();
                marker = Some(InjectionLanguageMarker::Filename(
                    source.byte_slice(range.start as usize..range.end as usize),
                ));
            } else if capture == self.injection_shebang_capture {
                let range = matched_node.node.byte_range();
                let node_slice = source.byte_slice(range.start as usize..range.end as usize);

                // some languages allow space and newlines before the actual string content
                // so a shebang could be on either the first or second line
                let lines = if let Ok(end) = node_slice.try_line_to_byte(2) {
                    node_slice.byte_slice(..end)
                } else {
                    node_slice
                };

                marker = SHEBANG_REGEX
                    .captures_iter(regex_cursor::Input::new(lines))
                    .map(|cap| {
                        let cap = lines.byte_slice(cap.get_group(1).unwrap().range());
                        InjectionLanguageMarker::Shebang(cap)
                    })
                    .next()
            }
        }
        let properties = self.injection_properties.get(&query_match.pattern());
        let marker = marker.or(properties
            .and_then(|p| p.language.as_deref())
            .map(InjectionLanguageMarker::Name))?;
        loader.language_for_marker(marker)
    }

    fn process_match<'tree>(
        &self,
        query_match: &QueryMatch<'_, 'tree>,
        node_idx: MatchedNodeIdx,
        source: RopeSlice<'_>,
        loader: &impl LanguageLoader,
    ) -> Option<InjectionQueryMatch<'tree>> {
        let properties = self.injection_properties.get(&query_match.pattern());

        let mut last_content_node = 0;
        let mut content_nodes = 0;
        for (i, matched_node) in query_match.matched_nodes().enumerate() {
            if Some(matched_node.capture) == self.injection_content_capture {
                content_nodes += 1;

                last_content_node = i as u32;
            }
        }

        let language = self.language_of(query_match, source, loader)?;
        let scope = if properties.is_some_and(|p| p.combined) {
            Some(InjectionScope::Pattern {
                pattern: query_match.pattern(),
                language,
            })
        } else if content_nodes != 1 {
            Some(InjectionScope::Match {
                id: query_match.id(),
            })
        } else {
            None
        };

        Some(InjectionQueryMatch {
            language,
            scope,
            include_children: properties.map(|p| p.include_children).unwrap_or_default(),
            node: query_match.matched_node(node_idx).node.clone(),
            last_match: last_content_node == node_idx,
            pattern: query_match.pattern(),
        })
    }

    /// The injections of the matches rooted in `within`, as they come: a match with several
    /// contents counts as one, from the first to the last.
    fn found(
        &self,
        tree: &Tree,
        within: Range,
        source: RopeSlice,
        loader: &impl LanguageLoader,
    ) -> Vec<Found<(Pattern, Language)>> {
        let mut cursor = InactiveQueryCursor::new(within, TREE_SITTER_MATCH_LIMIT).execute_query(
            &self.injection_query,
            &tree.root_node(),
            source,
        );
        let mut found = Vec::new();
        while let Some(query_match) = cursor.next_match() {
            let contents = query_match.nodes_for_capture(self.injection_content_capture.unwrap());
            let range = contents
                .map(Node::byte_range)
                .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end));
            let (Some(range), Some(language)) =
                (range, self.language_of(&query_match, source, loader))
            else {
                continue;
            };
            found.push(Found {
                start: range.start,
                end: range.end,
                what: (query_match.pattern(), language),
            });
        }
        found
    }

    /// Executes the query on the given input and return an iterator of
    /// injection ranges together with their injection properties
    ///
    /// The ranges yielded by the iterator have an ascending start range.
    /// The ranges do not overlap exactly (matches of the exact same node are
    /// resolved with normal precedence rules). However, ranges can be nested.
    /// For example:
    ///
    /// ``` no-compile
    ///   | range 2 |
    /// |   range 1  |
    /// ```
    /// is possible and will always result in iteration order [range1, range2].
    /// This case should be handled by the calling function
    ///
    /// Only the ranges with something in `within` are given.
    fn execute<'a>(
        &'a self,
        node: &Node<'a>,
        within: Range,
        source: RopeSlice<'a>,
        loader: &'a impl LanguageLoader,
    ) -> impl Iterator<Item = InjectionQueryMatch<'a>> + 'a {
        let mut cursor = InactiveQueryCursor::new(within, TREE_SITTER_MATCH_LIMIT).execute_query(
            &self.injection_query,
            node,
            source,
        );
        let injection_content_capture = self.injection_content_capture.unwrap();
        let iter = iter::from_fn(move || loop {
            let (query_match, node_idx) = cursor.next_matched_node()?;
            if query_match.matched_node(node_idx).capture != injection_content_capture {
                continue;
            }
            let Some(mat) = self.process_match(&query_match, node_idx, source, loader) else {
                query_match.remove();
                continue;
            };
            let range = query_match.matched_node(node_idx).node.byte_range();
            if mat.last_match {
                query_match.remove();
            }
            if range.is_empty() {
                continue;
            }
            break Some(mat);
        });
        let mut buf = Vec::new();
        let mut iter = iter.peekable();
        // handle identical/overlapping matches to correctly account for precedence
        iter::from_fn(move || {
            if let Some(mat) = buf.pop() {
                return Some(mat);
            }
            let mut res = iter.next()?;
            // if children are not included then nested injections don't
            // interfere with each other unless exactly identical. Since
            // this is the default setting we have a fastpath for it
            if res.include_children == IncludedChildren::None {
                let mut fast_return = true;
                while let Some(overlap) =
                    iter.next_if(|mat| mat.node.byte_range() == res.node.byte_range())
                {
                    if overlap.include_children != IncludedChildren::None {
                        buf.push(overlap);
                        fast_return = false;
                        break;
                    }
                    // Prefer the last capture which matches this exact node.
                    res = overlap;
                }
                if fast_return {
                    return Some(res);
                }
            }

            // we if can't use the fastpath we accumulate all overlapping matches
            // and then sort them according to precedence rules...
            while let Some(overlap) = iter.next_if(|mat| mat.node.end_byte() <= res.node.end_byte())
            {
                buf.push(overlap)
            }
            if buf.is_empty() {
                return Some(res);
            }
            buf.push(res);
            buf.sort_unstable_by_key(|mat| (mat.pattern, Reverse(mat.node.start_byte())));
            buf.pop()
        })
    }
}

impl Syntax {
    /// Brings the injections of a layer up to date with its new tree: those in the regions that
    /// changed are looked up again, the others only move.
    pub(crate) fn run_injection_query(
        &mut self,
        layer: Layer,
        change: &Change,
        source: RopeSlice<'_>,
        loader: &impl LanguageLoader,
        mut parse_layer: impl FnMut(Layer),
    ) {
        let layer_data = self.layer_mut(layer);
        let Some(LanguageConfig {
            injection_query: query,
            ..
        }) = loader.get_config(layer_data.language)
        else {
            return;
        };
        if query.injection_content_capture.is_none() {
            return;
        }

        // work around borrow checker
        let parent_ranges = take(&mut layer_data.ranges);
        let tree = layer_data.parse_tree.take().unwrap();
        let mut old_injections = take(&mut layer_data.injections);
        self.map_injections(&mut old_injections, change.edits);

        let mut regions = match query.injections_use_supertypes {
            true => change.regions.for_supertypes(),
            false => change.regions.clone(),
        };
        if let Some((old_tree, old_source)) = &change.before {
            let edits = change.edits;
            regions.settle(
                edits,
                &tree,
                true,
                |range| {
                    let mut found = query.found(old_tree, range, *old_source, loader);
                    for found in &mut found {
                        found.start = edits.map_start(found.start);
                        found.end = edits.map_end(found.end).max(found.start);
                    }
                    found
                },
                |range| query.found(&tree, range, source, loader),
            );
        }

        let mut injections: Vec<Injection> = Vec::with_capacity(old_injections.len() + 1);
        if regions.is_empty() {
            injections = old_injections;
        } else {
            // the layers whose ranges may not be what they were
            let mut changed: Vec<(Layer, Vec<tree_sitter::Range>)> = Vec::new();
            let mut combined: HashMap<(Pattern, Language), Layer> = HashMap::new();
            if query.injection_properties.values().any(|p| p.combined) {
                for injection in &old_injections {
                    let child = self.layer(injection.layer);
                    if let Some(pattern) = child.combined {
                        combined.insert((pattern, child.language), injection.layer);
                    }
                }
            }
            let mut old_injections = old_injections.into_iter().peekable();
            for region in regions.iter() {
                while let Some(kept) = old_injections.next_if(|old| old.range.end <= region.start) {
                    self.keep(kept, &mut injections, &mut changed);
                }
                let mut gone = Vec::new();
                while let Some(old) = old_injections.next_if(|old| old.range.start < region.end) {
                    self.collect(old.layer, &mut changed);
                    gone.push(old);
                }
                // what a match has outside the region is kept
                let matches = query
                    .execute(&tree.root_node(), region.clone(), source, loader)
                    .filter(|found| {
                        let node = found.node.byte_range();
                        node.start < region.end && region.start < node.end
                    });
                let found = self.inject(layer, matches, gone, &parent_ranges, &mut combined);
                for injection in &found {
                    self.collect(injection.layer, &mut changed);
                }
                injections.extend(found);
            }
            for kept in old_injections {
                self.keep(kept, &mut injections, &mut changed);
            }

            if !changed.is_empty() {
                for injection in &injections {
                    let child = self.layer_mut(injection.layer);
                    if child.flags.collected {
                        child.ranges.push(ts_range(&injection.range));
                    }
                }
            }
            for (child, old_ranges) in changed {
                let child = self.layer_mut(child);
                if child.ranges != old_ranges {
                    child.flags.modified = true;
                    child.flags.reshaped = true;
                }
            }
        }

        for injection in &injections {
            let child = self.layer_mut(injection.layer);
            if !child.flags.touched {
                child.flags.touched = true;
                parse_layer(injection.layer);
            }
        }

        let layer_data = self.layer_mut(layer);
        layer_data.ranges = parent_ranges;
        layer_data.parse_tree = Some(tree);
        layer_data.injections = injections;
    }

    /// Keeps an injection outside the regions looked up again, unless its text was deleted.
    fn keep(
        &mut self,
        injection: Injection,
        injections: &mut Vec<Injection>,
        changed: &mut Vec<(Layer, Vec<tree_sitter::Range>)>,
    ) {
        if injection.range.is_empty() {
            self.collect(injection.layer, changed);
        } else {
            injections.push(injection);
        }
    }

    /// Has the ranges of `layer` collected again, once all its injections are known.
    fn collect(&mut self, layer: Layer, changed: &mut Vec<(Layer, Vec<tree_sitter::Range>)>) {
        let layer_data = self.layer_mut(layer);
        if !layer_data.flags.collected {
            layer_data.flags.collected = true;
            changed.push((layer, take(&mut layer_data.ranges)));
        }
    }

    /// The injections of `matches`, those of a region of `parent`, taking over the layers of the
    /// ones that were there before (`old`) and the layers its patterns combine.
    fn inject<'a>(
        &mut self,
        parent: Layer,
        matches: impl Iterator<Item = InjectionQueryMatch<'a>>,
        old: Vec<Injection>,
        parent_ranges: &[tree_sitter::Range],
        combined: &mut HashMap<(Pattern, Language), Layer>,
    ) -> Vec<Injection> {
        let mut old = old.into_iter().peekable();
        let mut injections: Vec<Injection> = Vec::new();
        let mut of_match: HashMap<u32, Layer> = HashMap::new();
        for mat in matches {
            let matched_node_range = mat.node.byte_range();
            let mut insert_position = injections.len();
            // if a parent node already has an injection ignore this injection
            // in theory the first condition would be enough to detect that
            // however in case the parent node does not include children it
            // is possible that one of these children is another separate
            // injection. In these cases we cannot skip the injection
            //
            // also the precedence sorting (and rare intersection) means that
            // overlapping injections may be sorted not by position but by
            // precedence (highest precedence first). the code here ensures
            // that injections get sorted to the correct position
            if let Some(last_injection) = injections
                .last()
                .filter(|injection| ranges_intersect(&injection.range, &matched_node_range))
            {
                // this condition is not needed but serves as fast path
                // for common cases
                if last_injection.range.start <= matched_node_range.start {
                    continue;
                } else {
                    insert_position = injections.partition_point(|injection| {
                        injection.range.end <= matched_node_range.start
                    });
                    if injections[insert_position].range.start < matched_node_range.end {
                        continue;
                    }
                }
            }

            let language = mat.language;
            let layer = match mat.scope {
                Some(InjectionScope::Pattern { pattern, .. }) => *combined
                    .entry((pattern, language))
                    .or_insert_with(|| self.new_layer(parent, language, Some(pattern))),
                scope => {
                    let mut reuse = || {
                        self.reuse_injection(language, &matched_node_range, &mut old)
                            .unwrap_or_else(|| self.new_layer(parent, language, None))
                    };
                    match scope {
                        Some(InjectionScope::Match { id }) if mat.last_match => {
                            of_match.remove(&id).unwrap_or_else(reuse)
                        }
                        Some(InjectionScope::Match { id }) => {
                            *of_match.entry(id).or_insert_with(reuse)
                        }
                        _ => reuse(),
                    }
                }
            };

            let old_len = injections.len();
            for range in intersect_ranges(mat.include_children, mat.node, parent_ranges) {
                injections.push(Injection { range, layer });
            }
            if old_len != insert_position {
                let inserted = injections.len() - old_len;
                injections[insert_position..].rotate_right(inserted);
            }
        }
        // the pieces of a node go in together, before what is injected in the children between them
        injections.sort_by_key(|injection| injection.range.start);
        injections
    }

    /// Moves the injections of a layer with the edits, and the ranges of their layers. Says of
    /// these layers whether they moved and whether their text was edited.
    fn map_injections(&mut self, injections: &mut [Injection], edits: Edits) {
        let mut mapper = Mapper::new(edits);
        for injection in injections {
            let mapped = mapper.map(&injection.range);
            let layer_data = self.layer_mut(injection.layer);
            if !layer_data.flags.mapped {
                layer_data.flags.mapped = true;
                layer_data.ranges.clear();
            }
            layer_data.flags.moved |= mapped.range != injection.range;
            layer_data.flags.modified |= mapped.edited;
            layer_data.ranges.push(ts_range(&mapped.range));
            injection.range = mapped.range;
        }
    }

    fn new_layer(&mut self, parent: Layer, language: Language, combined: Option<Pattern>) -> Layer {
        let layer = self.layers.insert(LayerData {
            language,
            parse_tree: None,
            ranges: Vec::new(),
            injections: Vec::new(),
            combined,
            flags: LayerUpdateFlags::default(),
            parent: Some(parent),
            locals: Locals::default(),
        });
        Layer(layer as u32)
    }

    /// The layer of the injection that was where `new_range` is, if it can be its layer: with its
    /// tree, the new one is found faster.
    // TODO: only reuse if same pattern is matched
    fn reuse_injection(
        &mut self,
        language: Language,
        new_range: &Range,
        injections: &mut Peekable<impl Iterator<Item = Injection>>,
    ) -> Option<Layer> {
        while injections
            .next_if(|injection| injection.range.end <= new_range.start)
            .is_some()
        {}
        let injection = injections.next_if(|injection| {
            let layer_data = self.layer(injection.layer);
            injection.range.start < new_range.end
                && layer_data.language == language
                && layer_data.combined.is_none()
                && !layer_data.flags.reused
        })?;
        self.layer_mut(injection.layer).flags.reused = true;
        Some(injection.layer)
    }
}

fn ts_range(range: &Range) -> tree_sitter::Range {
    let point = tree_sitter::Point::ZERO;
    tree_sitter::Range::new(point, point, range.start, range.end)
}

fn intersect_ranges<'tree, 'p>(
    include_children: IncludedChildren,
    node: Node<'tree>,
    parent_ranges: &'p [tree_sitter::Range],
) -> impl Iterator<Item = Range> + use<'tree, 'p> {
    let range = node.byte_range();
    let i = parent_ranges.partition_point(|parent_range| parent_range.end_byte <= range.start);
    let parent_ranges = parent_ranges[i..]
        .iter()
        .map(|range| range.start_byte..range.end_byte);
    let excluded_ranges = node
        .children()
        .filter(move |node| match include_children {
            IncludedChildren::None => true,
            IncludedChildren::All => false,
            IncludedChildren::Unnamed => node.is_named(),
        })
        .map(|n| n.byte_range());

    intersect_ranges_impl(range, excluded_ranges, parent_ranges)
}

/// Creates an iterator over the subtraction of one set of ranges from another.
///
/// Given two iterators that yield a sorted series of ranges, this function
/// returns a new iterator that yields a series of ranges, equivalent to the
/// ranges from the first iterator, but excluding any ranges returned by the
/// second.
///
/// To reiterate, both iterators are assumed to return the ranges in sorted order.
fn exclude_ranges(
    mut ranges: impl Iterator<Item = Range>,
    excluded_ranges: impl Iterator<Item = Range>,
) -> impl Iterator<Item = Range> {
    let mut excluded_ranges = excluded_ranges.filter(|range| !range.is_empty());
    let mut next_range = ranges.next();
    let mut current_excluded_range = excluded_ranges.next();
    from_fn(move || {
        loop {
            let range = next_range.take()?;

            // Consume any ranges that precede the rest of the input ranges
            while let Some(excluded_range) = &current_excluded_range {
                if excluded_range.end <= range.start {
                    current_excluded_range = excluded_ranges.next()
                } else {
                    break;
                }
            }
            // Handle the next exclusion, if applicable
            if let Some(excluded_range) = &current_excluded_range {
                if ranges_intersect(&range, excluded_range) {
                    let preceding_range = range.start..excluded_range.start;
                    let remaining_range = excluded_range.end..range.end;

                    // Handle the rest of the range on the next iteration, if
                    // applicable, or take the next one.
                    if !remaining_range.is_empty() {
                        next_range = Some(remaining_range);
                        // This would also be handled by the loop above
                        current_excluded_range = excluded_ranges.next()
                    } else {
                        next_range = ranges.next()
                    }

                    // Return any part of the range that preceded the exclusion
                    if !preceding_range.is_empty() {
                        return Some(preceding_range);
                    } else {
                        continue;
                    }
                }
            }
            // Return any ranges that precede the next excluded range
            next_range = ranges.next();
            return Some(range);
        }
    })
}

/// Return an iterator over the ranges resulting from intersection calculation.
///
/// Given a range, a set of ranges to exclude, and a set of parent ranges,
/// this function calculates the intersection of range with the parent ranges,
/// minus the excluded ranges.
fn intersect_ranges_impl(
    mut range: Range,
    excluded_ranges: impl Iterator<Item = Range>,
    parent_ranges: impl Iterator<Item = Range>,
) -> impl Iterator<Item = Range> {
    // Skip ranges that end before the start of range
    let parent_ranges = parent_ranges.skip_while(move |r| r.end <= range.start);
    // filter by the excluded ranges
    let mut parent_ranges = exclude_ranges(parent_ranges, excluded_ranges).peekable();
    let mut next_parent_range = parent_ranges.next();
    // Pre-merge any adjacent parent ranges before the first iteration so that the very first
    // intersection is computed against the full merged span rather than just the first piece.
    while let Some(ref mut current) = next_parent_range {
        match parent_ranges.peek() {
            Some(next) if next.start == current.end => {
                current.end = next.end;
                parent_ranges.next();
            }
            _ => break,
        }
    }
    from_fn(move || {
        loop {
            // If either range is exhausted, so is this iterator
            let Some(parent_range) = &next_parent_range else {
                return None;
            };
            if range.is_empty() {
                return None;
            }

            // Discard non-intersecting part of range
            if parent_range.start > range.start {
                range.start = parent_range.start;
            }

            // Consume some or all of the range
            let intersection = range.start..std::cmp::min(range.end, parent_range.end);
            range.start = intersection.end;

            // Discard any parents that fully precede the new range, merging any adjacent ones
            // into the replacement so the next intersection is computed against the full span.
            while let Some(parent_range) = &next_parent_range {
                if parent_range.end <= range.start {
                    let mut next = parent_ranges.next();
                    while let Some(ref mut current) = next {
                        match parent_ranges.peek() {
                            Some(n) if n.start == current.end => {
                                current.end = n.end;
                                parent_ranges.next();
                            }
                            _ => break,
                        }
                    }
                    next_parent_range = next;
                } else {
                    break;
                }
            }

            // Return the part of the range that was consumed
            if !intersection.is_empty() {
                return Some(intersection);
            }
        }
    })
}

fn ranges_intersect(a: &Range, b: &Range) -> bool {
    // Adapted from <https://github.com/helix-editor/helix/blob/8df58b2e1779dcf0046fb51ae1893c1eebf01e7c/helix-core/src/selection.rs#L156-L163>
    a.start == b.start || (a.end > b.start && b.end > a.start)
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn exclude_ranges_no_exclusions() {
        let result: Vec<Range> =
            exclude_ranges([0..10, 20..30].into_iter(), [].into_iter()).collect();
        assert_eq!(result, vec![0..10, 20..30]);
    }

    #[test]
    fn exclude_ranges_excludes_prefix() {
        let result: Vec<Range> = exclude_ranges([0..10].into_iter(), [0..5].into_iter()).collect();
        assert_eq!(result, vec![5..10]);
    }

    #[test]
    fn exclude_ranges_excludes_suffix() {
        let result: Vec<Range> = exclude_ranges([0..10].into_iter(), [5..10].into_iter()).collect();
        assert_eq!(result, vec![0..5]);
    }

    #[test]
    fn exclude_ranges_excludes_middle() {
        let result: Vec<Range> = exclude_ranges([0..10].into_iter(), [3..7].into_iter()).collect();
        assert_eq!(result, vec![0..3, 7..10]);
    }

    #[test]
    fn exclude_ranges_full_exclusion() {
        let result: Vec<Range> = exclude_ranges([0..10].into_iter(), [0..10].into_iter()).collect();
        assert_eq!(result, vec![]);
    }

    #[test]
    fn exclude_ranges_multiple_exclusions() {
        let result: Vec<Range> =
            exclude_ranges([0..100].into_iter(), [10..20, 40..50, 70..80].into_iter()).collect();
        assert_eq!(result, vec![0..10, 20..40, 50..70, 80..100]);
    }

    #[test]
    fn exclude_ranges_spans_multiple_input_ranges() {
        let result: Vec<Range> =
            exclude_ranges([0..20, 30..50].into_iter(), [15..35].into_iter()).collect();
        assert_eq!(result, vec![0..15, 35..50]);
    }

    #[test]
    fn intersect_ranges_impl_basic() {
        let result: Vec<Range> =
            intersect_ranges_impl(10..50, [].into_iter(), [0..100].into_iter()).collect();
        assert_eq!(result, vec![10..50]);
    }

    #[test]
    fn intersect_ranges_impl_with_excluded_child() {
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [30..70].into_iter(), [0..100].into_iter()).collect();
        assert_eq!(result, vec![0..30, 70..100]);
    }

    #[test]
    fn intersect_ranges_impl_non_adjacent_parent_ranges() {
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [].into_iter(), [10..40, 60..90].into_iter()).collect();
        assert_eq!(result, vec![10..40, 60..90]);
    }

    #[test]
    fn intersect_ranges_impl_adjacent_parent_ranges() {
        // Two adjacent parent ranges must be merged into one to avoid emitting adjacent
        // injection ranges. The first range's adjacency to the second must be detected before
        // computing the first intersection, not after yielding it.
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [].into_iter(), [10..50, 50..80].into_iter()).collect();
        assert_eq!(result, vec![10..80]);
    }

    #[test]
    fn intersect_ranges_impl_three_adjacent_parent_ranges() {
        // All three adjacent ranges must be collapsed into one.
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [].into_iter(), [10..30, 30..50, 50..80].into_iter())
                .collect();
        assert_eq!(result, vec![10..80]);
    }

    #[test]
    fn intersect_ranges_impl_adjacent_then_gap() {
        // First two adjacent, third separated: merge only the adjacent pair.
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [].into_iter(), [10..30, 30..50, 60..80].into_iter())
                .collect();
        assert_eq!(result, vec![10..50, 60..80]);
    }

    #[test]
    fn intersect_ranges_impl_gap_then_adjacent() {
        // Gap then adjacent: the post-discard merge in the existing code already handles this,
        // but it should also be correct after the pre-merge fix.
        let result: Vec<Range> =
            intersect_ranges_impl(0..100, [].into_iter(), [10..30, 40..60, 60..80].into_iter())
                .collect();
        assert_eq!(result, vec![10..30, 40..80]);
    }
}
