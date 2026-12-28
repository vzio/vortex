//! Tests of the model.

use std::path::Path;

use super::*;

fn span(start: u32, end: u32) -> Span {
    Span {
        start: (start, 0),
        end: (end, 0),
    }
}

fn member(name: &str, start: u32, end: u32) -> Symbol {
    Symbol {
        name: name.to_string(),
        what: SymbolKind::Function,
        container: false,
        callable: true,
        span: span(start, end),
        name_at: (start, 3),
        ..Symbol::default()
    }
}

fn model() -> Model {
    let mut model = Model::new(PathBuf::from("/repo"));
    model.add_file(Path::new("/repo/src/a.rs"), Some("rust".into()), true, 100);
    model.add_file(Path::new("src/b.rs"), Some("rust".into()), true, 50);
    model.add_file(Path::new("README.md"), Some("markdown".into()), false, 80);
    model
}

fn symbols(model: &mut Model, path: &str, symbols: Vec<Symbol>) {
    let id = model.file(Path::new(path)).unwrap();
    let generation = model.ask(id, Request::Symbols);
    model.apply(Update::Symbols {
        file: PathBuf::from(path),
        generation,
        symbols,
        took: Duration::ZERO,
    });
}

fn calls(model: &mut Model, from: &str, at: u32, to: &str, to_at: u32, count: u32) -> Changed {
    let id = model.file(Path::new(from)).unwrap();
    let generation = model.state(id).unwrap().generation;
    model.apply(Update::Edges {
        file: PathBuf::from(from),
        generation,
        request: Request::Calls,
        kind: EdgeKind::Calls,
        source: Source::CallHierarchy,
        found: vec![Found {
            from: Some((at, 4)),
            to: Target::File {
                path: PathBuf::from(to),
                at: Some((to_at, 4)),
            },
            count,
            lines: Vec::new(),
            incomplete: None,
        }],
        took: Duration::ZERO,
    })
}

#[test]
fn a_function_known_by_its_name_alone_has_no_length() {
    let mut model = model();
    let mut named = member("run", 4, 4);
    named.name_at = (4, 0);
    named.span = Span {
        start: (4, 0),
        end: (4, 3),
    };
    symbols(&mut model, "src/b.rs", vec![named, member("go", 9, 9)]);
    let lines = |at| {
        let file = model.file(Path::new("src/b.rs")).unwrap();
        model.node(model.symbol_at(file, at).unwrap()).lines
    };
    assert_eq!((lines((4, 0)), lines((9, 0))), (0, 1));
}

#[test]
fn prose_has_no_lines_of_code() {
    let model = model();
    assert_eq!(
        model
            .node(model.file(Path::new("README.md")).unwrap())
            .lines,
        0
    );
    assert_eq!(
        model.node(model.file(Path::new("src/a.rs")).unwrap()).lines,
        100
    );
}

#[test]
fn calls_bind_to_the_symbols_at_their_positions_and_add_up() {
    let mut model = model();
    symbols(
        &mut model,
        "src/a.rs",
        vec![member("run", 1, 10), member("stop", 12, 20)],
    );
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
    calls(&mut model, "src/a.rs", 4, "src/b.rs", 1, 1);
    let edges: Vec<&Edge> = model.edges().collect();
    assert_eq!(edges.len(), 1);
    assert_eq!(model.node(edges[0].from).name, "run");
    assert_eq!(model.node(edges[0].to).name, "go");
    assert_eq!(edges[0].count, 3);
    assert_eq!(edges[0].to_symbol.as_deref(), Some("go"));
}

#[test]
fn calls_into_a_file_without_symbols_bind_to_the_symbol_once_they_arrive() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 1);
    calls(&mut model, "src/a.rs", 4, "src/b.rs", 8, 1);
    let b = model.file(Path::new("src/b.rs")).unwrap();
    assert!(model.edges().all(|edge| edge.to == b));
    symbols(
        &mut model,
        "src/b.rs",
        vec![member("go", 0, 5), member("stop", 6, 12)],
    );
    let mut targets: Vec<(&str, Option<&str>)> = model
        .edges()
        .map(|edge| (model.node(edge.to).name.as_str(), edge.to_symbol.as_deref()))
        .collect();
    targets.sort();
    assert_eq!(targets, [("go", Some("go")), ("stop", Some("stop"))]);
    assert!(model.edges().all(|edge| edge.to_at.is_none()));
}

#[test]
fn an_edit_drops_what_leaves_the_file_and_rebinds_what_enters_it() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
    calls(&mut model, "src/b.rs", 1, "src/a.rs", 2, 1);
    let b = model.file(Path::new("src/b.rs")).unwrap();
    let old_generation = model.state(b).unwrap().generation;

    model.invalidate(Path::new("src/b.rs"), Why::Edited { lines: 52 });
    // b's own call is gone; a's call into b points at the file, its symbol remembered
    let edges: Vec<&Edge> = model.edges().collect();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].to, b);
    assert_eq!(model.node(b).lines, 52);
    assert_eq!(model.state(b).unwrap().symbols, Load::NotAsked);

    // an answer about the old text changes nothing
    let late = model.apply(Update::Symbols {
        file: PathBuf::from("src/b.rs"),
        generation: old_generation,
        symbols: vec![member("stale", 0, 9)],
        took: Duration::ZERO,
    });
    assert_eq!(late, Changed::Nothing);

    // the symbols come back (moved): the call into `go` binds again
    symbols(
        &mut model,
        "src/b.rs",
        vec![member("helper", 0, 2), member("go", 4, 9)],
    );
    let edge = model.edges().next().unwrap();
    assert_eq!(model.node(edge.to).name, "go");
}

#[test]
fn symbols_told_again_have_their_calls_asked_again() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 1);
    let round = model.round();
    let a = model.file(Path::new("src/a.rs")).unwrap();
    // its server is ready, and names the same function
    model.forget_symbols(a);
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    assert_eq!(model.edges().count(), 0);
    assert!(model.round() > round, "what was asked may be asked again");
    assert_eq!(model.state(a).unwrap().imports, Load::NotAsked);
    // the first time, nothing is dropped
    let round = model.round();
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    assert_eq!(model.round(), round);
}

#[test]
fn a_deleted_file_takes_its_edges() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    calls(&mut model, "src/a.rs", 3, "src/b.rs", 2, 2);
    model.invalidate(Path::new("src/b.rs"), Why::Deleted);
    assert_eq!(model.edges().count(), 0);
    assert!(model.file(Path::new("src/b.rs")).is_none());
    let (graph, _) = model.graph();
    assert!(graph.find("src/b.rs").is_none());
    assert!(graph.find("src/a.rs > run").is_some());
}

#[test]
fn the_graph_carries_details_and_incompleteness() {
    let mut model = model();
    let mut run = member("run", 1, 10);
    run.detail = Some("fn run()".into());
    symbols(&mut model, "src/a.rs", vec![run]);
    let id = model.file(Path::new("src/a.rs")).unwrap();
    let generation = model.state(id).unwrap().generation;
    let imports = || Update::Edges {
        file: PathBuf::from("src/a.rs"),
        generation,
        request: Request::Imports,
        kind: EdgeKind::Imports,
        source: Source::Definition,
        found: vec![Found {
            from: None,
            to: Target::Dependency {
                name: "serde".into(),
                part: None,
            },
            count: 2,
            lines: vec![0],
            incomplete: Some(Incomplete::Unresolved { sites: 1 }),
        }],
        took: Duration::ZERO,
    };
    // the edge's dependency is a new node: the layout must place it
    assert_eq!(model.apply(imports()), Changed::Nodes);
    assert_eq!(model.apply(imports()), Changed::Edges);
    let (graph, _) = model.graph();
    let run = graph.find("src/a.rs > run").unwrap();
    assert_eq!(graph.node(run).detail.as_deref(), Some("fn run()"));
    assert_eq!(graph.edges().len(), 1);
    assert_eq!(graph.edges()[0].count, 4);
    // an unresolved site marks the file that has it, not the edges it does have
    assert!(!graph.edges()[0].incomplete);
    assert!(graph.node(graph.find("src/a.rs").unwrap()).incomplete);
    // an edit clears it, with the file's edges
    model.invalidate(Path::new("src/a.rs"), Why::Edited { lines: 90 });
    let (graph, _) = model.graph();
    assert!(!graph.node(graph.find("src/a.rs").unwrap()).incomplete);
}

#[test]
fn calls_apply_once_and_unresolved_sites_mark_without_an_edge() {
    let mut model = model();
    symbols(
        &mut model,
        "src/a.rs",
        vec![member("twice", 1, 4), member("helper", 6, 6)],
    );
    let id = model.file(Path::new("src/a.rs")).unwrap();
    let generation = model.state(id).unwrap().generation;
    let twice = model.symbol_at(id, (1, 3)).unwrap();
    let calls = || Update::Calls {
        file: PathBuf::from("src/a.rs"),
        generation,
        function: (1, 3),
        found: vec![Found::unresolved(
            Some((1, 3)),
            PathBuf::from("src/a.rs"),
            2,
        )],
        took: Duration::ZERO,
    };
    assert_eq!(model.apply(calls()), Changed::Edges);
    assert!(model.calls_known(twice));
    assert_eq!(
        model.node(twice).incomplete,
        Some(Incomplete::Unresolved { sites: 2 })
    );
    assert_eq!(model.edges().count(), 0);
    // asked twice (two plans racing), applied once
    assert_eq!(model.apply(calls()), Changed::Nothing);
}

fn callers(model: &mut Model, file: &str, function: (u32, u32), from: Vec<Caller>) -> Changed {
    let id = model.file(Path::new(file)).unwrap();
    let generation = model.state(id).unwrap().generation;
    model.apply(Update::Callers {
        file: PathBuf::from(file),
        generation,
        function,
        callers: from,
        more: false,
        error: None,
        took: Duration::ZERO,
    })
}

#[test]
fn the_map_knows_what_nobody_answered() {
    let mut model = model();
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    let unasked = |model: &Model, path: &str| {
        let (graph, _) = model.graph();
        graph.node(graph.find(path).unwrap()).unasked
    };
    assert!(unasked(&model, "src/b.rs > go").callers);
    assert!(unasked(&model, "src/b.rs > go").callees);
    // a file of its language isn't resolved: it may import this one
    assert!(unasked(&model, "src/b.rs").importers);
    // no caller is an answer, and the map is made again for it
    assert_eq!(
        callers(&mut model, "src/b.rs", (0, 3), Vec::new()),
        Changed::Edges
    );
    assert!(!unasked(&model, "src/b.rs > go").callers);
    assert!(unasked(&model, "src/b.rs > go").callees);
}

#[test]
fn callers_wait_for_their_files_symbols_and_bind_to_their_functions() {
    let mut model = model();
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    let b = model.file(Path::new("src/b.rs")).unwrap();
    let go = model.symbol_at(b, (0, 3)).unwrap();
    let caller = Caller {
        path: PathBuf::from("/repo/src/a.rs"),
        at: (1, 3),
        sites: vec![(4, 8), (6, 8)],
    };
    // outside the repository: no place of it
    let outside = Caller {
        path: PathBuf::from("/elsewhere/lib.rs"),
        at: (0, 0),
        sites: vec![(3, 0)],
    };
    assert_eq!(
        callers(&mut model, "src/b.rs", (0, 3), vec![caller, outside]),
        Changed::Nothing
    );
    // answered, but a.rs's symbols aren't known yet: waiting for them
    assert!(model.callers_answered(go));
    assert!(!model.callers_known(go));
    assert_eq!(
        model.callers_waiting(),
        vec![model.file(Path::new("src/a.rs")).unwrap()]
    );
    symbols(&mut model, "src/a.rs", vec![member("run", 1, 10)]);
    assert!(model.callers_known(go));
    let edges: Vec<&Edge> = model.edges().collect();
    assert_eq!(edges.len(), 1);
    assert_eq!(
        (model.node(edges[0].from).name.as_str(), edges[0].to),
        ("run", go)
    );
    assert_eq!(edges[0].count, 2);
    // outgoing calls found the same sites: the count stays
    let a = model.file(Path::new("src/a.rs")).unwrap();
    let generation = model.state(a).unwrap().generation;
    model.apply(Update::Calls {
        file: PathBuf::from("src/a.rs"),
        generation,
        function: (1, 3),
        found: vec![Found {
            from: Some((1, 3)),
            to: Target::File {
                path: PathBuf::from("src/b.rs"),
                at: Some((0, 3)),
            },
            count: 2,
            lines: vec![4, 6],
            incomplete: None,
        }],
        took: Duration::ZERO,
    });
    assert_eq!(
        model.edges().map(|edge| edge.count).collect::<Vec<_>>(),
        [2]
    );
    let run = model.symbol_at(a, (1, 3)).unwrap();
    // also from the beginning of its line, before where it begins
    assert_eq!(model.symbol_on(a, (1, 0)), Some(run));
    assert_eq!(model.sites_of(run, go, EdgeKind::Calls), [4, 6]);
    assert_eq!(model.sites_of(a, go, EdgeKind::Calls), [4, 6]);
    assert!(model.is_called(go) && !model.is_called(run));
    // any change asks every function's callers again
    model.invalidate(Path::new("README.md"), Why::Changed { lines: 0 });
    assert!(!model.callers_known(go) && !model.callers_answered(go));
}

#[test]
fn calls_with_only_a_name_are_told_apart_from_the_callers() {
    let mut model = model();
    let functions = vec![member("run", 1, 5), member("stop", 6, 9)];
    symbols(&mut model, "src/a.rs", functions);
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    let b = model.file(Path::new("src/b.rs")).unwrap();
    let go = model.symbol_at(b, (0, 3)).unwrap();
    callers(&mut model, "src/b.rs", (0, 3), Vec::new());
    assert!(!model.is_called(go));
    let generation = model.state(b).unwrap().generation;
    let path = PathBuf::from("/repo/src/a.rs");
    // one that the server led here when it was asked for that place: a caller like the others
    model.apply(Update::Callers {
        file: PathBuf::from("src/b.rs"),
        generation,
        function: (0, 3),
        callers: vec![Caller {
            path: path.clone(),
            at: (2, 8),
            sites: vec![(2, 8)],
        }],
        more: true,
        error: None,
        took: Duration::ZERO,
    });
    assert!(model.is_called(go));
    // and one that it says nothing of
    model.ask_related(go, Relation::Named);
    model.apply(Update::Related {
        file: PathBuf::from("src/b.rs"),
        generation,
        symbol: (0, 3),
        relation: Relation::Named,
        places: vec![Place { path, at: (7, 8) }],
        outside: Vec::new(),
        first: true,
        done: true,
        error: None,
    });
    let a = model.file(Path::new("src/a.rs")).unwrap();
    let stop = model.symbol_at(a, (7, 8)).unwrap();
    assert_eq!(model.places_in(go, Relation::Named, stop), [7]);
    assert!(model.sites_of(stop, go, EdgeKind::Calls).is_empty());
    let (graph, _) = model.graph();
    let edges = graph.edges().iter();
    let named = edges.filter(|edge| edge.kind == vortex_codex_layout::EdgeKind::Named);
    assert_eq!(named.count(), 1);
}

#[test]
fn a_failed_answer_of_callers_is_remembered_until_a_change() {
    let mut model = model();
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    let b = model.file(Path::new("src/b.rs")).unwrap();
    let go = model.symbol_at(b, (0, 3)).unwrap();
    let generation = model.state(b).unwrap().generation;
    model.apply(Update::Callers {
        file: PathBuf::from("src/b.rs"),
        generation,
        function: (0, 3),
        callers: Vec::new(),
        more: false,
        error: Some("timeout".into()),
        took: Duration::ZERO,
    });
    assert!(model.callers_failed(go) && model.callers_answered(go));
    assert!(!model.callers_known(go));
    model.invalidate(Path::new("src/a.rs"), Why::Edited { lines: 3 });
    assert!(!model.callers_failed(go));
}

#[test]
fn what_was_answered_too_early_is_forgotten_for_those_files_only() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("start", 0, 5)]);
    symbols(&mut model, "src/b.rs", vec![member("go", 0, 5)]);
    calls(&mut model, "src/a.rs", 0, "src/b.rs", 0, 1);
    let file = |path: &str| model.file(Path::new(path)).unwrap();
    let (a, b) = (file("src/a.rs"), file("src/b.rs"));
    let start = model.symbols(a)[0];
    let generation = model.state(a).unwrap().generation;
    model.forget_answers(&[a].into());
    assert_eq!(model.edges().count(), 0);
    // its symbols stay to be looked at, and are asked again; what is on its way is not taken
    assert_eq!(model.symbols(a), [start]);
    assert_eq!(model.state(a).unwrap().symbols, Load::NotAsked);
    assert_ne!(model.state(a).unwrap().generation, generation);
    assert!(matches!(
        model.state(b).unwrap().symbols,
        Load::Ready { .. }
    ));
}

#[test]
fn the_graph_counts_fields_and_puts_impl_blocks_under_their_type() {
    let mut model = model();
    let field = |name: &str, line: u32| Symbol {
        callable: false,
        ..member(name, line, line)
    };
    let container = |name: &str, start: u32, end: u32, children: Vec<Symbol>| Symbol {
        container: true,
        callable: false,
        children,
        ..member(name, start, end)
    };
    symbols(
        &mut model,
        "src/a.rs",
        vec![
            container("Shape", 1, 3, vec![field("x", 2), field("y", 3)]),
            container("Circle", 4, 5, vec![field("r", 5)]),
            container("impl Shape", 6, 9, vec![member("area", 7, 9)]),
            container(
                "impl From<Shape> for Circle",
                10,
                12,
                vec![member("from", 11, 12)],
            ),
        ],
    );
    let (graph, ids) = model.graph();
    let shape = graph.find("src/a.rs > Shape").unwrap();
    assert_eq!(graph.node(shape).detail.as_deref(), Some("2 fields"));
    assert!(graph.find("src/a.rs > Shape > area").is_some());
    assert!(graph.find("src/a.rs > Circle > from").is_some());
    assert!(graph.find("src/a.rs > Shape > x").is_none());
    assert!(graph.find("src/a.rs > impl Shape").is_none());
    // an edge to a field or an impl block goes to the type
    let file = model.file(Path::new("src/a.rs")).unwrap();
    let x = model.symbol_at(file, (2, 3)).unwrap();
    assert_eq!(ids[&x], shape);
}

#[test]
fn a_symbol_keeps_what_it_is_when_it_becomes_a_type_for_its_members() {
    let mut model = model();
    let with = |what: SymbolKind, symbol: Symbol| Symbol { what, ..symbol };
    let module = Symbol {
        container: true,
        callable: false,
        children: vec![member("one", 2, 3), member("two", 4, 5)],
        ..member("cycles", 1, 6)
    };
    let constant = Symbol {
        callable: false,
        detail: Some("usize".into()),
        ..member("MAX", 7, 7)
    };
    symbols(
        &mut model,
        "src/a.rs",
        vec![
            with(SymbolKind::Module, module),
            with(SymbolKind::Constant, constant),
        ],
    );
    let (graph, _) = model.graph();
    let cycles = graph.find("src/a.rs > cycles").unwrap();
    assert_eq!(graph.node(cycles).kind, vortex_codex_layout::Kind::Type);
    assert_eq!(graph.node(cycles).what, SymbolKind::Module);
    let max = graph.find("src/a.rs > MAX").unwrap();
    assert_eq!(graph.node(max).what, SymbolKind::Constant);
    assert_eq!(graph.node(max).detail.as_deref(), Some("usize"));
}

fn related(
    model: &mut Model,
    file: &str,
    symbol: (u32, u32),
    relation: Relation,
    places: Vec<(&str, (u32, u32))>,
    first: bool,
    done: bool,
) -> Changed {
    let id = model.file(Path::new(file)).unwrap();
    let generation = model.state(id).unwrap().generation;
    model.apply(Update::Related {
        file: PathBuf::from(file),
        generation,
        symbol,
        relation,
        places: places
            .into_iter()
            .map(|(path, at)| Place {
                path: PathBuf::from(path),
                at,
            })
            .collect(),
        outside: Vec::new(),
        first,
        done,
        error: None,
    })
}

#[test]
fn references_stream_in_bind_to_their_symbols_and_go_with_a_change() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("run", 0, 9)]);
    symbols(
        &mut model,
        "src/b.rs",
        vec![member("main", 0, 9), member("help", 10, 19)],
    );
    let (a, b) = (
        model.file(Path::new("src/a.rs")).unwrap(),
        model.file(Path::new("src/b.rs")).unwrap(),
    );
    let run = model.symbol_at(a, (0, 3)).unwrap();
    let main = model.symbol_at(b, (0, 3)).unwrap();
    model.ask_related(run, Relation::References);
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::Loading { count: 0 }
    );
    // two batches, then the end
    let first = vec![("/repo/src/b.rs", (4, 8)), ("/repo/src/b.rs", (2, 8))];
    related(
        &mut model,
        "src/a.rs",
        (0, 3),
        Relation::References,
        first,
        true,
        false,
    );
    let second = vec![("/repo/src/b.rs", (12, 1)), ("/repo/README.md", (1, 0))];
    related(
        &mut model,
        "src/a.rs",
        (0, 3),
        Relation::References,
        second,
        false,
        false,
    );
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::Loading { count: 4 }
    );
    related(
        &mut model,
        "src/a.rs",
        (0, 3),
        Relation::References,
        vec![],
        false,
        true,
    );
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::Ready
    );
    // the first reference inside main, to open the editor there
    assert_eq!(model.reference_in(run, main).unwrap().at, (2, 8));
    // in the graph: an edge from each symbol (or file) holding references, at its first line
    let (graph, ids) = model.graph();
    let edges: Vec<(String, u32, Option<u32>)> = graph
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::References && edge.to == ids[&run])
        .map(|edge| (graph.path(edge.from), edge.count, edge.line))
        .collect();
    assert_eq!(edges.len(), 3, "{edges:?}");
    assert!(
        edges.contains(&("src/b.rs > main".to_string(), 2, Some(2))),
        "{edges:?}"
    );
    assert!(
        edges.contains(&("README.md".to_string(), 1, Some(1))),
        "{edges:?}"
    );
    // a dropped answer is asked again; the next answer's first batch starts afresh
    model.drop_related(run, Relation::References);
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::Ready
    );
    model.invalidate(Path::new("src/b.rs"), Why::Edited { lines: 3 });
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::NotAsked
    );
    model.ask_related(run, Relation::References);
    let again = vec![("/repo/src/b.rs", (12, 1))];
    related(
        &mut model,
        "src/a.rs",
        (0, 3),
        Relation::References,
        again,
        false,
        false,
    );
    model.drop_related(run, Relation::References);
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::NotAsked
    );
    let fresh = vec![("/repo/src/b.rs", (12, 1))];
    related(
        &mut model,
        "src/a.rs",
        (0, 3),
        Relation::References,
        fresh,
        true,
        true,
    );
    assert_eq!(
        model.related_state(run, Relation::References),
        RelatedState::Ready
    );
}

#[test]
fn coupled_files_become_edges_with_their_commits() {
    let mut model = model();
    let mut counter = crate::coupling::Counter::default();
    for _ in 0..4 {
        counter.add(&[PathBuf::from("src/a.rs"), PathBuf::from("src/b.rs")]);
    }
    counter.add(&[PathBuf::from("src/a.rs"), PathBuf::from("gone.rs")]);
    model.set_coupling(&counter.coupling(), Path::new("/repo"));
    model.set_history(History::Done {
        walked: 5,
        head: "abc".into(),
        cut: false,
    });
    let (graph, ids) = model.graph();
    let a = ids[&model.file(Path::new("src/a.rs")).unwrap()];
    let b = ids[&model.file(Path::new("src/b.rs")).unwrap()];
    let coupled: Vec<(NodeId, u32)> = Vec::new();
    let _ = coupled;
    let edge = graph
        .edges()
        .iter()
        .find(|edge| edge.kind == EdgeKind::ChangesWith && edge.from == a)
        .unwrap();
    assert_eq!((edge.to, edge.count), (b, 4));
    assert_eq!(graph.node(a).commits, 5);
    // a file not in the model is left out
    assert_eq!(
        graph
            .edges()
            .iter()
            .filter(|edge| edge.kind == EdgeKind::ChangesWith)
            .count(),
        2
    );
}

#[test]
fn the_history_says_how_often_files_change_and_when_they_last_did() {
    let mut model = model();
    let mut recent = crate::recent::Recent::default();
    let day = 24 * 60 * 60;
    let year = 365 * day;
    recent.add(&[PathBuf::from("src/a.rs")], year, year, 2);
    recent.add(&[PathBuf::from("src/a.rs")], year - day, year, 2);
    model.set_recent(&recent, Path::new("/repo"));
    let done = |cut| History::Done {
        walked: 2,
        head: "abc".into(),
        cut,
    };
    model.set_history(done(false));
    let node = |model: &Model, path: &str| {
        let (graph, ids) = model.graph();
        graph
            .node(ids[&model.find(Path::new(path)).unwrap()])
            .clone()
    };
    assert_eq!(node(&model, "src/a.rs").recent, 2);
    assert_eq!(node(&model, "src").recent, 2);
    assert!(node(&model, "src/a.rs").age.ends_with(" years ago"));
    // a file without a commit says nothing, or how far the walk went when there is more
    assert_eq!(node(&model, "src/b.rs").age, "");
    model.set_history(done(true));
    assert_eq!(node(&model, "src/b.rs").age, "not in the last 2 commits");
}

#[test]
fn a_definition_outside_the_repository_is_a_used_part_of_its_package() {
    let mut model = model();
    let field = Symbol {
        callable: false,
        ..member("config", 0, 1)
    };
    symbols(&mut model, "src/a.rs", vec![field]);
    let a = model.file(Path::new("src/a.rs")).unwrap();
    let config = model.symbol_at(a, (0, 3)).unwrap();
    let generation = model.state(a).unwrap().generation;
    model.apply(Update::Related {
        file: PathBuf::from("src/a.rs"),
        generation,
        symbol: (0, 3),
        relation: Relation::TypeDefinition,
        places: Vec::new(),
        outside: vec![Target::Dependency {
            name: "serde".into(),
            part: Some(Part {
                name: "Value".into(),
                file: "src/value.rs".into(),
                path: PathBuf::from("/cargo/serde/src/value.rs"),
                at: (10, 4),
                site: None,
            }),
        }],
        first: true,
        done: true,
        error: None,
    });
    assert_eq!(model.packages(), ["serde"]);
    let serde = model.package("serde").unwrap();
    let (graph, ids) = model.graph();
    let part = graph.find(" > serde > Value");
    let edge = graph
        .edges()
        .iter()
        .find(|edge| edge.kind == EdgeKind::TypeDefinition)
        .unwrap();
    assert_eq!(edge.from, ids[&config]);
    assert_eq!(Some(edge.to), part, "{}", graph.path(edge.to));
    assert_eq!(graph.node(edge.to).parent, Some(ids[&serde]));
    // its docs are asked at its definition, there being no site in the repository
    let part = model.node(serde).children[0];
    let place = model.part_place(part).unwrap();
    assert!(place.site.is_none());
    assert_eq!(place.definition.at, (10, 4));
}

#[test]
fn a_package_that_lists_only_what_is_imported_of_it_is_told() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("config", 0, 1)]);
    let a = model.file(Path::new("src/a.rs")).unwrap();
    model.apply(Update::Related {
        file: PathBuf::from("src/a.rs"),
        generation: model.state(a).unwrap().generation,
        symbol: (0, 3),
        relation: Relation::TypeDefinition,
        places: Vec::new(),
        outside: vec![Target::Dependency {
            name: "lru".into(),
            part: Some(Part {
                name: "simple".into(),
                file: "simple/lru.go".into(),
                path: PathBuf::from("/go/lru/simple/lru.go"),
                at: (1, 8),
                site: None,
            }),
        }],
        first: true,
        done: true,
        error: None,
    });
    let lru = model.package("lru").unwrap();
    assert!(model.ask_offers(lru).is_some());
    assert!(!model.offers_only_imported(lru), "nothing yet");
    let simple = model.node(lru).children[0];
    let answer = |parts: &[Option<NodeId>]| Offers {
        holder: lru,
        offers: parts
            .iter()
            .enumerate()
            .map(|(at, part)| Offer {
                name: format!("part{at}"),
                what: SymbolKind::Module,
                part: *part,
                ..Offer::default()
            })
            .collect(),
        state: Offering::Ready,
    };
    model.set_offers(answer(&[Some(simple)]));
    assert!(model.offers_only_imported(lru));
    model.set_offers(answer(&[Some(simple), None]));
    assert!(!model.offers_only_imported(lru));
}

#[test]
fn a_package_asked_again_keeps_what_it_has_until_the_answer_is_better() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("config", 0, 1)]);
    let a = model.file(Path::new("src/a.rs")).unwrap();
    model.apply(Update::Related {
        file: PathBuf::from("src/a.rs"),
        generation: model.state(a).unwrap().generation,
        symbol: (0, 3),
        relation: Relation::TypeDefinition,
        places: Vec::new(),
        outside: vec![Target::Dependency {
            name: "serde".into(),
            part: Some(Part {
                name: "Value".into(),
                file: "src/value.rs".into(),
                path: PathBuf::from("/cargo/serde/src/value.rs"),
                at: (10, 4),
                site: None,
            }),
        }],
        first: true,
        done: true,
        error: None,
    });
    let serde = model.package("serde").unwrap();
    let asked = model.ask_offers(serde).unwrap();
    assert_eq!(asked.folder, Path::new("/cargo/serde"));
    // once only
    assert_eq!(model.ask_offers(serde), None);
    let answer = |doc: Option<&str>, state| Offers {
        holder: serde,
        offers: vec![Offer {
            name: "Map".into(),
            what: SymbolKind::Struct,
            doc: doc.map(String::from),
            ..Offer::default()
        }],
        state,
    };
    let nodes = model.graph().0.nodes().count();
    let docs = |model: &Model| {
        let (mut graph, mut ids) = model.graph();
        assert_eq!(graph.nodes().count(), nodes, "no part of the graph's own");
        model.offers_to_graph(&mut graph, &mut ids);
        let offers = &graph.node(ids[&serde]).offers;
        let docs = offers.iter().map(|&id| graph.node(id).offered.as_ref());
        docs.map(|offered| offered.and_then(|offered| offered.doc.clone()))
            .collect::<Vec<_>>()
    };
    model.set_offers(answer(Some("A map."), Offering::Ready));
    assert_eq!(docs(&model), [Some("A map.".to_string())]);
    model.set_offers(answer(None, Offering::Loading));
    assert_eq!(docs(&model), [Some("A map.".to_string())]);
    model.set_offers(Offers {
        offers: Vec::new(),
        ..answer(None, Offering::Failed("no answer".into()))
    });
    assert_eq!(docs(&model), [Some("A map.".to_string())]);
    assert_eq!(model.offering(serde), &Offering::Ready);
}

#[test]
fn a_package_is_found_by_the_name_that_the_code_gives_it() {
    let mut model = model();
    symbols(&mut model, "src/a.rs", vec![member("config", 0, 1)]);
    let a = model.file(Path::new("src/a.rs")).unwrap();
    let names = ["lru/v2@v2.0.7", "some-diff-0.2.0", "two@1.0.0", "two@2.0.0"];
    let package = |name: &str| Target::Dependency {
        name: name.into(),
        part: None,
    };
    model.apply(Update::Related {
        file: PathBuf::from("src/a.rs"),
        generation: model.state(a).unwrap().generation,
        symbol: (0, 3),
        relation: Relation::TypeDefinition,
        places: Vec::new(),
        outside: names.into_iter().map(package).collect(),
        first: true,
        done: true,
        error: None,
    });
    let found = |name: &str| Some(model.node(model.package(name)?).name.clone());
    for name in ["lru/v2@v2.0.7", "lru/v2", "lru", "host.org/some/lru/v2"] {
        assert_eq!(found(name).as_deref(), Some("lru/v2@v2.0.7"), "{name}");
    }
    assert_eq!(found("some-diff").as_deref(), Some("some-diff-0.2.0"));
    assert_eq!(found("two@1.0.0").as_deref(), Some("two@1.0.0"));
    // either: not a guess
    assert_eq!(found("two"), None);
    assert_eq!(found("lr"), None);
    assert_eq!(found("glru/v2"), None);
}

#[test]
fn the_longest_files_are_read_last() {
    let mut model = Model::new("/r".into());
    let files = [("a.h", 90_000), ("b.c", 100), ("c.c", 9_000)];
    for (path, lines) in files {
        model.add_file(Path::new(path), Some("c".to_string()), true, lines);
    }
    let order: Vec<PathBuf> = ["b.c", "c.c", "a.h"]
        .map(|path| Path::new("/r").join(path))
        .into();
    assert_eq!(model.uncounted(), order);
}
