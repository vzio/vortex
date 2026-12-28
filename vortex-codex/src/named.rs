//! Calls by their name alone: where a repository's syntax trees see `.get_http_session(` written,
//! whatever a language server says of it. A server leaves out the calls that it can't resolve and
//! doesn't say so: comparing its answer with the names tells when there may be more.
//!
//! The name alone says little: what a comparison finds is asked of the server place by place
//! (the caller does), and what stays without an answer is shown as what it is, a name.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use vortex_core::syntax::Loader;
use vortex_core::{Rope, Syntax};
use vortex_lsp::OffsetEncoding;

/// The largest file read for it: a longer one is data or generated.
const LARGEST: u64 = 2 * 1024 * 1024;

/// Whether the file at `path` has `name` in it (its bytes, read once).
fn mentions(path: &Path, name: &[u8]) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > LARGEST {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    memchr::memmem::find(&bytes, name).map(|_| bytes)
}

/// Where in a text something called `name` is called: the positions of the name, by its tags query.
pub fn calls_in(
    loader: &Loader,
    path: &Path,
    text: &Rope,
    name: &str,
    encoding: OffsetEncoding,
) -> Vec<(u32, u32)> {
    let language = loader.language_for_filename(path);
    let Some(language) = language.filter(|&language| loader.tag_query(language).is_some()) else {
        return Vec::new();
    };
    let Ok(syntax) = Syntax::new(text.slice(..), language, loader) else {
        return Vec::new();
    };
    let sites = crate::syntax::sites_in(loader, &syntax, text, encoding);
    let named = sites.calls.iter().filter(|site| site.text == name);
    let mut found: Vec<(u32, u32)> = named.map(|site| site.at).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Every call of something called `name` in `files`, by their names alone: the file and where the
/// name is. `open` gives the text of a file that the editor has open. Ends early, with what it has,
/// once `stop` is set.
pub fn calls(
    loader: &Loader,
    files: &[PathBuf],
    open: &(dyn Fn(&Path) -> Option<Rope> + Sync),
    name: &str,
    encoding: OffsetEncoding,
    stop: &AtomicBool,
) -> Vec<(PathBuf, (u32, u32))> {
    if name.is_empty() {
        return Vec::new();
    }
    let look = |path: &PathBuf| -> Vec<(PathBuf, (u32, u32))> {
        let text = match open(path) {
            Some(text) => text,
            None => match mentions(path, name.as_bytes()) {
                Some(bytes) => Rope::from(String::from_utf8_lossy(&bytes).as_ref()),
                None => return Vec::new(),
            },
        };
        let found = calls_in(loader, path, &text, name, encoding);
        found.into_iter().map(|at| (path.clone(), at)).collect()
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
    let part = files.len().div_ceil(threads).max(1);
    let mut found: Vec<_> = std::thread::scope(|scope| {
        let parts: Vec<_> = files
            .chunks(part)
            .map(|files| {
                scope.spawn(move || {
                    let files = files.iter();
                    files
                        .take_while(|_| !stop.load(Ordering::Relaxed))
                        .flat_map(look)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().unwrap_or_default())
            .collect()
    });
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_found_by_their_name_whatever_they_are_of() {
        let loader = Loader::new(
            vortex_loader::config::default_lang_config()
                .try_into()
                .unwrap(),
        );
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let files = [
            write(
                "a.rs",
                "fn a(c: C) {\n    c.get_http(1);\n    // c.get_http(2)\n    get_http_too();\n}\n",
            ),
            write(
                "b.rs",
                "fn get_http() {}\nstatic A: &str = \"get_http()\";\n",
            ),
            write("c.go", "package c\n\nfunc f() { x.y.get_http() }\n"),
            write("open.rs", "nothing on the disk\n"),
        ];
        let open = |path: &Path| {
            path.ends_with("open.rs")
                .then(|| Rope::from("fn b() { get_http() }\n"))
        };
        let find = |stop: bool| {
            let stop = AtomicBool::new(stop);
            let found = calls(
                &loader,
                &files,
                &open,
                "get_http",
                OffsetEncoding::Utf8,
                &stop,
            );
            let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
            let found = found.into_iter().map(|(path, at)| (name(path), at));
            found.collect::<Vec<_>>()
        };
        assert_eq!(
            find(false),
            [
                ("a.rs".to_string(), (1, 6)),
                ("c.go".to_string(), (2, 15)),
                ("open.rs".to_string(), (0, 9))
            ]
        );
        assert_eq!(find(true), []);
    }
}
