//! Jumping to a word by its label (`gw` and friends).

use super::*;
use vortex_core::movement;

pub(super) fn goto_word(cx: &mut Context) {
    jump_to_word(cx, Movement::Move)
}

pub(super) fn extend_to_word(cx: &mut Context) {
    jump_to_word(cx, Movement::Extend)
}

pub(super) fn jump_to_label(cx: &mut Context, labels: Vec<Range>, behaviour: Movement) {
    let doc = doc!(cx.editor);
    let alphabet = &cx.editor.config().jump_label_alphabet;
    if labels.is_empty() {
        return;
    }
    let alphabet_char = |i| {
        let mut res = Tendril::new();
        res.push(alphabet[i]);
        res
    };

    // Add label for each jump candidate to the View as virtual text.
    let text = doc.text().slice(..);
    let mut overlays: Vec<_> = labels
        .iter()
        .enumerate()
        .flat_map(|(i, range)| {
            [
                Overlay::new(range.from(), alphabet_char(i / alphabet.len())),
                Overlay::new(
                    graphemes::next_grapheme_boundary(text, range.from()),
                    alphabet_char(i % alphabet.len()),
                ),
            ]
        })
        .collect();
    overlays.sort_unstable_by_key(|overlay| overlay.char_idx);
    let (view, doc) = current!(cx.editor);
    doc.set_jump_labels(view.id, overlays);

    // Accept two characters matching a visible label. Jump to the candidate
    // for that label if it exists. With a lowercase alphabet (this fork), the case of the
    // label adds options: an uppercase first letter puts the cursor at the start, an
    // uppercase second letter takes the WORD around the word (see `label_target`).
    let primary_selection = doc.selection(view.id).primary();
    let view_id = view.id;
    let doc = doc.id();
    cx.on_next_key(move |cx, event| {
        let alphabet = &cx.editor.config().jump_label_alphabet;
        let cased = !alphabet.iter().any(|c| c.is_uppercase());
        let Some((i, at_start)) = event
            .char()
            .filter(|_| event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT)
            .and_then(|ch| label_index(alphabet, ch, cased))
        else {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            return;
        };
        let outer = i * alphabet.len();
        // Bail if the given character cannot be a jump label.
        if outer > labels.len() {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            return;
        }
        cx.on_next_key(move |cx, event| {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            let alphabet = &cx.editor.config().jump_label_alphabet;
            let cased = !alphabet.iter().any(|c| c.is_uppercase());
            let Some((inner, whole)) = event
                .char()
                .filter(|_| event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT)
                .and_then(|ch| label_index(alphabet, ch, cased))
            else {
                return;
            };
            if let Some(range) = labels.get(outer + inner).copied() {
                let text = doc!(cx.editor, &doc).text().slice(..);
                let range = if cased {
                    label_target(text, range, primary_selection, behaviour, at_start, whole)
                } else if behaviour == Movement::Extend {
                    let anchor = if range.anchor < range.head {
                        let from = primary_selection.from();
                        if range.anchor < from {
                            range.anchor
                        } else {
                            from
                        }
                    } else {
                        let to = primary_selection.to();
                        if range.anchor > to {
                            range.anchor
                        } else {
                            to
                        }
                    };
                    Range::new(anchor, range.head)
                } else {
                    range.with_direction(Direction::Forward)
                };
                let doc = doc_mut!(cx.editor, &doc);
                let view = view_mut!(cx.editor, view_id);
                let from = jump_from(view, doc);
                doc.set_selection(view_id, range.into());
                cx.editor.record_jump(Jump::Label, from);
            }
        });
    });
}

/// The index in `alphabet` of a typed label character, and whether it was typed uppercase: with
/// a lowercase alphabet (`cased`), an uppercase letter is its lowercase one with an option (this
/// fork); an alphabet with uppercase letters takes characters as they are.
pub(super) fn label_index(alphabet: &[char], ch: char, cased: bool) -> Option<(usize, bool)> {
    if let Some(i) = alphabet.iter().position(|&it| it == ch) {
        return Some((i, false));
    }
    if !cased || !ch.is_uppercase() {
        return None;
    }
    let mut lower = ch.to_lowercase();
    let (Some(lower), None) = (lower.next(), lower.next()) else {
        return None;
    };
    alphabet
        .iter()
        .position(|&it| it == lower)
        .map(|i| (i, true))
}

/// What a label of `gw` selects (this fork), with a lowercase alphabet: the labeled word, or the
/// WORD around it (`whole`: everything up to whitespace, as `W` is to `w`), with the cursor at
/// its end or at its start (`at_start`). Extending, the selection grows from the primary one's
/// far side to the cursor's place in the target.
pub(super) fn label_target(
    text: RopeSlice,
    word: Range,
    primary: Range,
    behaviour: Movement,
    at_start: bool,
    whole: bool,
) -> Range {
    let (mut from, mut to) = (word.from(), word.to());
    if whole {
        let blank = |c: char| c.is_whitespace();
        while from > 0 && !blank(text.char(from - 1)) {
            from -= 1;
        }
        while to < text.len_chars() && !blank(text.char(to)) {
            to += 1;
        }
    }
    if behaviour != Movement::Extend {
        return if at_start {
            Range::new(to, from)
        } else {
            Range::new(from, to)
        };
    }
    if from >= primary.from() {
        // forward from the selection's start: the cursor on the target's last or first character
        let head = if at_start {
            graphemes::next_grapheme_boundary(text, from)
        } else {
            to
        };
        Range::new(primary.from(), head)
    } else {
        // backward from the selection's end
        let head = if at_start {
            from
        } else {
            graphemes::prev_grapheme_boundary(text, to)
        };
        Range::new(primary.to().max(to), head)
    }
}

pub(super) fn jump_to_word(cx: &mut Context, behaviour: Movement) {
    // Calculate the jump candidates: ranges for any visible words with two or
    // more characters.
    let alphabet = &cx.editor.config().jump_label_alphabet;
    if alphabet.is_empty() {
        return;
    }

    let jump_label_limit = alphabet.len() * alphabet.len();
    let mut words = Vec::with_capacity(jump_label_limit);
    let (view, doc) = current_ref!(cx.editor);
    let text = doc.text().slice(..);

    // This is not necessarily exact if there is virtual text like soft wrap.
    // It's ok though because the extra jump labels will not be rendered.
    let start = text.line_to_char(text.char_to_line(doc.view_offset(view.id).anchor));
    let end = text.line_to_char(view.estimate_last_doc_line(doc) + 1);

    let primary_selection = doc.selection(view.id).primary();
    let cursor = primary_selection.cursor(text);
    let mut cursor_fwd = Range::point(cursor);
    let mut cursor_rev = Range::point(cursor);
    if text.get_char(cursor).is_some_and(|c| !c.is_whitespace()) {
        let cursor_word_end = movement::move_next_word_end(text, cursor_fwd, 1);
        //  single grapheme words need a special case
        if cursor_word_end.anchor == cursor {
            cursor_fwd = cursor_word_end;
        }
        let cursor_word_start = movement::move_prev_word_start(text, cursor_rev, 1);
        if cursor_word_start.anchor == next_grapheme_boundary(text, cursor) {
            cursor_rev = cursor_word_start;
        }
    }
    'outer: loop {
        let mut changed = false;
        while cursor_fwd.head < end {
            cursor_fwd = movement::move_next_word_end(text, cursor_fwd, 1);
            // The cursor is on a word that is atleast two graphemes long and
            // madeup of word characters. The latter condition is needed because
            // move_next_word_end simply treats a sequence of characters from
            // the same char class as a word so `=<` would also count as a word.
            let add_label = text
                .slice(..cursor_fwd.head)
                .graphemes_rev()
                .take(2)
                .take_while(|g| g.chars().all(char_is_word))
                .count()
                == 2;
            if !add_label {
                continue;
            }
            changed = true;
            // skip any leading whitespace
            cursor_fwd.anchor += text
                .chars_at(cursor_fwd.anchor)
                .take_while(|&c| !char_is_word(c))
                .count();
            words.push(cursor_fwd);
            if words.len() == jump_label_limit {
                break 'outer;
            }
            break;
        }
        while cursor_rev.head > start {
            cursor_rev = movement::move_prev_word_start(text, cursor_rev, 1);
            // The cursor is on a word that is atleast two graphemes long and
            // madeup of word characters. The latter condition is needed because
            // move_prev_word_start simply treats a sequence of characters from
            // the same char class as a word so `=<` would also count as a word.
            let add_label = text
                .slice(cursor_rev.head..)
                .graphemes()
                .take(2)
                .take_while(|g| g.chars().all(char_is_word))
                .count()
                == 2;
            if !add_label {
                continue;
            }
            changed = true;
            cursor_rev.anchor -= text
                .chars_at(cursor_rev.anchor)
                .reversed()
                .take_while(|&c| !char_is_word(c))
                .count();
            words.push(cursor_rev);
            if words.len() == jump_label_limit {
                break 'outer;
            }
            break;
        }
        if !changed {
            break;
        }
    }
    jump_to_label(cx, words, behaviour)
}
