//! The CPU time of a debugged thread, read from the OS.
//!
//! Linux gives the time of one thread in nanoseconds (`/proc/<pid>/task/<tid>/schedstat`), macOS
//! only of the whole process (`proc_pidinfo`). The time of a process is a thread's only when it
//! has no other: else, and elsewhere, there is no reading.

use std::time::Duration;

/// CPU time (user + system) of thread `thread` of process `pid`: by its id, when the adapter
/// uses the ones of the OS, else of the process's only thread.
pub fn thread_time(pid: u32, thread: Option<u64>) -> Option<Duration> {
    imp::thread_time(pid, thread)
}

/// The time on the CPU, the first field of a `schedstat` line, in nanoseconds.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_schedstat(stat: &str) -> Option<Duration> {
    let nanos = stat.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

#[cfg(target_os = "linux")]
mod imp {
    use super::parse_schedstat;
    use std::time::Duration;

    pub fn thread_time(pid: u32, thread: Option<u64>) -> Option<Duration> {
        let read = |thread: &str| {
            let path = format!("/proc/{pid}/task/{thread}/schedstat");
            parse_schedstat(&std::fs::read_to_string(path).ok()?)
        };
        if let Some(time) = thread.and_then(|thread| read(&thread.to_string())) {
            return Some(time);
        }
        let mut threads = std::fs::read_dir(format!("/proc/{pid}/task")).ok()?;
        let only = threads.next()?.ok()?;
        if threads.next().is_some() {
            return None;
        }
        read(only.file_name().to_str()?)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::{ffi::c_void, mem, time::Duration};

    pub fn thread_time(pid: u32, _thread: Option<u64>) -> Option<Duration> {
        // SAFETY: `info` is plain data that proc_pidinfo fills, at most `size` bytes of it.
        let mut info: libc::proc_taskinfo = unsafe { mem::zeroed() };
        let size = mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
        let written = unsafe {
            libc::proc_pidinfo(
                pid as libc::c_int,
                libc::PROC_PIDTASKINFO,
                0,
                &mut info as *mut libc::proc_taskinfo as *mut c_void,
                size,
            )
        };
        if written != size || info.pti_threadnum != 1 {
            return None;
        }
        let nanos = info.pti_total_user.checked_add(info.pti_total_system)?;
        Some(Duration::from_nanos(nanos))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod imp {
    use std::time::Duration;

    pub fn thread_time(_pid: u32, _thread: Option<u64>) -> Option<Duration> {
        None
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_time_on_the_cpu_comes_first() {
        let time = parse_schedstat("1128835 6334 2\n");
        assert_eq!(time, Some(Duration::from_nanos(1_128_835)));
        assert_eq!(parse_schedstat(""), None);
        assert_eq!(parse_schedstat("garbage"), None);
    }

    #[test]
    fn a_thread_that_is_not_known_among_several_has_no_time() {
        // the test runs on a thread of its own: the process has two at least
        let pid = std::process::id();
        assert!(thread_time(pid, Some(u32::MAX as u64)).is_none());
        assert!(thread_time(pid, None).is_none());
        assert!(thread_time(u32::MAX, None).is_none());
    }

    #[test]
    fn the_only_thread_of_a_process_is_the_process() {
        let mut child = std::process::Command::new("sleep")
            .arg("10")
            .spawn()
            .unwrap();
        // an id of the adapter's own
        let time = thread_time(child.id(), Some(u32::MAX as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(time.is_some());
    }

    #[test]
    fn the_time_grows_while_a_thread_works() {
        let tid = unsafe { libc::syscall(libc::SYS_gettid) } as u64;
        let pid = std::process::id();
        let before = thread_time(pid, Some(tid)).unwrap();
        let start = std::time::Instant::now();
        let mut x = 0u64;
        while start.elapsed() < Duration::from_millis(100) {
            x = std::hint::black_box(x.wrapping_add(1));
        }
        let after = thread_time(pid, Some(tid)).unwrap();
        assert!(after > before, "{before:?} -> {after:?}");
    }
}
