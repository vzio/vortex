//! Every diagram of the corpus, drawn: `corpus/<kind>/<name>.mmd` is drawn as
//! `drawings/<kind>/<name>.txt`, a hundred cells wide. The diagrams of [`NARROW`] are drawn
//! again as plain characters, sixty cells wide.
//!
//! `UPDATE_SNAPSHOTS=1` writes the files anew. Look at each one that changed.

use std::fs;
use std::path::{Path, PathBuf};

use vortex_mermaid::{draw, Charset, Options};

const NARROW: &[&str] = &[
    "class/mermaid-relation-types.mmd",
    "er/mermaid-car-driver-keys.mmd",
    "flowchart/k8s-dra-admin-access-decision.mmd",
    "flowchart/mermaid-styles-all-node-shapes.mmd",
    "flowchart/otel-collector-pipeline.mmd",
    "gantt/mermaid-sections-and-states.mmd",
    "gitgraph/sk-sdk-version-branching.mmd",
    "journey/mermaid-working-day.mmd",
    "mindmap/mermaid-color-by-depth.mmd",
    "pie/mermaid-pets.mmd",
    "requirement/mermaid-grid-layout.mmd",
    "sequence/backstage-alice-john-arrows.mmd",
    "sequence/mermaid-all-arrow-types.mmd",
    "sequence/mermaid-boxes-alt-par-loop.mmd",
    "state/mermaid-composite-nested.mmd",
    "state/mermaid-forks-in-composite.mmd",
    "timeline/mermaid-england-history.mmd",
];

fn files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path, extension));
        } else if path.extension().is_some_and(|one| one == extension) {
            found.push(path);
        }
    }
    found.sort();
    found
}

fn drawn(source: &str, width: usize, charset: Charset) -> String {
    let text = match draw(source, &Options { width, charset }) {
        Ok(drawing) => drawing.to_text(),
        Err(error) => error.to_string(),
    };
    let rows: Vec<&str> = text.lines().map(str::trim_end).collect();
    rows.join("\n") + "\n"
}

#[test]
fn the_corpus_is_drawn_as_it_was() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let (corpus, drawings) = (tests.join("corpus"), tests.join("drawings"));
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let mut expected = Vec::new();
    let mut wrong = Vec::new();
    let mut check = |path: PathBuf, text: String| {
        let before = fs::read_to_string(&path).unwrap_or_default();
        if before != text {
            if update {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, &text).unwrap();
            } else {
                wrong.push(format!("{}:\n{before}is now\n{text}", path.display()));
            }
        }
        expected.push(path);
    };
    let sources = files(&corpus, "mmd");
    assert!(sources.len() >= 150);
    for source in &sources {
        let name = source.strip_prefix(&corpus).unwrap().with_extension("txt");
        let text = fs::read_to_string(source).unwrap();
        check(drawings.join(name), drawn(&text, 100, Charset::Boxes));
    }
    for name in NARROW {
        let text = fs::read_to_string(corpus.join(name)).unwrap();
        let path = drawings.join("narrow").join(name).with_extension("txt");
        check(path, drawn(&text, 60, Charset::Ascii));
    }
    for path in files(&drawings, "txt") {
        if !expected.contains(&path) {
            if update {
                fs::remove_file(&path).unwrap();
            } else {
                wrong.push(format!("{} is of no diagram", path.display()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}\n\n{} drawings changed: look at each, then UPDATE_SNAPSHOTS=1",
        wrong.join("\n"),
        wrong.len()
    );
}
