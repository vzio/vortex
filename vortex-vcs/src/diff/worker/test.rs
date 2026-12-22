use tokio::task::JoinHandle;
use vortex_core::Rope;

use crate::diff::{DiffHandle, Hunk};

impl DiffHandle {
    fn new_test(diff_base: &str, doc: &str) -> (DiffHandle, JoinHandle<()>) {
        DiffHandle::new_with_handle(Rope::from_str(diff_base), Rope::from_str(doc))
    }
    async fn into_diff(self, handle: JoinHandle<()>) -> Vec<Hunk> {
        let diff = self.diff;
        // dropping the channel terminates the task
        drop(self.channel);
        handle.await.unwrap();
        let diff = diff.read();
        Vec::clone(&diff.hunks)
    }
}

#[tokio::test]
async fn append_line() {
    let (differ, handle) = DiffHandle::new_test("foo\n", "foo\nbar\n");
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[Hunk {
            before: 1..1,
            after: 1..2
        }]
    )
}

#[tokio::test]
async fn prepend_line() {
    let (differ, handle) = DiffHandle::new_test("foo\n", "bar\nfoo\n");
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[Hunk {
            before: 0..0,
            after: 0..1
        }]
    )
}

#[tokio::test]
async fn modify() {
    let (differ, handle) = DiffHandle::new_test("foo\nbar\n", "foo bar\nbar\n");
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[Hunk {
            before: 0..1,
            after: 0..1
        }]
    )
}

#[tokio::test]
async fn delete_line() {
    let (differ, handle) = DiffHandle::new_test("foo\nfoo bar\nbar\n", "foo\nbar\n");
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[Hunk {
            before: 1..2,
            after: 1..1
        }]
    )
}

#[tokio::test]
async fn delete_line_and_modify() {
    let (differ, handle) = DiffHandle::new_test("foo\nbar\ntest\nfoo", "foo\ntest\nfoo bar");
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[
            Hunk {
                before: 1..2,
                after: 1..1
            },
            Hunk {
                before: 3..4,
                after: 2..3
            },
        ]
    )
}

#[tokio::test]
async fn add_use() {
    let (differ, handle) = DiffHandle::new_test(
        "use ropey::Rope;\nuse tokio::task::JoinHandle;\n",
        "use ropey::Rope;\nuse ropey::RopeSlice;\nuse tokio::task::JoinHandle;\n",
    );
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[Hunk {
            before: 1..1,
            after: 1..2
        },]
    )
}

#[tokio::test]
async fn update_document() {
    let (differ, handle) = DiffHandle::new_test("foo\nbar\ntest\nfoo", "foo\nbar\ntest\nfoo");
    differ.update_document(Rope::from_str("foo\ntest\nfoo bar"), false);
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[
            Hunk {
                before: 1..2,
                after: 1..1
            },
            Hunk {
                before: 3..4,
                after: 2..3
            },
        ]
    )
}

#[tokio::test]
async fn update_base() {
    let (differ, handle) = DiffHandle::new_test("foo\ntest\nfoo bar", "foo\ntest\nfoo bar");
    differ.update_diff_base(Rope::from_str("foo\nbar\ntest\nfoo"));
    let line_diffs = differ.into_diff(handle).await;
    assert_eq!(
        &line_diffs,
        &[
            Hunk {
                before: 1..2,
                after: 1..1
            },
            Hunk {
                before: 3..4,
                after: 2..3
            },
        ]
    )
}

/// `changed_lines` never uses a stale diff: before the worker has run, and for a text the worker
/// hasn't seen, it diffs right there.
#[tokio::test]
#[allow(clippy::single_range_in_vec_init)]
async fn changed_lines_are_of_the_text_given_never_a_stale_diff() {
    let (differ, handle) = DiffHandle::new_test("a\nb\nc\nd\n", "a\nb\nc\nd\n");
    // the worker hasn't diffed yet: an edit made since is still seen
    let edited = Rope::from_str("a\nB\nc\nd\ne\n");
    assert_eq!(differ.changed_lines(&edited), Some(vec![1..2, 4..5]));
    // a new base, not yet diffed by the worker, is the one used
    differ.update_diff_base(Rope::from_str("a\nB\nc\nd\n"));
    assert_eq!(differ.changed_lines(&edited), Some(vec![4..5]));
    // the unchanged text has no changed lines
    let same = Rope::from_str("a\nB\nc\nd\n");
    assert_eq!(differ.changed_lines(&same), Some(vec![]));
    differ.into_diff(handle).await;
}

/// A frame after a change waits until the gutter is up to date, and no longer: the diff of a small
/// file is over before anything else runs.
#[tokio::test]
async fn a_frame_waits_for_the_diff_only() {
    let (differ, _worker) = DiffHandle::new_test("foo\n", "foo\n");
    // no time limit: a frame that misses the end of the diff is never drawn
    assert!(differ.update_document(Rope::from_str("foo\nbar\n"), true));
    let (drawn, frame) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        vortex_event::start_frame();
        drawn.send(()).unwrap();
    });
    let limit = std::time::Duration::from_secs(20);
    let frame = tokio::time::timeout(limit, frame).await;
    frame.expect("the frame still waits").unwrap();
    assert_eq!(differ.load().len(), 1);
}
