//! Where names are written in the code of a repository, by its text only.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use memchr::memmem::Finder;

use super::marks::is_word;

/// The largest file looked in: a longer one is data or generated.
const LARGEST: u64 = 2 * 1024 * 1024;
/// The most files that have a name: one that is in more is too common to say something.
pub const FILES: usize = 150;

/// Those of `files` in which one of `names` is written, whole, in the order of `files`;
/// empty when there are too many. `text` is what the editor has of a file that isn't written yet.
pub fn files_with(
    files: &[PathBuf],
    names: &[String],
    text: impl Fn(&Path) -> Option<String> + Sync,
    stop: &AtomicBool,
) -> Vec<PathBuf> {
    let names: Vec<(&str, Finder)> = names
        .iter()
        .filter(|name| !name.is_empty())
        .map(|name| (name.as_str(), Finder::new(name.as_str())))
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    let has = |text: &[u8]| {
        names.iter().any(|(name, finder)| {
            finder.find_iter(text).any(|at| {
                let word = |byte: Option<&u8>| {
                    byte.is_some_and(|&byte| !byte.is_ascii() || is_word(byte as char))
                };
                let before = at.checked_sub(1).and_then(|at| text.get(at));
                !word(before) && !word(text.get(at + name.len()))
            })
        })
    };
    let (next, found) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let threads = std::thread::available_parallelism().map_or(1, |threads| threads.get().min(4));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(at) else {
                        break;
                    };
                    let with = match text(path) {
                        Some(text) => has(text.as_bytes()),
                        None => {
                            let small = path.metadata().is_ok_and(|data| data.len() <= LARGEST);
                            small && std::fs::read(path).is_ok_and(|text| has(&text))
                        }
                    };
                    if with {
                        found.lock().expect("no thread panics").push(at);
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().expect("no thread panics");
    found.sort_unstable();
    if found.len() > FILES {
        return Vec::new();
    }
    found.into_iter().map(|at| files[at].clone()).collect()
}
