//! The instructions a debugged thread ran, from the kernel's performance counters.
//!
//! On Linux `perf_event_open` counts what the CPU retires for one thread, here in user mode only:
//! the count stands still while the thread is stopped, so what the debugger does isn't in it. One
//! counter is open at a time, on the thread playback follows, from its first step until another
//! thread is followed or the session ends. It takes hardware counters (a virtual machine often has
//! none) and a kernel that lets users read them (`perf_event_paranoid` of 2 or less). Without
//! them, and elsewhere, there is no reading.

use vortex_view::{debug::timing::Count, Editor};

/// The counter of the thread playback follows; `None` in it when it couldn't be opened, so that it
/// is tried once per thread.
struct Counter {
    pid: u32,
    thread: u64,
    open: Option<imp::Instructions>,
}

/// The instructions thread `thread` of process `pid` ran so far, since its counter was opened.
pub fn read(editor: &mut Editor, pid: u32, thread: u64) -> Option<Count> {
    let known = editor
        .extensions
        .get::<Counter>()
        .is_some_and(|counter| (counter.pid, counter.thread) == (pid, thread));
    if !known {
        editor.extensions.insert(Counter {
            pid,
            thread,
            open: imp::Instructions::open(pid, thread),
        });
    }
    let counter = editor.extensions.get::<Counter>()?;
    counter.open.as_ref()?.read()
}

/// Closes the counter.
pub fn close(editor: &mut Editor) {
    editor.extensions.remove::<Counter>();
}

#[cfg(target_os = "linux")]
mod imp {
    use std::{
        fs::File,
        io::Read,
        os::fd::{FromRawFd, RawFd},
    };

    use vortex_view::debug::timing::Count;

    /// `struct perf_event_attr` in its first published size (`PERF_ATTR_SIZE_VER0`), which every
    /// kernel takes: the fields after it would be zero.
    #[repr(C)]
    #[derive(Default)]
    struct Attributes {
        kind: u32,
        size: u32,
        config: u64,
        sample_period: u64,
        sample_type: u64,
        read_format: u64,
        flags: u64,
        wakeup_events: u32,
        breakpoint_type: u32,
        config1: u64,
    }

    const HARDWARE: u32 = 0;
    const INSTRUCTIONS: u64 = 1;
    /// Each reading says how long the counter was wanted, and how long it counted.
    const TOTAL_TIMES: u64 = 1 | 1 << 1;
    const EXCLUDE_KERNEL: u64 = 1 << 5;
    const EXCLUDE_HYPERVISOR: u64 = 1 << 6;
    const CLOSE_ON_EXEC: libc::c_ulong = 1 << 3;

    pub struct Instructions(File);

    impl Instructions {
        pub fn open(pid: u32, thread: u64) -> Option<Self> {
            // the adapter's id may be one of its own, that another process has
            if !std::path::Path::new(&format!("/proc/{pid}/task/{thread}")).exists() {
                return None;
            }
            let attributes = Attributes {
                kind: HARDWARE,
                size: std::mem::size_of::<Attributes>() as u32,
                config: INSTRUCTIONS,
                read_format: TOTAL_TIMES,
                flags: EXCLUDE_KERNEL | EXCLUDE_HYPERVISOR,
                ..Attributes::default()
            };
            // SAFETY: the kernel reads `size` bytes of the attributes and returns a new file
            // descriptor, or -1.
            let fd = unsafe {
                libc::syscall(
                    libc::SYS_perf_event_open,
                    &attributes as *const Attributes,
                    thread as libc::pid_t,
                    -1 as libc::c_int,
                    -1 as libc::c_int,
                    CLOSE_ON_EXEC,
                )
            };
            if fd < 0 {
                log::info!(
                    "no instruction counter for thread {thread}: {}",
                    std::io::Error::last_os_error()
                );
                return None;
            }
            // SAFETY: the descriptor was just opened, and nothing else has it.
            Some(Self(unsafe { File::from_raw_fd(fd as RawFd) }))
        }

        pub fn read(&self) -> Option<Count> {
            let mut bytes = [0; 24];
            (&self.0).read_exact(&mut bytes).ok()?;
            let field = |index: usize| {
                let field = &bytes[index * 8..][..8];
                u64::from_ne_bytes(field.try_into().expect("8 bytes"))
            };
            Some(Count {
                value: field(0),
                enabled: field(1),
                running: field(2),
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_attributes_have_their_first_published_size() {
            assert_eq!(std::mem::size_of::<Attributes>(), 64);
        }

        #[test]
        fn a_thread_that_does_not_exist_has_no_counter() {
            assert!(Instructions::open(std::process::id(), u32::MAX as u64).is_none());
        }

        /// Where the machine has counters: elsewhere there is nothing to count with.
        #[test]
        fn instructions_are_counted() {
            // SAFETY: gettid has no preconditions.
            let thread = unsafe { libc::syscall(libc::SYS_gettid) } as u64;
            let Some(counter) = Instructions::open(std::process::id(), thread) else {
                return;
            };
            let before = counter.read().unwrap();
            for i in 0..100_000 {
                std::hint::black_box(i);
            }
            let ran = counter.read().unwrap().since(&before);
            assert!(ran.is_none_or(|ran| ran > 100_000), "{ran:?}");
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use vortex_view::debug::timing::Count;

    pub struct Instructions;

    impl Instructions {
        pub fn open(_pid: u32, _thread: u64) -> Option<Self> {
            None
        }

        pub fn read(&self) -> Option<Count> {
            None
        }
    }
}
