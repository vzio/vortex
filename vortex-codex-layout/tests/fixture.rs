//! The fixture graph of Vortex (`tests/fixtures/vortex.graph`) carries what the harness exports.

use vortex_codex_layout::{map::cards, Facts, Graph};

fn fixture() -> Graph {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vortex.graph"
    ))
    .unwrap();
    Graph::parse(&text).unwrap()
}

#[test]
fn data_and_prose_files_show_their_real_size() {
    let graph = fixture();
    let facts = Facts::new(&graph);
    let fork = graph.find("FORK.md").unwrap();
    assert_eq!(graph.node(fork).lines, 0, "prose counts no lines of code");
    assert!(graph.node(fork).bytes > 100_000);
    let line = cards::block_line(&graph, &facts, fork);
    assert!(
        line.starts_with("FORK.md - ") && line.ends_with(" KB"),
        "{line}"
    );
    let toml = graph.find("Cargo.toml").unwrap();
    assert!(cards::block_line(&graph, &facts, toml).ends_with(" KB"));
}
