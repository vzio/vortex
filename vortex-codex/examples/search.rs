//! Looks for words in a repository, as Codex's `s` does, and says where they were found and how
//! long it took: `cargo run --release -p vortex-codex --example search -- REPOSITORY WORDS...`.
//! Without words, a line of the standard input is a search.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use vortex_codex::model::NodeKind;
use vortex_codex::rules::Rules;
use vortex_codex::scan;
use vortex_codex::search::{self, Edited, File, Files, Hits, Query};
use vortex_core::syntax::Loader;

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("a repository");
    let root = std::fs::canonicalize(root).expect("a folder");
    let words: Vec<String> = args.collect();
    let config = vortex_loader::config::default_lang_config();
    let loader = Loader::new(config.try_into().unwrap());
    let started = Instant::now();
    let files = files(&root, &loader);
    eprintln!("{} files read in {:?}", files.len(), started.elapsed());
    if !words.is_empty() {
        return find(&files, &words.join(" "));
    }
    for line in std::io::stdin().lock().lines() {
        find(&files, &line.unwrap());
    }
}

fn files(root: &Path, loader: &Loader) -> Files {
    let mut model = scan::scan(root, loader);
    // (most of the editor's own list)
    let tests = [
        "tests/",
        "test/",
        "__tests__/",
        "testdata/",
        "tests.rs",
        "*_test.*",
        "*_tests.rs",
    ];
    let more = ["test_*.py", "conftest.py", "*.test.*", "*.spec.*"];
    let tests: Vec<String> = tests
        .iter()
        .chain(&more)
        .map(|one| one.to_string())
        .collect();
    model.set_rules(&Arc::new(Rules::new(&[&tests])));
    let code: Vec<_> = model
        .files()
        .filter(|&id| matches!(model.node(id).kind, NodeKind::File { code: true, .. }))
        .map(|id| root.join(model.path(id)))
        .collect();
    let names = Mutex::new(HashMap::new());
    scan::count_sites(&code, loader, 4, &|counted| {
        let mut names = names.lock().unwrap();
        for (path, counts) in counted {
            names.insert(path, (counts.names, counts.generated));
        }
    });
    let mut names = names.into_inner().unwrap();
    let file = |id| {
        let path = model.path(id);
        let (names, generated) = names.remove(&root.join(&path)).unwrap_or_default();
        File {
            path: path.to_string_lossy().replace('\\', "/").into(),
            names: search::in_order(names),
            code: matches!(model.node(id).kind, NodeKind::File { code: true, .. }),
            aside: generated || model.stands_aside(id),
        }
    };
    let files = model.files().map(file).collect();
    Files::new(root.to_path_buf(), files)
}

fn find(files: &Files, words: &str) {
    let started = Instant::now();
    let found = Mutex::new((Hits::default(), None));
    let tell = |hits| {
        let mut found = found.lock().unwrap();
        found.1.get_or_insert(started.elapsed());
        found.0.add(hits);
    };
    let stop = AtomicBool::new(false);
    search::search(files, &Edited::default(), Query::new(words), &stop, &tell);
    let took = started.elapsed();
    let (hits, first) = found.into_inner().unwrap();
    println!(
        "> {words}\t{:?}\t{:?}\t{}",
        first.unwrap_or_default(),
        took,
        hits.len()
    );
    for hit in hits.iter().take(20) {
        let name = files.name(hit).map_or("", |name| &name.name);
        println!(
            "{}:{}\t{name}\t{:?}",
            files.path(hit),
            hit.line + 1,
            hit.how
        );
    }
}
