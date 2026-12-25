//! Searching in the hex view reads the file in the background: every key works meanwhile, and what
//! the view itself reads stays what is on screen.

use std::{os::unix::fs::FileExt, path::PathBuf};

use vortex_term::application::Application;

use super::hex_view::*;

/// A file of `size` bytes, nothing but zeros around `IEND` at each of `at`, and no room taken.
fn sparse(size: u64, at: &[u64]) -> (tempfile::TempDir, PathBuf) {
    let (dir, path) = file_with("huge.bin", &[]);
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(size).unwrap();
    for &at in at {
        file.write_all_at(b"IEND", at).unwrap();
    }
    (dir, path)
}

/// More than any search reads while a test runs.
const ENDLESS: u64 = 1 << 40;
/// Far more than a screen, far less than the files.
const A_FEW_SCREENS: u64 = 1024 * 1024;

fn searching(app: &Application) -> bool {
    hex_view(app).searching.is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_work_while_a_search_reads_and_esc_stops_it() {
    // one on screen, none after it
    let (_dir, path) = sparse(ENDLESS, &[64]);
    let mut session = Session::open(&path, 160).await;
    // what is on screen is found at once
    session.keys("/\"IEND\"<ret>").await;
    assert_eq!(offset(&session.app), 64);
    assert!(!searching(&session.app));

    session.keys("n").await;
    assert!(searching(&session.app), "{}", status(&session.app));
    session.keys("ggjl").await;
    assert_eq!(offset(&session.app), 33, "keys move the cursor meanwhile");
    session
        .wait_for("the count of what was read", |app| {
            statusline(app).contains("searched ")
        })
        .await;
    assert_eq!(status(&session.app), "", "nothing in the message area");

    session.keys("<esc>").await;
    assert!(is_hex(&session.app), "the first esc only stops the search");
    assert!(!searching(&session.app));
    assert!(!statusline(&session.app).contains("searched"));
    assert_eq!(offset(&session.app), 33);
    let read = hex(&session.app).bytes_read();
    assert!(read < A_FEW_SCREENS, "the main thread read {read} bytes");
    session.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_match_far_away_is_found_in_the_background() {
    let far = 40 << 20;
    let (_dir, path) = sparse(64 << 20, &[far, far + 100, far + 200]);
    let mut session = Session::open(&path, 100).await;
    session.keys("/\"IEND\"<ret>").await;
    session
        .wait_for("the match", |app| offset(app) == far)
        .await;
    assert!(!searching(&session.app));

    // asked for again before the first is there, and with a count
    session.keys("gg2nn").await;
    session
        .wait_for("the third match", |app| offset(app) == far + 200)
        .await;
    // back over the start, to the last
    session.keys("gg").await;
    session.app.editor.clear_status();
    session.keys("N").await;
    session
        .wait_for("the last match", |app| offset(app) == far + 200)
        .await;
    assert_eq!(status(&session.app), "Wrapped around document");

    session.keys("gg/\"nope\"<ret>").await;
    session
        .wait_for("the answer", |app| status(app).contains("not found"))
        .await;
    assert_eq!(offset(&session.app), 0);
    let read = hex(&session.app).bytes_read();
    assert!(read < A_FEW_SCREENS, "the main thread read {read} bytes");
    session.close().await;
}

/// Closing the view ends its search: nothing goes on reading.
#[tokio::test(flavor = "multi_thread")]
async fn closing_the_view_stops_the_search() {
    let (_dir, path) = sparse(ENDLESS, &[]);
    let mut session = Session::open(&path, 100).await;
    session.keys("/\"IEND\"<ret>").await;
    let progress = hex_view(&session.app)
        .searching
        .as_ref()
        .expect("it searches")
        .progress
        .clone();
    session.keys("ga").await;
    assert!(!is_hex(&session.app));
    assert!(progress.is_stopped());
    session.close().await;
}
