use std::mem::take;
use std::time::Duration;

use ropey::RopeSlice;
use tree_sitter::{Parser, Tree};

use crate::config::LanguageLoader;
use crate::incremental::{changed_ranges, Edits, Regions};
use crate::{Error, Layer, LayerData, Syntax};

/// What changed in a layer: where its queries look again.
pub(crate) struct Change<'a> {
    pub edits: Edits<'a>,
    /// The layer's tree before the edits, and the text it was of; `None` when all is new.
    pub before: Option<(Tree, RopeSlice<'a>)>,
    pub regions: Regions,
}

impl Syntax {
    /// Brings the trees up to date after the `edits` that made `source` of `old_source`. The
    /// edits are sorted and don't overlap, with their positions in `old_source`.
    ///
    /// What the edits don't change is only moved: a layer without an edit in its text isn't
    /// parsed, and the queries run where the trees have new nodes (see `crate::incremental`).
    pub fn update(
        &mut self,
        old_source: RopeSlice,
        source: RopeSlice,
        timeout: Duration,
        edits: &[tree_sitter::InputEdit],
        loader: &impl LanguageLoader,
    ) -> Result<(), Error> {
        // size limit of 512MiB, TS just cannot handle files this big (too
        // slow). Furthermore, TS uses 32 (signed) bit indices so this limit
        // must never be raised above 2GiB
        if source.len_bytes() >= 512 * 1024 * 1024 {
            return Err(Error::ExceededMaximumSize);
        }

        let mut queue = Vec::with_capacity(32);
        let root_flags = &mut self.layer_mut(self.root).flags;
        // The root layer is always considered.
        root_flags.touched = true;
        // If there was an edit then the root layer must've been modified.
        root_flags.modified = true;
        queue.push(self.root);

        let mut parser = Parser::new();

        let edits = Edits(edits);
        while let Some(layer) = queue.pop() {
            let layer_data = self.layer_mut(layer);
            if layer_data.ranges.is_empty() {
                // Skip re-parsing and querying layers without any ranges.
                continue;
            }
            let change =
                layer_data.update(&mut parser, old_source, source, timeout, edits, loader)?;
            self.run_injection_query(layer, &change, source, loader, |layer| queue.push(layer));
            self.run_local_query(layer, &change, source, loader);
        }

        if self.layer(self.root).parse_tree.is_none() {
            return Err(Error::NoRootConfig);
        }

        self.prune_dead_layers();
        Ok(())
    }

    /// The first thing [`update`](Self::update) left that the queries, run over all of the trees
    /// as they are, say otherwise: nothing, or it forgot to look somewhere. For tests.
    #[doc(hidden)]
    pub fn stale(&self, source: RopeSlice, loader: &impl LanguageLoader) -> Option<String> {
        // which layers go together, not their numbers
        let shape = |syntax: &Self, layer: Layer| {
            let mut layers = Vec::new();
            let shape = syntax.layer(layer).injections.iter().map(|injection| {
                let known = layers.iter().position(|layer| *layer == injection.layer);
                let number = known.unwrap_or_else(|| {
                    layers.push(injection.layer);
                    layers.len() - 1
                });
                let language = syntax.layer(injection.layer).language;
                (injection.range.clone(), number, language)
            });
            shape.collect::<Vec<_>>()
        };
        self.layers.iter().find_map(|(layer, data)| {
            let query = &loader.get_config(data.language)?.injection_query;
            if query.overflows(data.parse_tree.as_ref()?, source) {
                return None;
            }
            let layer = Layer(layer as u32);
            let change = Change {
                edits: Edits(&[]),
                before: None,
                regions: Regions::all(),
            };
            let mut full = self.clone();
            full.run_injection_query(layer, &change, source, loader, |_| ());
            full.run_local_query(layer, &change, source, loader);
            let (is, should) = (shape(self, layer), shape(&full, layer));
            if is != should {
                return Some(format!("injections of {layer:?}: {is:?}, not {should:?}"));
            }
            let (is, should) = (&data.locals, &full.layer(layer).locals);
            (is != should).then(|| format!("locals of {layer:?}: {is:?}, not {should:?}"))
        })
    }

    /// Whether a query had more matches under way than its cursor follows, and gave some up: another
    /// way to the same text can find those. For tests.
    #[doc(hidden)]
    pub fn gave_up(&self) -> bool {
        self.layers.iter().any(|(_, data)| data.incomplete)
    }

    /// Reset all `LayerUpdateFlags` and remove all untouched layers
    fn prune_dead_layers(&mut self) {
        self.layers
            .retain(|_, layer| take(&mut layer.flags).touched);
    }
}

/// The length in bytes up to which an injected text is parsed from its start at every change.
const PARSED_WHOLE: u32 = 2048;

impl LayerData {
    /// Brings the layer's tree up to date, and says where it changed.
    fn update<'a>(
        &mut self,
        parser: &mut Parser,
        old_source: RopeSlice<'a>,
        source: RopeSlice<'a>,
        timeout: Duration,
        edits: Edits<'a>,
        loader: &impl LanguageLoader,
    ) -> Result<Change<'a>, Error> {
        let flags = self.flags.clone();
        let Some(tree) = &mut self.parse_tree else {
            // always parse if this layer has never been parsed before
            self.parse(parser, source, timeout, loader)?;
            return Ok(Change {
                edits,
                before: None,
                regions: Regions::all(),
            });
        };
        let before = tree.clone();
        if flags.moved || flags.modified {
            for edit in edits.0.iter().rev() {
                // Apply the edits in reverse.
                // If we applied them in order then edit 1 would disrupt the positioning
                // of edit 2.
                tree.edit(edit);
            }
        }
        let regions = if flags.modified {
            let edited = tree.clone();
            let reused = self.parse(parser, source, timeout, loader)?;
            let incomplete = take(&mut self.incomplete);
            match &self.parse_tree {
                Some(tree) if reused && !flags.reshaped && !incomplete => {
                    changed_ranges(&edited, tree, edits)
                }
                _ => Regions::all(),
            }
        } else {
            // not in its text, but maybe between two pieces of it, where a node may span both
            let mut regions = Regions::default();
            if let [first, .., last] = &self.ranges[..] {
                regions = Regions::of_edits(edits);
                regions.keep_within(&(first.end_byte..last.start_byte));
            }
            regions
        };
        Ok(Change {
            edits,
            before: Some((before, old_source)),
            regions,
        })
    }

    /// Whether the tree it had was a start for the new one.
    fn parse(
        &mut self,
        parser: &mut Parser,
        source: RopeSlice,
        timeout: Duration,
        loader: &impl LanguageLoader,
    ) -> Result<bool, Error> {
        let Some(config) = loader.get_config(self.language) else {
            return Ok(false);
        };
        if let Err(err) = parser.set_grammar(config.grammar) {
            return Err(Error::IncompatibleGrammar(self.language, err));
        }
        parser
            .set_included_ranges(&self.ranges)
            .map_err(|_| Error::InvalidRanges)?;

        // HACK:
        // This is a workaround for a bug within the lexer (in the C library) or maybe within
        // tree-sitter-markdown which needs more debugging. When adding a new range to a combined
        // injection and passing the old tree, if the old tree doesn't already cover a wider range
        // than the newly added range, some assumptions are violated in the lexer and it tries to
        // access some invalid memory, resulting in a segfault. This workaround avoids that
        // situation by avoiding passing the old tree when the old tree's range doesn't cover the
        // total range of `self.ranges`.
        //
        // See <https://github.com/helix-editor/helix/pull/12972#issuecomment-2725410409>.
        //
        // A short text inside another is parsed whole too. Grammars that look far ahead, as that of
        // Markdown's emphasis does, don't always see from the old tree that what they looked at has
        // changed, and a parse of it all costs next to nothing.
        let start = self.ranges.first().map_or(0, |range| range.start_byte);
        let end = self.ranges.last().map_or(u32::MAX, |range| range.end_byte);
        let old_tree = self.parse_tree.as_ref();
        let old_tree = old_tree.filter(|_| end.saturating_sub(start) > PARSED_WHOLE);
        let tree = old_tree.filter(|tree| {
            let included_ranges_range = self.ranges.first().map(|r| r.start_byte).unwrap_or(0)
                ..self.ranges.last().map(|r| r.end_byte).unwrap_or(u32::MAX);
            // Allow re-parsing the root layer even though the range is larger. The root always
            // covers `0..u32::MAX`:
            if included_ranges_range == (0..u32::MAX) {
                return true;
            }
            let tree_range = tree.root_node().byte_range();
            tree_range.start <= included_ranges_range.start
                && tree_range.end >= included_ranges_range.end
        });

        let reused = tree.is_some();
        let tree = parser
            .parse_with_timeout(source, tree, timeout)
            .ok_or(Error::Timeout)?;
        self.parse_tree = Some(tree);
        Ok(reused)
    }
}

#[derive(Debug, PartialEq, Eq, Default, Clone)]
pub(crate) struct LayerUpdateFlags {
    /// An injection found now has taken the layer over.
    pub reused: bool,
    /// Its text changed: it is parsed again.
    pub modified: bool,
    /// Its text is elsewhere, or not all its pieces are, relative to each other.
    pub reshaped: bool,
    /// Its text moved.
    pub moved: bool,
    /// Its ranges are where the edits moved them.
    pub mapped: bool,
    /// The ranges it has now are being collected.
    pub collected: bool,
    /// It is still there.
    pub touched: bool,
}
