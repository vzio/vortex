//! Codex's Atlas had another name once. This keeps the old name out of the text users
//! read (the tutor and FORK.md). The `?` help and the minimap caption are checked in
//! `tests/test/codex_minimap.rs`.
use std::path::Path;

#[test]
fn the_atlas_keeps_its_name_in_the_docs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let old = concat!("constel", "lation");
    for file in ["runtime/tutor", "FORK.md"] {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let hits: Vec<_> = text
            .lines()
            .enumerate()
            .filter(|(_, line)| line.to_lowercase().contains(old))
            .map(|(number, line)| format!("{file}:{}: {line}", number + 1))
            .collect();
        assert!(hits.is_empty(), "say Atlas:\n{}", hits.join("\n"));
    }
}
