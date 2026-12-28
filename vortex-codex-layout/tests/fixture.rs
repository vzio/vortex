//! The fixture graph of Vortex (`tests/fixtures/vortex.graph`) carries what the harness exports.

use vortex_codex_layout::index::compact_line;
use vortex_codex_layout::Graph;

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
    let fork = graph.find("FORK.md").unwrap();
    assert_eq!(graph.node(fork).lines, 0, "prose counts no lines of code");
    assert!(graph.node(fork).bytes > 100_000);
    let line = compact_line(&graph, fork);
    assert!(line.ends_with(" KB"), "{line}");
    let toml = graph.find("Cargo.toml").unwrap();
    assert!(compact_line(&graph, toml).ends_with(" KB"));
}
