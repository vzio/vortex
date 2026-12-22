//! Checklists that check themselves: a task list item with runnable blocks in it (its own or in
//! its sub-items, at any depth) is decided by its blocks' last whole runs, after a run of one of
//! them:
//!
//! - every one of its blocks has a result in this session and all exited 0: checked;
//! - one of them exited non-zero (or a signal ended it): unchecked;
//! - otherwise (one never ran, a run was stopped or couldn't start): left as it is.
//!
//! Runs of some lines of a block don't count; stale results do (they are the last facts). Items
//! without blocks are never touched. The change is an ordinary edit: one undo step per run's
//! outcome, saved only by `:w`; nothing when the boxes already say it.

use std::ops::Range;
use std::path::Path;

use vortex_core::{Rope, Transaction};
use vortex_view::{DocumentId, Editor};

use super::blocks::{self, Key, Runnable};
use super::store::{self, State};

/// What an item's blocks say of its box: `Some(checked)`, or `None` to leave it.
pub fn rule<'a>(blocks: impl IntoIterator<Item = Option<&'a State>>) -> Option<bool> {
    let mut all_passed = true;
    for whole in blocks {
        match whole {
            Some(state) if state.failed() => return Some(false),
            Some(state) if state.passed() => {}
            _ => all_passed = false,
        }
    }
    all_passed.then_some(true)
}

/// The boxes to change after a whole run of the block `key`: the box (its bytes) of each item
/// over the block whose rule says otherwise than it, with what it should say. `whole` is a
/// block's last whole run.
pub fn decide<'a>(
    runnable: &Runnable,
    key: &Key,
    whole: impl Fn(&Key) -> Option<&'a State>,
) -> Vec<(Range<usize>, bool)> {
    let Some(ran) = runnable.blocks.iter().position(|block| block.key == *key) else {
        return Vec::new();
    };
    runnable
        .tasks
        .iter()
        .filter(|task| task.blocks.contains(&ran))
        .filter_map(|task| {
            let wanted = rule(
                task.blocks
                    .iter()
                    .map(|&block| whole(&runnable.blocks[block].key)),
            )?;
            (wanted != task.checked).then(|| (task.marker.clone(), wanted))
        })
        .collect()
}

/// `text` with the boxes `changes` (byte ranges) set: a transaction, `None` when there is none.
pub fn transaction(text: &Rope, changes: &[(Range<usize>, bool)]) -> Option<Transaction> {
    if changes.is_empty() {
        return None;
    }
    let mut changes: Vec<_> = changes.to_vec();
    changes.sort_by_key(|(range, _)| range.start);
    let edits = changes.into_iter().map(|(range, checked)| {
        let from = text.byte_to_char(range.start);
        let to = text.byte_to_char(range.end);
        let mark = if checked { "[x]" } else { "[ ]" };
        (from, to, Some(mark.into()))
    });
    Some(Transaction::change(text, edits))
}

/// After a whole run of the block `key` of the document `doc`: its items' boxes as their blocks
/// say, one undo step.
pub fn apply(editor: &mut Editor, doc: DocumentId, key: &Key) {
    let Some(document) = editor.document(doc) else {
        return;
    };
    let Some(path) = document.path().map(Path::to_path_buf) else {
        return;
    };
    let text = document.text().clone();
    let runnable = blocks::read(&text.to_string());
    let changes = store::with(editor, |runs| {
        decide(&runnable, key, |key| {
            runs.result(&path, key)
                .and_then(|result| result.whole.as_ref())
        })
    });
    let Some(transaction) = transaction(&text, &changes) else {
        return;
    };
    let view = editor.get_synced_view_id(doc);
    let document = vortex_view::doc_mut!(editor, &doc);
    document.apply(&transaction, view);
    let view = vortex_view::view_mut!(editor, view);
    let document = vortex_view::doc_mut!(editor, &doc);
    document.append_changes_to_history(view);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use super::*;

    fn passed() -> State {
        State::Passed {
            took: Duration::ZERO,
            at: String::new(),
        }
    }

    fn failed() -> State {
        State::Failed {
            code: 1,
            took: Duration::ZERO,
            at: String::new(),
        }
    }

    const DOC: &str = "\
- [ ] One block
  ```sh
  a
  ```
- [x] Two blocks
  ```sh
  b
  ```
  ```sh
  c
  ```
- [ ] A parent
  - [ ] and its child
    ```sh
    d
    ```
  - [ ] a child without blocks
- [ ] No blocks
";

    fn boxes(text: &str, changes: &[(Range<usize>, bool)]) -> String {
        let rope = Rope::from(text);
        let mut rope2 = rope.clone();
        if let Some(t) = transaction(&rope, changes) {
            t.apply(&mut rope2);
        }
        rope2
            .to_string()
            .lines()
            .filter(|line| line.trim_start().starts_with("- ["))
            .map(|line| line.trim().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn after(results: &[(&str, State)], ran: &str) -> String {
        let runnable = blocks::read(DOC);
        let by: HashMap<String, State> = results
            .iter()
            .map(|(text, state)| (text.to_string(), state.clone()))
            .collect();
        let key = runnable
            .blocks
            .iter()
            .find(|block| block.key.text == ran)
            .unwrap()
            .key
            .clone();
        let changes = decide(&runnable, &key, |key| by.get(&key.text));
        boxes(DOC, &changes)
    }

    #[test]
    fn the_rule() {
        assert_eq!(rule([Some(&passed())]), Some(true));
        assert_eq!(rule([Some(&passed()), Some(&failed())]), Some(false));
        assert_eq!(rule([Some(&passed()), None]), None);
        assert_eq!(rule([Some(&passed()), Some(&State::Stopped)]), None);
        assert_eq!(rule([None, Some(&failed())]), Some(false));
        assert_eq!(rule([Some(&State::Error("x".into()))]), None);
    }

    #[test]
    fn a_pass_checks_and_a_failure_unchecks() {
        assert_eq!(
            after(&[("a", passed())], "a"),
            "- [x] One block\n- [x] Two blocks\n- [ ] A parent\n- [ ] and its child\n- [ ] a child without blocks\n- [ ] No blocks"
        );
        // the checked box with a failing block
        assert!(after(&[("b", failed())], "b").contains("- [ ] Two blocks"));
    }

    #[test]
    fn a_sibling_not_run_leaves_the_box() {
        // `c` never ran: `b` passing leaves the box as it is (checked here)
        assert!(after(&[("b", passed())], "b").contains("- [x] Two blocks"));
        let runnable = blocks::read(DOC);
        let key = runnable.blocks[1].key.clone();
        let by: HashMap<String, State> = [("b".to_string(), passed())].into();
        assert!(decide(&runnable, &key, |key| by.get(&key.text)).is_empty());
    }

    #[test]
    fn a_parent_goes_by_its_childrens_blocks() {
        let text = after(&[("d", passed())], "d");
        assert!(text.contains("- [x] A parent"), "{text}");
        assert!(text.contains("- [x] and its child"), "{text}");
        assert!(text.contains("- [ ] a child without blocks"), "{text}");
        assert!(text.contains("- [ ] No blocks"), "{text}");
    }

    #[test]
    fn nothing_when_the_boxes_say_it_already() {
        let runnable = blocks::read(DOC);
        let key = runnable.blocks[1].key.clone();
        let by: HashMap<String, State> =
            [("b".to_string(), passed()), ("c".to_string(), passed())].into();
        assert!(decide(&runnable, &key, |key| by.get(&key.text)).is_empty());
    }
}
