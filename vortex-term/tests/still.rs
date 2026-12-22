//! What `vx` costs where nothing happens, asked of the real program in a pseudo terminal: a
//! screen that shows a text file and nobody touches wakes nothing and draws nothing. Counts, not
//! times, so that a busy machine doesn't change them.
#![cfg(all(target_os = "linux", not(feature = "integration")))]

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

/// How long something may take on a slow machine before the test gives up.
const LIMIT: Duration = Duration::from_secs(60);

/// `vx` in a pseudo terminal.
struct Vx {
    child: Box<dyn Child + Send + Sync>,
    output: Arc<Mutex<Vec<u8>>>,
    _terminal: Box<dyn MasterPty + Send>,
    _home: tempfile::TempDir,
}

impl Vx {
    /// Starts it in `dir`, with a configuration and a home of nobody.
    fn start(dir: &Path, args: &[&str]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let size = PtySize {
            rows: 40,
            cols: 120,
            ..Default::default()
        };
        let pty = native_pty_system().openpty(size).unwrap();
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_vx"));
        command.args(args);
        command.cwd(dir);
        command.env("TERM", "xterm-256color");
        command.env("HOME", home.path());
        for variable in [
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ] {
            command.env(variable, home.path().join(variable));
        }
        let child = pty.slave.spawn_command(command).unwrap();
        drop(pty.slave);

        let output = Arc::new(Mutex::new(Vec::new()));
        let mut reader = pty.master.try_clone_reader().unwrap();
        let mut writer = pty.master.take_writer().unwrap();
        let shown = output.clone();
        thread::spawn(move || {
            let mut buffer = [0; 1 << 16];
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                // it asks the terminal what it is, and waits for the answer
                if buffer[..read].windows(3).any(|bytes| bytes == b"\x1b[c") {
                    writer.write_all(b"\x1b[?62;22c").unwrap();
                }
                shown.lock().unwrap().extend_from_slice(&buffer[..read]);
            }
        });
        Self {
            child,
            output,
            _terminal: pty.master,
            _home: home,
        }
    }

    fn written(&self) -> usize {
        self.output.lock().unwrap().len()
    }

    /// Waits until `text`, one word drawn in one go, is on the screen.
    fn wait_for(&self, text: &str) {
        let start = Instant::now();
        let shown = || {
            let output = self.output.lock().unwrap();
            output
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        };
        while !shown() {
            assert!(start.elapsed() < LIMIT, "{text} was never drawn");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// The times its threads went to sleep, one per wake-up, with the threads' names.
    fn wakeups(&self) -> Vec<(String, u64)> {
        let tasks = format!("/proc/{}/task", self.child.process_id().unwrap());
        let mut wakeups = Vec::new();
        for task in fs::read_dir(tasks).unwrap() {
            // (a thread may end in between)
            let Ok(status) = fs::read_to_string(task.unwrap().path().join("status")) else {
                continue;
            };
            let field = |name: &str| {
                let line = status.lines().find_map(|line| line.strip_prefix(name));
                line.unwrap().trim().to_string()
            };
            let count = field("voluntary_ctxt_switches:").parse().unwrap();
            wakeups.push((format!("{} {}", field("Name:"), field("Pid:")), count));
        }
        wakeups.sort();
        wakeups
    }

    /// The threads that went to sleep since `before`. One that ended is not among them: the
    /// runtime lets its spare threads go after some seconds.
    fn woken_since(&self, before: &[(String, u64)]) -> Vec<(String, u64)> {
        let mut now = self.wakeups();
        now.retain(|thread| !before.contains(thread));
        now
    }

    /// Waits until a second goes by without a wake-up: what the start began is over.
    fn wait_until_still(&self) {
        let start = Instant::now();
        loop {
            let before = self.wakeups();
            thread::sleep(Duration::from_secs(1));
            let woken = self.woken_since(&before);
            if woken.is_empty() {
                return;
            }
            assert!(start.elapsed() < LIMIT, "it never rests: {woken:?}");
        }
    }
}

impl Drop for Vx {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_still_screen_wakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("still.txt"), "nothing\nhappens\nhere\n").unwrap();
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
