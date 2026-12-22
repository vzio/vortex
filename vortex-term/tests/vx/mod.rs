//! `vx`, the real program, in a pseudo terminal: for tests of what it costs, which count what it
//! does from outside (its threads, its wake-ups, what it writes, the files it opens).
// (each of the tests uses a part)
#![allow(dead_code)]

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
pub const LIMIT: Duration = Duration::from_secs(60);

/// `vx` in a pseudo terminal.
pub struct Vx {
    child: Box<dyn Child + Send + Sync>,
    output: Arc<Mutex<Vec<u8>>>,
    _terminal: Box<dyn MasterPty + Send>,
}

impl Vx {
    /// Starts it in `dir/work`, with an empty configuration and home, `dir/home`.
    pub fn start(dir: &Path, args: &[&str]) -> Self {
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let size = PtySize {
            rows: 40,
            cols: 120,
            ..Default::default()
        };
        let pty = native_pty_system().openpty(size).unwrap();
        let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_vx"));
        command.args(args);
        command.cwd(dir.join("work"));
        command.env("TERM", "xterm-256color");
        command.env("HOME", &home);
        for variable in [
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ] {
            command.env(variable, home.join(variable));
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
        }
    }

    pub fn written(&self) -> usize {
        self.output.lock().unwrap().len()
    }

    /// Waits until `text`, one word drawn in one go, is on the screen.
    pub fn wait_for(&self, text: &str) {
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
    pub fn wakeups(&self) -> Vec<(String, u64)> {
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

    /// The names of its threads that aren't the runtime's, and the programs it runs.
    pub fn helpers(&self) -> Vec<String> {
        let pid = self.child.process_id().unwrap().to_string();
        let mut helpers = Vec::new();
        for task in fs::read_dir(format!("/proc/{pid}/task")).unwrap() {
            let task = task.unwrap();
            let read = |name: &str| fs::read_to_string(task.path().join(name)).unwrap_or_default();
            let name = read("comm").trim().to_string();
            if *task.file_name() != *pid && !name.starts_with("tokio-") {
                helpers.push(name);
            }
            helpers.extend(read("children").split_whitespace().map(|child| {
                fs::read_to_string(format!("/proc/{child}/comm")).unwrap_or_default()
            }));
        }
        helpers
    }

    /// The threads that went to sleep since `before`. One that ended is not among them: the
    /// runtime lets its spare threads go after some seconds.
    pub fn woken_since(&self, before: &[(String, u64)]) -> Vec<(String, u64)> {
        let mut now = self.wakeups();
        now.retain(|thread| !before.contains(thread));
        now
    }

    /// Waits until a second goes by without a wake-up: what the start began is over.
    pub fn wait_until_still(&self) {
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
