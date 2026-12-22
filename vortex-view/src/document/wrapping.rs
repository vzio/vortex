use std::cell::RefCell;

use vortex_core::{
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

/// The lines of a document that wrap or don't, besides what `soft-wrap` says (this fork:
/// selective soft wrap).
#[derive(Default)]
pub struct Wrapping {
    /// The lines that don't soft wrap, for the key they were computed for: they're found again
    /// when the text, the syntax tree or the setting changes.
    unwrapped: RefCell<Option<(UnwrappedKey, UnwrappedLines)>>,
    /// The lines that soft wrap whatever `soft-wrap` says ([`Self::set_always`]).
    always: UnwrappedLines,
}

impl Wrapping {
    /// The lines that soft wrap whatever `soft-wrap` says.
    pub fn always(&self) -> &UnwrappedLines {
        &self.always
    }

    /// Makes `lines` soft wrap whatever `soft-wrap` says.
    pub fn set_always(&mut self, lines: Vec<std::ops::Range<usize>>) {
        self.always = UnwrappedLines::new(lines);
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
