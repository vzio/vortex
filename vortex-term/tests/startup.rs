//! What starting `vx` on a file costs, asked of the real program in a pseudo terminal: it reads
//! that file and nothing of a feature nobody used yet, and starts no thread and no program for one.
//! Counts, not times, so that a busy machine doesn't change them.
#![cfg(all(target_os = "linux", not(feature = "integration")))]

mod vx;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
};

use notify::{event::AccessKind, EventKind, RecursiveMode, Watcher};
use vx::Vx;

/// The files opened under some directories since it was made.
struct Opened {
    events: mpsc::Receiver<notify::Result<notify::Event>>,
    _watcher: notify::RecommendedWatcher,
}

impl Opened {
    fn under(directories: &[&Path]) -> Self {
        let (sender, events) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(sender).unwrap();
        for directory in directories {
            watcher.watch(directory, RecursiveMode::Recursive).unwrap();
        }
        Self {
            events,
            _watcher: watcher,
        }
    }

    fn files(&self) -> BTreeSet<PathBuf> {
        self.events
            .try_iter()
            .map(Result::unwrap)
            .filter(|event| matches!(event.kind, EventKind::Access(AccessKind::Open(_))))
            .flat_map(|event| event.paths)
            .filter(|path| path.is_file())
            // its own log, in a directory it makes, which the watcher sees only when it is quick
            .filter(|path| !path.ends_with("vortex.log"))
            .collect()
    }
}

#[test]
fn starting_on_a_file_reads_that_file_and_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    // what the features keep in a repository, all of it theirs to read when they are used
    for (path, text) in [
        ("still.txt", "nothing\nhappens\nhere\n"),
        ("README.md", "# Read me\n\n[a link](still.txt)\n"),
        (
            ".vortex/folios/tour.md",
            "# A tour\n\n[code](../../still.txt)\n",
        ),
    ] {
        let path = work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::create_dir_all(dir.path().join("home")).unwrap();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../runtime");
    let opened = Opened::under(&[&work, &dir.path().join("home"), &runtime]);

    let vx = Vx::start(dir.path(), &["still.txt"]);
    vx.wait_for("happens");
    // (the one that reads the terminal)
    assert_eq!(vx.helpers(), ["vx"], "threads or programs of a feature");
    vx.wait_until_still();

    assert_eq!(vx.helpers(), ["vx"], "threads or programs of a feature");
    assert_eq!(
        opened.files(),
        BTreeSet::from([work.join("still.txt")]),
        "a file nobody asked for was read"
    );
}
