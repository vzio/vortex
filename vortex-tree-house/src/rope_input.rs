//! The text of a rope for the predicates of the queries (`#eq?`, `#any-of?`, `#match?`).
//!
//! The bindings compare a string with the text a chunk at a time, and take a word that begins in
//! one chunk of the rope and ends in the next for another word. So a chunk that ends soon after the
//! place asked for is given joined to the next ones: a string of up to [`LOOKAHEAD`] bytes is
//! always in one.

use std::ops::Range;

use regex_cursor::{Cursor, RopeyCursor};
use ropey::RopeSlice;
use tree_sitter::Input;

/// More than the longest string that a query compares with.
const LOOKAHEAD: usize = 128;

/// A jump further than this starts at the place, and not chunk by chunk from the last one.
const FAR: usize = 4096;

pub struct RopeInput<'a> {
    src: RopeSlice<'a>,
    cursor: Chunks<'a>,
}

impl<'a> RopeInput<'a> {
    pub fn new(src: RopeSlice<'a>) -> Self {
        Self {
            src,
            cursor: Chunks {
                cursor: RopeyCursor::new(src),
                joined: None,
            },
        }
    }
}

impl<'a> Input for RopeInput<'a> {
    type Cursor = Chunks<'a>;

    fn cursor_at(&mut self, offset: u32) -> &mut Chunks<'a> {
        let offset = offset as usize;
        debug_assert!(offset <= self.src.len_bytes());
        let end = (offset + LOOKAHEAD).min(self.src.len_bytes());
        let has = |chunks: &Chunks| {
            chunks.offset() <= offset && end <= chunks.offset() + chunks.chunk().len()
        };
        if has(&self.cursor) {
            return &mut self.cursor;
        }
        let from = self.cursor.offset();
        if offset < from || offset - from > FAR {
            self.cursor.cursor = RopeyCursor::at(self.src, offset);
        } else {
            self.cursor.split();
            let cursor = &mut self.cursor.cursor;
            while cursor.offset() + cursor.chunk().len() <= offset && cursor.advance() {}
        }
        self.cursor.joined = None;
        if !has(&self.cursor) {
            self.cursor.join(end);
        }
        &mut self.cursor
    }

    fn eq(&mut self, range1: Range<u32>, range2: Range<u32>) -> bool {
        let slice = |range: Range<u32>| {
            self.src
                .byte_slice(range.start as usize..range.end as usize)
        };
        slice(range1) == slice(range2)
    }
}

/// The chunks of a rope, some of them joined into one.
pub struct Chunks<'a> {
    /// At the last of the chunks in `joined`, if there are any.
    cursor: RopeyCursor<'a>,
    joined: Option<Joined>,
}

struct Joined {
    text: Vec<u8>,
    offset: usize,
    /// How many chunks of the rope it is made of.
    chunks: usize,
}

impl Chunks<'_> {
    /// Joins the chunk of the cursor and the next ones, up to `end`.
    fn join(&mut self, end: usize) {
        let mut joined = Joined {
            text: self.cursor.chunk().to_vec(),
            offset: self.cursor.offset(),
            chunks: 1,
        };
        while joined.offset + joined.text.len() < end && self.cursor.advance() {
            joined.text.extend_from_slice(self.cursor.chunk());
            joined.chunks += 1;
        }
        self.joined = Some(joined);
    }

    /// Goes back to the first of the chunks that are joined.
    fn split(&mut self) {
        if let Some(joined) = self.joined.take() {
            for _ in 1..joined.chunks {
                self.cursor.backtrack();
            }
        }
    }
}

impl Cursor for Chunks<'_> {
    fn chunk(&self) -> &[u8] {
        match &self.joined {
            Some(joined) => &joined.text,
            None => self.cursor.chunk(),
        }
    }

    fn advance(&mut self) -> bool {
        let advanced = self.cursor.advance();
        if advanced {
            self.joined = None;
        }
        advanced
    }

    fn backtrack(&mut self) -> bool {
        if self.offset() == 0 {
            return false;
        }
        self.split();
        self.cursor.backtrack()
    }

    fn total_bytes(&self) -> Option<usize> {
        self.cursor.total_bytes()
    }

    fn offset(&self) -> usize {
        match &self.joined {
            Some(joined) => joined.offset,
            None => self.cursor.offset(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::RopeBuilder;

    /// A rope of several chunks, with a character of two bytes near their ends.
    fn rope() -> ropey::Rope {
        let mut builder = RopeBuilder::new();
        for i in 0..2000 {
            builder.append(&format!("word{i} é "));
        }
        let rope = builder.finish();
        assert!(rope.chunks().count() > 10);
        rope
    }

    #[test]
    fn what_follows_a_place_is_in_one_chunk() {
        let rope = rope();
        let text = rope.to_string();
        let mut input = RopeInput::new(rope.slice(..));
        // forwards, then all over
        let near = (0..text.len()).step_by(7);
        let far = (0..500).map(|i| i * 7919 % (text.len() + 1));
        for offset in near.chain(far).chain([text.len()]) {
            let cursor = input.cursor_at(offset as u32);
            let end = (offset + LOOKAHEAD).min(text.len());
            let (from, chunk) = (cursor.offset(), cursor.chunk());
            assert_eq!(
                &chunk[offset - from..end - from],
                &text.as_bytes()[offset..end]
            );
        }
    }

    #[test]
    fn the_chunks_around_joined_ones_are_the_rope() {
        let rope = rope();
        let text = rope.to_string();
        let end = rope.chunks().take(3).map(str::len).sum::<usize>();
        let mut input = RopeInput::new(rope.slice(..));
        let cursor = input.cursor_at(end as u32 - 3);
        assert!(cursor.joined.is_some());
        let mut after = cursor.chunk().to_vec();
        let from = cursor.offset();
        while cursor.advance() {
            assert_eq!(cursor.offset(), from + after.len());
            after.extend_from_slice(cursor.chunk());
        }
        assert_eq!(after, text.as_bytes()[from..]);

        let cursor = input.cursor_at(end as u32 - 3);
        let mut before = Vec::new();
        while cursor.backtrack() {
            before.splice(0..0, cursor.chunk().iter().copied());
        }
        assert_eq!(cursor.offset(), 0);
        assert_eq!(before, text.as_bytes()[..from]);
    }
}
