use std::{cell::RefCell, ops::Range, sync::Arc};

use vortex_core::{
    long_lines::{long_lines, LONGEST},
    selective_wrap::{self, UnwrappedLines},
    RopeSlice, Syntax,
};

/// What the unwrapped lines of a document were computed for.
#[derive(Debug)]
struct UnwrappedKey {
    version: i32,
    /// The root node of the syntax tree, new with every parse.
    tree: usize,
    except: Box<[String]>,
}

/// Lines too long to wrap, as `long_lines` finds them.
type LongLines = Arc<[Range<usize>]>;

/// The lines of a document that wrap or don't, besides what `soft-wrap` says (selective soft wrap).
#[derive(Default)]
pub struct Wrapping {
    /// The lines that don't soft wrap, for the key they were computed for: they're found again
    /// when the text, the syntax tree or the setting changes.
    unwrapped: RefCell<Option<(UnwrappedKey, UnwrappedLines)>>,
    /// The lines too long to wrap, and the version of the text they were looked for in.
    long: RefCell<Option<(i32, LongLines)>>,
    /// The lines that soft wrap whatever `soft-wrap` says ([`Self::set_always`]).
    always: UnwrappedLines,
}

impl Wrapping {
    /// The lines that soft wrap whatever `soft-wrap` says.
    pub fn always(&self) -> &UnwrappedLines {
        &self.always
    }

    /// Makes `lines` soft wrap whatever `soft-wrap` says.
    pub fn set_always(&mut self, lines: Vec<Range<usize>>) {
        self.always = UnwrappedLines::new(lines);
    }

    /// The lines too long to wrap, looked for once per version of the text.
    pub(super) fn long_lines(&self, version: i32, text: RopeSlice) -> LongLines {
        if text.len_bytes() <= LONGEST {
            return Arc::default();
        }
        let mut cache = self.long.borrow_mut();
        match cache.as_ref() {
            Some((of, lines)) if *of == version => lines.clone(),
            _ => {
                let lines: LongLines = long_lines(text).into();
                *cache = Some((version, lines.clone()));
                lines
            }
        }
    }

    /// The lines of the nodes of kind `except` (selective soft wrap), from the syntax tree; none
    /// without one. Computed once per version of the text and tree.
    pub(super) fn unwrapped_lines(
        &self,
        version: i32,
        syntax: Option<&Syntax>,
        text: RopeSlice,
        except: &[String],
    ) -> UnwrappedLines {
        let Some(syntax) = syntax.filter(|_| !except.is_empty()) else {
            return UnwrappedLines::default();
        };
        let tree = syntax.tree().root_node().id();
        let mut cache = self.unwrapped.borrow_mut();
        if let Some((key, lines)) = cache.as_ref() {
            if key.version == version && key.tree == tree && *key.except == *except {
                return lines.clone();
            }
        }
        let lines = selective_wrap::unwrapped_lines(syntax, text, except);
        let key = UnwrappedKey {
            version,
            tree,
            except: except.into(),
        };
        *cache = Some((key, lines.clone()));
        lines
    }
}
