//! Codex's Atlas had another name once. This keeps the old name out of the text users
//! read (the tutor and `docs/`). The `?` help and the minimap caption are checked in
//! `tests/test/codex_minimap.rs`.
mod sources;

#[test]
fn the_atlas_keeps_its_name_in_the_docs() {
    let old = concat!("constel", "lation");
    let Some(mut texts) = sources::tracked("docs/*.md") else {
        return;
    };
    texts.extend(sources::tracked("runtime/tutor").unwrap());
    assert!(texts.len() > 1, "the tutor and the pages of docs/");
    let hits: Vec<_> = (texts.iter())
        .flat_map(|(file, text)| {
            (text.lines().enumerate())
                .filter(|(_, line)| line.to_lowercase().contains(old))
                .map(move |(number, line)| format!("{file}:{}: {line}", number + 1))
        })
        .collect();
    assert!(hits.is_empty(), "say Atlas:\n{}", hits.join("\n"));
}
