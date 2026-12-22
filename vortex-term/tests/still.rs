//! What `vx` costs where nothing happens, asked of the real program in a pseudo terminal: a
//! screen that shows a text file and nobody touches wakes nothing and draws nothing. Counts, not
//! times, so that a busy machine doesn't change them.
#![cfg(all(target_os = "linux", not(feature = "integration")))]

mod vx;

use std::{fs, thread, time::Duration};

use vx::Vx;

#[test]
fn a_still_screen_wakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("still.txt"), "nothing\nhappens\nhere\n").unwrap();
    let vx = Vx::start(dir.path(), &["still.txt"]);
    vx.wait_for("happens");
    vx.wait_until_still();

    let (wakeups, written) = (vx.wakeups(), vx.written());
    thread::sleep(Duration::from_secs(5));
    assert_eq!(
        vx.woken_since(&wakeups),
        [],
        "something wakes on a still screen"
    );
    assert_eq!(vx.written(), written, "something draws on a still screen");
}
