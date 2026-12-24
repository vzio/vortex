//! Following a variable, going to it from the code, and overwriting the program's data, against
//! the scripted fake adapter and the scripted fake language server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tempfile::TempDir;
use vortex_core::syntax::config::DebugAdapterConfig;
use vortex_term::{application::Application, config::Config, debug};
use vortex_view::{
    current_ref,
    debug::{Section, Status},
    graphics::Modifier,
};

use super::{
    fake_adapter::{FakeAdapter, Frame, Scope, Script, Stop, Var},
    harness::Harness,
};
use crate::test::{
    fake_lsp::{self, fake_languages_toml, highlight, Log},
    helpers::{test_config, test_syntax_loader, AppBuilder},
};

const SOURCE: &str = "\
fn count(n: i32) {
    let mut total = 0;
    total += n;
    {
        let total = 7;
        show(total);
    }
    show(total);
    done(order.items.len());
}

fn other() {
    let total = 1;
}
";

struct Env {
    h: Harness,
    fake: FakeAdapter,
    dir: PathBuf,
    _tmp: TempDir,
}

/// What the server says about `total`: the outer one, declared on line 2, and the inner one,
/// declared on line 5. `kinds`: it tells reads from writes.
fn server(kinds: bool) -> fake_lsp::Script {
    let kind = |kind| kinds.then_some(kind);
    let outer = json!([
        highlight(1, 12, 17, kind(3)),
        highlight(2, 4, 9, kind(3)),
        highlight(7, 9, 14, kind(2)),
    ]);
    let inner = json!([highlight(4, 12, 17, kind(3)), highlight(5, 13, 18, kind(2))]);
    let last = json!([highlight(12, 8, 13, kind(3))]);
    let mut script = fake_lsp::Script::new().capabilities(json!({
        "documentHighlightProvider": true,
        "definitionProvider": true,
    }));
    let places = [
        (1, 1, &outer),
        (2, 1, &outer),
        (7, 1, &outer),
        (4, 4, &inner),
        (5, 4, &inner),
        (12, 12, &last),
    ];
    for (line, declared, places) in places {
        let column = match declared {
            1 | 4 => 12,
            _ => 8,
        };
        script = script
            .document_highlight(json!({ "line": line }), places.clone())
            .definition(json!({ "line": line }), at(declared, column));
    }
    script
}

/// A place in the file; the uri is filled in by [`env`].
fn at(line: u32, column: u32) -> Value {
    json!({
        "uri": "FILE",
        "range": {
            "start": {"line": line, "character": column},
            "end": {"line": line, "character": column + 5},
        },
    })
}

async fn env(
    server: Option<fake_lsp::Script>,
    script: impl FnOnce(&str) -> Script,
) -> anyhow::Result<Env> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().canonicalize()?;
    let path = dir.join("main.rs");
    std::fs::write(&path, SOURCE)?;
    let mut config: Config = test_config();
    config.editor.lsp.enable = server.is_some();
    let lsp = server.is_some();
    let languages = server.map(|server| {
        let script = server.write(&dir);
        let text = std::fs::read_to_string(&script).unwrap();
        let uri = format!("file://{}", path.display());
        std::fs::write(&script, text.replace("FILE", &uri)).unwrap();
        fake_languages_toml(&script, "rust")
    });
    let mut h = Harness::new(
        AppBuilder::new()
            .with_config(config)
            .with_lang_loader(test_syntax_loader(languages))
            .with_file(&path, None),
    )?;
    if lsp {
        h.until("the language server", |app| {
            let mut clients = app.editor.language_servers.iter_clients();
            clients.any(|client| client.is_initialized())
        })
        .await;
    }
    let path = {
        let (_, doc) = current_ref!(h.app.editor);
        doc.path().expect("the file has a path").to_owned()
    };
    let fake = FakeAdapter::start(script(&path.to_string_lossy())).await?;
    Ok(Env {
        h,
        fake,
        dir,
        _tmp: tmp,
    })
}

fn adapter_config(dir: &Path) -> DebugAdapterConfig {
    DebugAdapterConfig {
        name: "fake".into(),
        transport: "tcp".into(),
        command: String::new(),
        args: Vec::new(),
        port_arg: None,
        templates: Vec::new(),
        quirks: Default::default(),
        own_paths: Some(vec![dir.to_owned()]),
        std_paths: None,
        lib_paths: None,
        capabilities: None,
        thread_commands: None,
    }
}

impl Env {
    async fn settled(&mut self, stops: usize) {
        self.h
            .until(&format!("{stops} recorded stops"), |app| {
                let debug = &app.editor.debug;
                debug.spectator.history.stops.len() >= stops
                    && debug.spectator.step.is_none()
                    && debug.spectator.recording == 0
                    && matches!(debug.status, Status::Stopped { .. })
                    && !debug.scopes.is_empty()
            })
            .await;
    }

    /// Launches, enters debug mode, and runs to the stop `stops`.
    async fn run_to(&mut self, stops: usize) -> anyhow::Result<()> {
        debug::start(
            &mut self.h.app.editor,
            Some(self.fake.addr),
            &adapter_config(&self.dir),
            "fake",
            "launch",
            json!({"program": self.dir.join("prog"), "cwd": self.dir}),
        )?;
        self.settled(1).await;
        self.h.keys("<space>G").await?;
        for stop in 2..=stops {
            self.h.keys("l").await?;
            self.settled(stop).await;
        }
        Ok(())
    }

    fn log(&self) -> Log {
        Log::load(&fake_lsp::Script::log_path(&self.dir))
    }

    /// The cell of a 0-based place in the file: its line is found by its text.
    fn cell(&self, line: usize, column: usize) -> (Modifier, bool) {
        let screen = self.h.app.screen();
        let rows = self.h.rows();
        let wanted = SOURCE.lines().nth(line).unwrap();
        let numbered = format!(" {}  {wanted}", line + 1);
        let (y, x) = rows
            .iter()
            .enumerate()
            .find_map(|(y, row)| {
                let byte = row.find(&numbered)? + numbered.len() - wanted.len();
                Some((y, row[..byte].chars().count()))
            })
            .unwrap_or_else(|| panic!("{wanted:?} is shown:\n{}", rows.join("\n")));
        let cell = screen.get((x + column) as u16, y as u16).unwrap();
        let underlined = cell.underline_style != vortex_view::graphics::UnderlineStyle::Reset;
        (cell.modifier, underlined)
    }

    async fn screen_has(&mut self, text: &str) {
        for _ in 0..200 {
            if self.h.rows().iter().any(|row| row.contains(text)) {
                return;
            }
            self.h.pump_for(Duration::from_millis(20)).await;
        }
        panic!("{text:?} isn't shown:\n{}", self.h.rows().join("\n"));
    }

    fn has(&self, text: &str) -> bool {
        self.h.rows().iter().any(|row| row.contains(text))
    }

    /// Puts the cursor of view mode on a 1-based line and column.
    async fn look_at(&mut self, line: usize, column: usize) -> anyhow::Result<()> {
        if !self.h.app.editor.debug.viewing() {
            self.h.keys("v").await?;
        }
        let editor = &mut self.h.app.editor;
        let (view, doc) = vortex_view::current!(editor);
        let at = doc.text().line_to_char(line - 1) + column - 1;
        doc.set_selection(view.id, vortex_core::Selection::point(at));
        Ok(())
    }
}

fn step(app: &Application) -> Option<usize> {
    let history = &app.editor.debug.spectator.history;
    history.current().map(|stop| stop.step)
}

fn note(app: &Application) -> String {
    let mode = app.editor.debug.mode.as_ref();
    mode.and_then(|mode| mode.note.clone()).unwrap_or_default()
}

async fn assert_note(e: &mut Env, text: &str) {
    e.h.until(text, |app| note(app) == text).await;
}

fn overwriting(app: &Application) -> bool {
    debug::overwrite::is_on(&app.editor)
}

fn row(app: &Application) -> String {
    let editor = &app.editor;
    let section = editor.debug.section;
    let rows = debug::panel::rows(editor, section);
    let row = editor.debug.cursor(section).row;
    rows.get(row).map(|row| row.text()).unwrap_or_default()
}

/// A stop of `count`, called by `main`.
fn stop(path: &str, line: u64, vars: &[(&str, &str)]) -> Stop {
    let scope = vars
        .iter()
        .fold(Scope::new("Locals"), |scope, (name, value)| {
            scope.var(Var::new(*name, *value).ty("int"))
        });
    Stop::new(line, "step")
        .frame_with(Frame::new("count", path, line).scope(scope))
        .frame("main", path, 13)
}

fn program(p: &str) -> Script {
    Script::new(p)
        .lines()
        .set_variable()
        .stop(stop(p, 2, &[("n", "3"), ("total", "9")]))
        .stop(stop(p, 3, &[("n", "3"), ("total", "0")]))
        .stop(stop(p, 5, &[("n", "3"), ("total", "3")]))
        .stop(stop(
            p,
            6,
            &[
                ("n", "3"),
                ("total @ main.rs:2", "3"),
                ("total @ main.rs:5", "7"),
            ],
        ))
        .stop(stop(p, 8, &[("n", "3"), ("total", "3")]))
        .stop(stop(p, 9, &[("n", "3"), ("total", "4")]))
}

// ---------------------------------------------------------------------------------------------
// Following

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_variable_is_followed_in_the_code_and_on_the_lineline() -> anyhow::Result<()> {
    let mut e = env(Some(server(true)), program).await?;
    e.run_to(6).await?;
    assert_eq!(e.log().count("textDocument/documentHighlight"), 0);

    // Locals, n, total
    e.h.keys("Vjj").await?;
    e.screen_has("following total").await;
    e.h.until("its places", |app| {
        debug::follow::places(&app.editor).is_some()
    })
    .await;
    // two declarations of the name in the function: two pairs of requests, and none for `n`,
    // which the cursor only went over
    let log = e.log();
    assert_eq!(log.count("textDocument/documentHighlight"), 2);
    assert_eq!(log.count("textDocument/definition"), 2);

    let (declared, written, read) = (e.cell(1, 12), e.cell(2, 4), e.cell(7, 9));
    assert!(declared.1 && written.1 && read.1);
    assert_ne!(declared.0, written.0);
    assert_ne!(written.0, read.0);
    assert_ne!(declared.0, read.0);
    // the inner one is another variable
    assert!(!e.cell(4, 12).1 && !e.cell(5, 13).1);

    // the lineline: three changes, and a stop on a line that reads it
    let line = e.h.rows().into_iter().find(|row| row.contains('┃'));
    let line = line.expect("the lineline");
    assert_eq!(line.matches('▾').count(), 3, "{line}");
    assert_eq!(line.matches('▿').count(), 1, "{line}");

    // it stays when the cursor leaves the panel, N and n go through the changes
    e.h.keys("<tab>N").await?;
    assert_eq!(step(&e.h.app), Some(3));
    e.h.keys("N").await?;
    assert_eq!(step(&e.h.app), Some(2));
    e.h.keys("N").await?;
    assert_eq!(step(&e.h.app), Some(2), "nothing changed before");
    assert_eq!(note(&e.h.app), "total: no change recorded before this");
    e.h.keys("n").await?;
    assert_eq!(step(&e.h.app), Some(3));
    // the last stop is the present
    e.h.keys("n").await?;
    assert_eq!(step(&e.h.app), None);

    // Esc in the panel ends it
    e.h.keys("<tab><esc>").await?;
    assert!(!e.has("following total"));
    assert!(!e.h.app.editor.debug_panel_shown());
    assert!(e.h.app.editor.debug.mode_on());
    assert!(!e.cell(1, 12).1);
    assert_eq!(e.log().count("textDocument/documentHighlight"), 2);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_shadowed_variable_has_its_own_places_and_stops() -> anyhow::Result<()> {
    let mut e = env(Some(server(true)), program).await?;
    e.run_to(4).await?;
    e.h.keys("Vjjj").await?;
    assert_eq!(row(&e.h.app), "total @ main.rs:5 = 7  int");
    e.screen_has("following total").await;
    e.h.until("its places", |app| {
        debug::follow::places(&app.editor).is_some()
    })
    .await;
    assert!(e.cell(4, 12).1 && e.cell(5, 13).1);
    assert!(!e.cell(1, 12).1 && !e.cell(7, 9).1);
    // the stops before were the other one's
    e.h.keys("<tab>N").await?;
    assert_eq!(step(&e.h.app), None);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_without_kinds_gives_uses() -> anyhow::Result<()> {
    let mut e = env(Some(server(false)), program).await?;
    e.run_to(3).await?;
    e.h.keys("Vjj").await?;
    e.h.until("its places", |app| {
        debug::follow::places(&app.editor).is_some()
    })
    .await;
    // the declaration is the definition's; the others look the same
    e.h.pump_for(Duration::from_millis(50)).await;
    assert_eq!(e.cell(2, 4), e.cell(7, 9));
    assert_ne!(e.cell(1, 12), e.cell(2, 4));
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_server_only_the_lineline_shows_it() -> anyhow::Result<()> {
    let mut e = env(None, program).await?;
    e.run_to(3).await?;
    e.h.keys("Vjj").await?;
    e.screen_has("following total").await;
    e.h.pump_for(Duration::from_millis(250)).await;
    assert!(!e.cell(1, 12).1);
    e.h.keys("<tab>N").await?;
    assert_eq!(step(&e.h.app), Some(2));
    // a search in view mode has its keys when nothing is followed
    e.h.keys("p<tab><esc>").await?;
    assert!(!e.has("following total"));
    e.h.keys("v/show<ret>n").await?;
    let (view, doc) = current_ref!(e.h.app.editor);
    let text = doc.text().slice(..);
    assert_eq!(doc.selection(view.id).primary().cursor_line(text), 7);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_call_of_the_function_is_another_variable() -> anyhow::Result<()> {
    // count at depth 2 has 5, calls itself (its own total is 1), and has 5 again
    let mut e = env(None, |p| {
        let deep = |line, value: &str| stop(p, line, &[("total", value)]).frame("main", p, 13);
        Script::new(p)
            .lines()
            .stop(stop(p, 2, &[("total", "5")]))
            .stop(deep(2, "1"))
            .stop(deep(3, "2"))
            .stop(stop(p, 3, &[("total", "5")]))
            .stop(stop(p, 5, &[("total", "6")]))
    })
    .await?;
    e.run_to(5).await?;
    e.h.keys("Vj").await?;
    e.screen_has("following total").await;
    // one change: the last stop's
    assert_eq!(debug::follow::changes(&e.h.app.editor), [5]);
    e.h.finish().await
}

// ---------------------------------------------------------------------------------------------
// From the code to the variable

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ret_in_the_code_goes_to_the_variable() -> anyhow::Result<()> {
    let mut e = env(Some(server(true)), |p| {
        let order = Var::new("order", "{...}")
            .child(Var::new("items", "size=2").child(Var::new("[0]", "11")));
        let scope = Scope::new("Locals")
            .var(Var::new("total", "3"))
            .var(Var::new("n", "<optimized out>"))
            .var(order);
        Script::new(p)
            .lines()
            .evaluate_error("done", "no such thing")
            .stop(
                Stop::new(8, "step")
                    .frame_with(Frame::new("count", p, 8).scope(scope))
                    .frame("main", p, 13),
            )
    })
    .await?;
    e.run_to(1).await?;

    // following: it's for view mode
    e.h.keys("<ret>").await?;
    assert_note(&mut e, "following: v looks around to move").await;

    e.look_at(8, 12).await?;
    e.h.keys("<ret>").await?;
    e.h.until("the panel on total", |app| row(app) == "total = 3")
        .await;
    assert!(e.h.app.editor.debug_panel_focused());

    // a field: everything up to it
    e.h.keys("<tab>").await?;
    e.look_at(9, 17).await?;
    e.h.keys("<ret>").await?;
    e.h.until("the panel on order.items", |app| {
        row(app) == "items = size=2"
    })
    .await;

    // its value can't be seen
    e.h.keys("<tab>").await?;
    e.look_at(3, 14).await?;
    e.h.keys("<ret>").await?;
    assert_note(&mut e, "n: optimized out").await;

    // the inner total isn't the frame's, and neither is another function's
    e.h.keys("<tab>").await?;
    for (line, column) in [(6, 15), (13, 10)] {
        e.look_at(line, column).await?;
        e.h.app.editor.debug.mode.as_mut().unwrap().note = None;
        e.h.keys("<ret>").await?;
        assert_note(&mut e, "total: not in scope here (count)").await;
    }
    // a type isn't a variable
    e.look_at(1, 13).await?;
    e.h.keys("<ret>").await?;
    assert_note(&mut e, "no variable under the cursor").await;
    // what the adapter doesn't know
    e.look_at(9, 6).await?;
    e.h.keys("<ret>").await?;
    assert_note(&mut e, "done: not in scope here: no such thing").await;
    assert!(e.h.errors.is_empty(), "{:?}", e.h.errors);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_isnt_a_variable_of_the_frame_is_evaluated_for_this_stop() -> anyhow::Result<()> {
    let mut e = env(None, |p| {
        program(p).evaluate_result("order.items", "size=9")
    })
    .await?;
    e.run_to(5).await?;
    e.look_at(9, 17).await?;
    e.h.keys("<ret>").await?;
    e.h.until("the hover", |app| {
        row(app).starts_with("order.items = size=9")
    })
    .await;
    let evaluate = e.fake.requests_named("evaluate");
    assert_eq!(evaluate.last().unwrap().1["context"], "hover");
    assert_eq!(e.h.app.editor.debug.section, Section::Watch);
    // it goes with the stop, and isn't evaluated again
    let count = e.fake.requests_named("evaluate").len();
    e.h.keys("<tab>vl").await?;
    e.settled(6).await;
    assert!(e.h.app.editor.debug.watches.is_empty());
    assert_eq!(e.fake.requests_named("evaluate").len(), count);
    e.h.finish().await
}

// ---------------------------------------------------------------------------------------------
// Overwriting

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overwriting_a_value_reads_it_back() -> anyhow::Result<()> {
    let mut e = env(None, |p| {
        program(p).round_set("total", "42").alias("total", "n")
    })
    .await?;
    e.run_to(3).await?;
    e.h.keys("O").await?;
    assert!(overwriting(&e.h.app));
    assert!(e.has("OVERWRITE"));

    // from the current value, in its row; Esc drops it
    e.h.keys("Vjj<ret>").await?;
    e.h.keys("5").await?;
    assert_eq!(row(&e.h.app), "total = 35 ");
    e.h.keys("<esc>").await?;
    assert_eq!(row(&e.h.app), "total = 3  int");
    assert!(overwriting(&e.h.app));
    assert!(e.fake.requests_named("setVariable").is_empty());

    // what the program holds, and not what was typed: its other name too
    e.h.keys("<ret><C-u>41.7<ret>").await?;
    e.screen_has("total = 42  int  ✎ by hand, was 3").await;
    e.screen_has("n = 42  int  ✎ by hand, was 3").await;
    let sent = e.fake.requests_named("setVariable");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["value"], "41.7");

    // in the record, that stop says so, and it isn't a change of the program's
    e.h.until("the stop recorded again", |app| {
        let history = &app.editor.debug.spectator.history;
        let node = &history.stops.back().unwrap().scopes[0].as_ref().unwrap()[0];
        let total = &node.children.as_ref().unwrap()[1];
        total.by_hand.as_deref() == Some("3") && total.value == "42"
    })
    .await;

    // the program goes on: the mode is off, and the next stop isn't marked
    e.h.keys("<tab>l").await?;
    e.settled(4).await;
    assert!(!overwriting(&e.h.app));
    assert!(!e.has("OVERWRITE") && !e.has("by hand"));
    e.h.keys("h").await?;
    assert_eq!(step(&e.h.app), Some(3));
    e.screen_has("total = 42  int  ✎ by hand, was 3").await;

    // not in a rewind
    e.h.keys("O").await?;
    assert!(!overwriting(&e.h.app));
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_stays_beside_the_value() -> anyhow::Result<()> {
    let mut e = env(None, |p| {
        program(p).refuse_set("total", "'x' is not a number")
    })
    .await?;
    e.run_to(3).await?;
    e.h.keys("OVjj<ret>x<ret>").await?;
    e.screen_has("total = 3  ✗ 'x' is not a number").await;
    assert!(!e.has("by hand"));
    assert!(e.h.errors.is_empty(), "{:?}", e.h.errors);
    // esc: the mode first, then what is followed, then the panel
    e.h.keys("<esc>").await?;
    assert!(!overwriting(&e.h.app));
    assert!(e.has("following total"));
    // `c` works without the mode, and says it the same way
    e.h.keys("kc").await?;
    e.h.keys("<C-u>9<ret>").await?;
    e.screen_has("n = 9  int  ✎ by hand, was 3").await;
    e.h.finish().await
}

/// lldb-dap numbers the scopes of every frame the same: the numbers are the last frame's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn references_that_every_frame_shares_dont_mix_the_frames() -> anyhow::Result<()> {
    let mut e = env(None, |p| {
        let caller = Scope::new("Locals")
            .var(Var::new("total", "70"))
            .var(Var::new("outer", "8"));
        let stop = |line| {
            stop(p, line, &[("total", "3")])
                .frame_with(Frame::new("main", p, 13).scope(caller.clone()))
        };
        Script::new(p)
            .lines()
            .set_variable()
            .one_frame()
            .stop(stop(2))
            .stop(stop(3))
    })
    .await?;
    let recorded = |app: &Application, frame: usize| {
        let stop = app.editor.debug.spectator.history.stops.back().unwrap();
        let scope = &stop.scopes[frame].as_ref().unwrap()[0];
        let nodes = scope.children.iter().flatten();
        nodes.map(|node| node.value.clone()).collect::<Vec<_>>()
    };
    e.run_to(1).await?;
    assert_eq!(recorded(&e.h.app, 0), ["3"]);
    assert_eq!(recorded(&e.h.app, 2), ["70", "8"]);
    // each write records every frame again: the next one still goes to the frame shown
    for value in ["4", "5"] {
        e.h.keys("Vggjc").await?;
        e.h.keys(&format!("<C-u>{value}<ret>")).await?;
        e.screen_has(&format!("total = {value}  int  ✎ by hand, was 3"))
            .await;
        e.settled(1).await;
        assert_eq!(recorded(&e.h.app, 0), [value]);
        assert_eq!(recorded(&e.h.app, 2), ["70", "8"]);
        e.h.keys("<tab>").await?;
    }
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_adapter_that_cant_write_has_no_overwriting() -> anyhow::Result<()> {
    let mut e = env(None, |p| {
        Script::new(p).lines().stop(stop(p, 2, &[("total", "9")]))
    })
    .await?;
    e.run_to(1).await?;
    e.h.keys("O").await?;
    assert!(!overwriting(&e.h.app));
    assert_eq!(
        e.h.errors.last().map(String::as_str),
        Some("The debug adapter can't change values")
    );
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ret_in_the_code_overwrites_while_the_mode_is_on() -> anyhow::Result<()> {
    let mut e = env(None, program).await?;
    e.run_to(5).await?;
    e.h.keys("O").await?;
    e.look_at(8, 12).await?;
    e.h.keys("<ret>").await?;
    e.h.until("the value being typed", |app| row(app) == "total = 3 ")
        .await;
    e.h.keys("0<ret>").await?;
    e.screen_has("total = 30  int  ✎ by hand, was 3").await;
    // following it: the change by hand isn't one of the program's, what comes after is
    assert_eq!(debug::follow::changes(&e.h.app.editor), [2, 3]);
    e.h.keys("<tab>").await?;
    e.h.keys("vl").await?;
    e.settled(6).await;
    assert_eq!(debug::follow::changes(&e.h.app.editor), [2, 3, 6]);
    e.h.finish().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_watch_that_names_a_variable_is_overwritten() -> anyhow::Result<()> {
    let mut e = env(None, program).await?;
    e.run_to(3).await?;
    e.h.keys("w").await?;
    e.h.keys("total<ret>").await?;
    e.h.until("the watch", |app| {
        let watch = app.editor.debug.watches.first();
        watch.is_some_and(|watch| watch.node.is_some())
    })
    .await;
    e.h.keys("OV2").await?;
    e.h.keys("<ret><C-u>8<ret>").await?;
    e.screen_has("total = 8").await;
    e.screen_has("by hand, was 3").await;
    assert_eq!(e.fake.requests_named("setVariable")[0].1["name"], "total");
    e.h.finish().await
}
