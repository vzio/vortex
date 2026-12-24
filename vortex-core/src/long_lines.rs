//! Lines too long to walk grapheme by grapheme at every key: a minified file, a dump of data.
//!
//! Where a grapheme is on a line depends on everything before it. [`plain_run`] finds the text that
//! needs no walk, as each of its characters takes one cell; the
//! [`DocumentFormatter`](crate::doc_formatter::DocumentFormatter) jumps over it. What can't jump
//! (soft wrap, highlighting) leaves the lines out that [`long_lines`] finds.

use std::ops::Range;

use ropey::RopeSlice;
use vortex_stdx::rope::RopeSliceExt;

/// How long a line may be to be wrapped and highlighted, in bytes.
pub const LONGEST: usize = 256 * 1024;

/// A shorter run is walked: finding it takes as long.
pub const SHORTEST_RUN: usize = 128;

/// The lines longer than [`LONGEST`]. Such a line holds one of the places looked at, so that the
/// text isn't read: a few lookups for each megabyte.
pub fn long_lines(text: RopeSlice) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    for at in (LONGEST..text.len_bytes()).step_by(LONGEST) {
        let line = text.byte_to_line(at);
        if lines.last().is_some_and(|last| last.end > line) {
            continue;
        }
        if text.line_to_byte(line + 1) - text.line_to_byte(line) > LONGEST {
            lines.push(line..line + 1);
        }
    }
    lines
}

/// How many characters at the start of `text`, at most `limit`, are graphemes of one byte and one
/// cell: printable ASCII, but for the last one before anything else, which may combine with it.
pub fn plain_run(text: RopeSlice, limit: usize) -> usize {
    let is_plain = |byte: &u8| (b' '..=b'~').contains(byte);
    let mut run = 0;
    for chunk in text.chunks() {
        let chunk = chunk.as_bytes();
        // (whole blocks first, which the compiler checks many bytes at a time)
        let blocks = chunk
            .as_chunks::<64>()
            .0
            .iter()
            .take_while(|block| {
                block
                    .iter()
                    .fold(true, |plain, byte| plain & is_plain(byte))
            })
            .count();
        let rest = &chunk[blocks * 64..];
        let plain = blocks * 64 + rest.iter().take_while(|byte| is_plain(byte)).count();
        run += plain;
        if run > limit {
            return limit;
        }
        if plain < chunk.len() {
            return run.saturating_sub(1);
        }
    }
    run.min(limit)
}

/// The number of graphemes in `text`.
pub fn count_graphemes(text: RopeSlice) -> usize {
    let mut count = 0;
    let mut byte = 0;
    while byte < text.len_bytes() {
        let run = plain_run(text.byte_slice(byte..), usize::MAX);
        count += run;
        byte += run;
        // what follows the run, up to where another one may start
        let end = text.len_bytes();
        let from = byte;
        for grapheme in text.byte_slice(byte..).graphemes() {
            count += 1;
            byte += grapheme.len_bytes();
            if byte - from >= SHORTEST_RUN && byte < end {
                break;
            }
        }
    }
    count
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::Rope;

    #[test]
    fn the_lines_that_are_too_long() {
        let long = "x".repeat(LONGEST + 1);
        let short = "y".repeat(LONGEST - 1);
        let text = Rope::from(format!("a\n{long}\nb\n{short}\n{long}{long}\n{long}"));
        assert_eq!(long_lines(text.slice(..)), [1..2, 4..5, 5..6]);
        let text = Rope::from("a line\n".repeat(LONGEST));
        assert!(long_lines(text.slice(..)).is_empty());
    }

    #[test]
    fn a_plain_run_ends_before_what_may_combine() {
        let run = |text: &str, limit| plain_run(Rope::from(text).slice(..), limit);
        let plain = "plain text ".repeat(1000);
        assert_eq!(run(&plain, usize::MAX), plain.len());
        assert_eq!(run(&plain, 70), 70);
        for end in ["\n", "\t", "\u{301}", "é", "\r\n", "\u{7f}"] {
            let text = format!("{plain}{end}{plain}");
            assert_eq!(run(&text, usize::MAX), plain.len() - 1, "{end:?}");
        }
        assert_eq!(run("", 5), 0);
        assert_eq!(run("é", 5), 0);
    }

    #[test]
    fn graphemes_are_counted_over_runs() {
        for part in ["plain", "e\u{301}", "한글", "\r\n", "👩‍👩‍👧 family ", "\t"] {
            for times in [1, 50, 400] {
                let text = Rope::from(format!("{}{}", "ab ".repeat(times), part).repeat(times));
                let text = text.slice(..);
                assert_eq!(count_graphemes(text), text.graphemes().count(), "{part}");
            }
        }
    }
}
