//! Whitespace rendering, end to end: `[editor.whitespace] render` draws line breaks (`\n`, `\r\n`,
//! a lone `\r`), tabs (`\t` and its padding, `→` in one cell), spaces, nbsp and nnbsp, and the
//! glyph of a break takes its cells in the layout: end-of-line virtual text starts after it, the
//! cursor and selection cover all of it, and soft wrap never cuts it.
//!
//! The tests open a file in a small terminal and read the drawn cells.

use std::time::Duration;

use super::git_log::{on_screen, Session};
use super::helpers::*;
use termina::event::Event;
use vortex_core::diagnostic::{Diagnostic, DiagnosticProvider, Range as DiagnosticRange, Severity};
use vortex_core::text_annotations::InlineAnnotation;
use vortex_core::{Range, Selection};
use vortex_term::config::Config;
use vortex_view::annotations::diagnostics::DiagnosticFilter;
use vortex_view::document::{DocumentInlayHints, DocumentInlayHintsId};
use vortex_view::editor::{
    InlineBlameConfig, InlineBlameShow, WhitespaceRender, WhitespaceRenderValue,
};
use vortex_view::graphics::Color;
use vortex_view::{current_ref, doc, doc_mut};

const WIDTH: u16 = 40;
const HEIGHT: u16 = 12;

const SELECTION: Color = Color::Rgb(0x33, 0x33, 0x33);
const CURSOR: Color = Color::Rgb(0x55, 0x55, 0x55);
const HINT: Color = Color::Rgb(0x00, 0xff, 0x00);

const THEME: &str = r##"
"ui.selection" = { bg = "#333333" }
"ui.cursor" = { bg = "#555555" }
"ui.cursor.primary" = { bg = "#555555" }
"ui.virtual.inlay-hint" = { fg = "#00ff00" }
"##;

fn theme() -> vortex_view::Theme {
    vortex_view::Theme::from(toml::from_str::<toml::Value>(THEME).unwrap())
}

const ALL: WhitespaceRender = WhitespaceRender::Basic(WhitespaceRenderValue::All);

fn render_all(config: &mut Config) {
    config.editor.whitespace.render = ALL;
}

fn render_nothing(_: &mut Config) {}

/// A session on a file, drawn in a `WIDTH` by `HEIGHT` terminal.
struct Page {
    session: Session,
    _file: tempfile::NamedTempFile,
}

impl Page {
    async fn open(text: &str, tweak: impl FnOnce(&mut Config)) -> Page {
        Page::open_as(text.as_bytes(), ".txt", tweak).await
    }

    async fn open_as(text: &[u8], extension: &str, tweak: impl FnOnce(&mut Config)) -> Page {
        let file = tempfile::Builder::new()
            .suffix(extension)
            .tempfile()
            .unwrap();
        std::fs::write(file.path(), text).unwrap();
        let mut config = test_config();
        tweak(&mut config);
        let app = AppBuilder::new()
            .with_config(config)
            .with_file(file.path(), None)
            .build()
            .unwrap();
        let mut session = Session::with_app(app);
        session.app.editor.set_theme(theme()).unwrap();
        session.first_frame().await;
        session.app.resize_screen(WIDTH, HEIGHT);
        let event = Event::WindowResized(termina::WindowSize {
            cols: WIDTH,
            rows: HEIGHT,
            pixel_width: None,
            pixel_height: None,
        });
        session.tx.send(Ok(event)).unwrap();
        assert!(session.app.event_loop_until_idle(&mut session.input).await);
        session.run_for(Duration::from_millis(100)).await;
        Page {
            session,
            _file: file,
        }
    }

    async fn keys(&mut self, keys: &str) {
        self.session.keys(keys).await;
    }

    async fn close(mut self) {
        assert!(self.session.quits_on("<esc>:q!<ret>").await);
        let errors = self.session.app.close().await;
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// The first column of the text area and its width.
    fn area(&self) -> (usize, usize) {
        let (view, doc) = current_ref!(self.session.app.editor);
        let area = view.inner_area(doc);
        (area.x as usize, area.width as usize)
    }

    /// The text of the row of the screen (not the gutter), with the trailing spaces cut.
    fn body(&self, row: usize) -> String {
        let (x0, width) = self.area();
        self.session.rows()[row]
            .chars()
            .skip(x0)
            .take(width)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    /// The first rows of the text area.
    fn bodies(&self, count: usize) -> Vec<String> {
        (0..count).map(|row| self.body(row)).collect()
    }

    fn cell(&self, column: usize, row: usize) -> &tui::buffer::Cell {
        self.session
            .app
            .screen()
            .get(column as u16, row as u16)
            .unwrap()
    }

    /// The cell of the text area `column` (from its left edge) in `row`.
    fn text_cell(&self, column: usize, row: usize) -> &tui::buffer::Cell {
        self.cell(self.area().0 + column, row)
    }

    /// The column (in the text area) where `needle` starts on the row.
    fn column_of(&self, needle: &str, row: usize) -> usize {
        let body = self.body(row);
        let at = body
            .find(needle)
            .unwrap_or_else(|| panic!("no {needle:?} in row {row}: {body:?}"));
        body[..at].chars().count()
    }

    /// Replaces the selection of the focused view and draws.
    async fn select(&mut self, ranges: &[(usize, usize)]) {
        {
            let (view, doc) = vortex_view::current!(self.session.app.editor);
            let selection = Selection::new(
                ranges
                    .iter()
                    .map(|&(anchor, head)| Range::new(anchor, head))
                    .collect(),
                0,
            );
            doc.set_selection(view.id, selection);
        }
        self.keys("<esc>").await;
    }
}

/// The glyphs of whitespace in the rows: none of them is in the text of these tests.
const GLYPHS: [char; 6] = ['·', '⍽', '␣', '→', '\\', '\u{a0}'];

// 1. Off by default

#[tokio::test(flavor = "multi_thread")]
async fn the_default_config_draws_no_glyphs() {
    assert_eq!(
        test_config().editor.whitespace.render,
        WhitespaceRender::Basic(WhitespaceRenderValue::None)
    );
    let page = Page::open("a b  c\n\tx\nab\u{a0}c\u{202f}d\n", render_nothing).await;
    // a tab at the start is 4 cells (the default tab width)
    assert_eq!(page.bodies(3), ["a b  c", "    x", "ab c d"]);
    for row in 0..HEIGHT as usize {
        let text = page.session.rows()[row].clone();
        assert!(!text.contains(GLYPHS), "row {row}: {text:?}");
    }
    page.close().await;
}

// 2. All of it on

#[tokio::test(flavor = "multi_thread")]
async fn a_line_feed_is_drawn_as_backslash_n() {
    let page = Page::open("one\ntwo\n\nfour", render_all).await;
    // (the last line has no break, the empty line is only its break)
    assert_eq!(page.bodies(4), ["one\\n", "two\\n", "\\n", "four"]);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crlf_break_is_drawn_as_backslash_r_backslash_n() {
    let page = Page::open_as(b"one\r\ntwo\r\n\r\nfour", ".txt", render_all).await;
    assert_eq!(
        page.bodies(4),
        ["one\\r\\n", "two\\r\\n", "\\r\\n", "four"],
        "{:#?}",
        page.session.rows()
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lone_carriage_return_is_drawn_as_backslash_r() {
    let page = Page::open_as(b"a\rb\nc\n", ".txt", render_all).await;
    assert_eq!(
        page.bodies(2),
        ["a\\rb\\n", "c\\n"],
        "{:#?}",
        page.session.rows()
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_is_backslash_t_and_padding_to_its_width() {
    // the tab is 4, 3, 2 and 1 cells wide: the glyph and its padding, then `→` in one cell
    let page = Page::open("\tx\na\tx\nab\tx\nabc\tx\n", render_all).await;
    let rows = page.bodies(4);
    assert_eq!(
        rows,
        ["\\t  x\\n", "a\\t x\\n", "ab\\tx\\n", "abc→x\\n"],
        "{:#?}",
        page.session.rows()
    );
    // every cell of the tab is its own cell: the padding is spaces
    for (row, text) in rows.iter().enumerate() {
        let tab = text.find(['\\', '→']).unwrap();
        assert!(!text[tab..].starts_with("\\\\"));
        let at = text[..tab].chars().count();
        assert_eq!(
            page.text_cell(at + 1, row).symbol.as_str(),
            if row == 3 { "x" } else { "t" }
        );
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn spaces_nbsp_and_nnbsp_have_their_glyphs() {
    let page = Page::open("a b  c\nx\u{a0}y\nx\u{202f}y\n", render_all).await;
    assert_eq!(
        page.bodies(3),
        ["a·b··c\\n", "x⍽y\\n", "x␣y\\n"],
        "{:#?}",
        page.session.rows()
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_glyphs_can_be_set() {
    let page = Page::open("a\tb c\n", |config| {
        render_all(config);
        let characters = &mut config.editor.whitespace.characters;
        characters.newline = "$".into();
        characters.space = "_".into();
        characters.tab = ">".into();
        characters.tabpad = "-".into();
    })
    .await;
    assert_eq!(page.body(0), "a>--b_c$", "{:#?}", page.session.rows());
    page.close().await;
}

// 6. Per kind

#[tokio::test(flavor = "multi_thread")]
async fn each_kind_can_be_turned_on_alone() {
    let text = "a b\tc\n";
    let newline_only = Page::open(text, |config| {
        config.editor.whitespace.render = WhitespaceRender::Specific {
            default: None,
            space: None,
            nbsp: None,
            nnbsp: None,
            tab: None,
            newline: Some(WhitespaceRenderValue::All),
        };
    })
    .await;
    // (the tab is a tab stop away from its column 3: 1 cell wide)
    assert_eq!(newline_only.body(0), "a b c\\n");
    newline_only.close().await;

    let space_only = Page::open(text, |config| {
        config.editor.whitespace.render = WhitespaceRender::Specific {
            default: None,
            space: Some(WhitespaceRenderValue::All),
            nbsp: None,
            nnbsp: None,
            tab: None,
            newline: None,
        };
    })
    .await;
    assert_eq!(space_only.body(0), "a·b c");
    space_only.close().await;

    let tab_only = Page::open("\tx\n", |config| {
        config.editor.whitespace.render = WhitespaceRender::Specific {
            default: None,
            space: None,
            nbsp: None,
            nnbsp: None,
            tab: Some(WhitespaceRenderValue::All),
            newline: None,
        };
    })
    .await;
    assert_eq!(tab_only.body(0), "\\t  x");
    tab_only.close().await;

    // `default` is for the kinds that have no value of their own
    let default_but_newline = Page::open(text, |config| {
        config.editor.whitespace.render = WhitespaceRender::Specific {
            default: Some(WhitespaceRenderValue::All),
            space: None,
            nbsp: None,
            nnbsp: None,
            tab: None,
            newline: Some(WhitespaceRenderValue::None),
        };
    })
    .await;
    assert_eq!(default_but_newline.body(0), "a·b→c");
    default_but_newline.close().await;
}

// 3. End-of-line virtual text starts after the glyph

fn diagnostic(start: usize, end: usize, line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        range: DiagnosticRange { start, end },
        ends_at_word: true,
        starts_at_word: true,
        zero_width: false,
        line,
        message: message.to_owned(),
        severity: Some(Severity::Error),
        code: None,
        provider: DiagnosticProvider::Lsp {
            server_id: Default::default(),
            identifier: None,
        },
        tags: Vec::new(),
        source: None,
        data: None,
    }
}

fn end_of_line_diagnostics(config: &mut Config) {
    config.editor.inline_diagnostics.cursor_line = DiagnosticFilter::Disable;
    config.editor.inline_diagnostics.other_lines = DiagnosticFilter::Disable;
    config.editor.end_of_line_diagnostics = DiagnosticFilter::Enable(Severity::Hint);
}

async fn with_eol_diagnostic(render: bool) -> Page {
    let mut page = Page::open("let x = 1;\nlet y = 2;\n", |config| {
        end_of_line_diagnostics(config);
        if render {
            render_all(config);
        }
    })
    .await;
    doc_mut!(page.session.app.editor).replace_diagnostics([diagnostic(4, 5, 0, "oops")], &[], None);
    page.keys("<esc>").await;
    page
}

#[tokio::test(flavor = "multi_thread")]
async fn an_end_of_line_diagnostic_starts_after_the_glyph() {
    let off = with_eol_diagnostic(false).await;
    let text_end = "let x = 1;".len();
    let message_off = off.column_of("oops", 0);
    assert!(message_off > text_end, "{:#?}", off.session.rows());
    off.close().await;

    let on = with_eol_diagnostic(true).await;
    let rows = on.session.rows().join("\n");
    let row = on.body(0);
    assert!(row.starts_with("let·x·=·1;\\n"), "{rows}");
    let glyph = on.column_of("\\n", 0);
    assert_eq!(glyph, text_end, "{rows}");
    let message = on.column_of("oops", 0);
    // after the two cells of the glyph, and moved by the one cell the break gained
    assert!(
        message >= glyph + 2,
        "the message starts under the glyph:\n{rows}"
    );
    assert_eq!(message, message_off + 1, "{rows}");
    // the glyph is whole
    assert_eq!(on.text_cell(glyph, 0).symbol.as_str(), "\\");
    assert_eq!(on.text_cell(glyph + 1, 0).symbol.as_str(), "n");
    // a line without a diagnostic still ends with its glyph
    assert_eq!(on.body(1), "let·y·=·2;\\n", "{rows}");
    on.close().await;
}

/// An inlay hint at the end of a line is text before the break: the glyph comes after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_inlay_hint_at_the_end_of_a_line_comes_before_the_glyph() {
    let mut page = Page::open("let x = 1;\nlet y = 2;\n", render_all).await;
    let hints = DocumentInlayHints {
        // (before the break of the first line)
        other_inlay_hints: vec![InlineAnnotation::new(10, ": i32")],
        ..DocumentInlayHints::empty_with_id(DocumentInlayHintsId {
            first_line: 0,
            last_line: 100,
        })
    };
    {
        let (view, doc) = vortex_view::current!(page.session.app.editor);
        doc.set_inlay_hints(view.id, hints);
    }
    page.keys("<esc>").await;
    let rows = page.session.rows().join("\n");
    assert_eq!(page.body(0), "let·x·=·1;: i32\\n", "{rows}");
    assert_eq!(page.body(1), "let·y·=·2;\\n", "{rows}");
    // the hint is in its color, the glyph is not
    let hint = page.column_of(": i32", 0);
    for column in hint..hint + 5 {
        assert_eq!(page.text_cell(column, 0).fg, HINT, "column {column}");
    }
    assert_ne!(page.text_cell(hint + 5, 0).fg, HINT, "{rows}");
    assert_ne!(page.text_cell(hint + 6, 0).fg, HINT, "{rows}");
    page.close().await;
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "user.name=Jane Doe",
            "-c",
            "user.email=jane@example.com",
        ])
        .args(args)
        .output()
        .expect("git can be run");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Inline blame is end-of-line text too: it starts after the glyph.
#[tokio::test(flavor = "multi_thread")]
async fn inline_blame_starts_after_the_glyph() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    let file = dir.path().join("numbers.txt");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "Add numbers"]);
    let file = std::fs::canonicalize(file).unwrap();

    let mut config = test_config();
    render_all(&mut config);
    config.editor.inline_blame = InlineBlameConfig {
        enable: true,
        show: InlineBlameShow::CursorLine,
        delay: 0,
        ..InlineBlameConfig::default()
    };
    let app = AppBuilder::new()
        .with_config(config)
        .with_file(&file, None)
        .build()
        .unwrap();
    let mut session = Session::with_app(app);
    session.app.editor.set_theme(theme()).unwrap();
    session.first_frame().await;
    session
        .wait_for_screen("the blame", |rows| on_screen(rows, "Jane Doe"))
        .await;
    let rows = session.rows();
    let row = rows.iter().find(|row| row.contains("Jane Doe")).unwrap();
    let glyph = row.find("one\\n").expect("the glyph") + "one".len();
    let name = row.find("Jane Doe").unwrap();
    // the short hash starts the blame, which is after the two cells of the glyph
    let start = row[glyph + 2..]
        .find(|c: char| c != ' ')
        .map(|at| glyph + 2 + at)
        .unwrap();
    assert!(start < name, "{row:?}");
    assert_eq!(&row[glyph..glyph + 2], "\\n", "{row:?}");
    assert!(start - (glyph + 2) <= 6, "{row:?}");
    assert!(session.quits_on("<esc>:q!<ret>").await);
}

// 4. The cursor and the selection cover the whole glyph

#[tokio::test(flavor = "multi_thread")]
async fn the_cursor_on_a_break_covers_all_of_its_glyph() {
    let mut page = Page::open("ab\ncd\n", render_all).await;
    // the primary cursor on the first break, a second one on the second
    page.select(&[(2, 3), (5, 6)]).await;
    let rows = page.session.rows().join("\n");
    for row in 0..2 {
        assert_eq!(page.body(row), if row == 0 { "ab\\n" } else { "cd\\n" });
        for column in [2, 3] {
            assert_eq!(
                page.text_cell(column, row).bg,
                CURSOR,
                "({column}, {row}):\n{rows}"
            );
        }
        // the letters before it and the cells after it are not
        assert_ne!(page.text_cell(1, row).bg, CURSOR, "{rows}");
        assert_ne!(page.text_cell(4, row).bg, CURSOR, "{rows}");
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cursor_on_a_crlf_break_covers_all_four_cells() {
    let mut page = Page::open_as(b"ab\r\ncd\r\n", ".txt", render_all).await;
    // (the break is two characters)
    page.select(&[(2, 4), (6, 8)]).await;
    let rows = page.session.rows().join("\n");
    assert_eq!(page.body(0), "ab\\r\\n", "{rows}");
    for row in 0..2 {
        for column in 2..6 {
            assert_eq!(
                page.text_cell(column, row).bg,
                CURSOR,
                "({column}, {row}):\n{rows}"
            );
        }
        assert_ne!(page.text_cell(1, row).bg, CURSOR, "{rows}");
        assert_ne!(page.text_cell(6, row).bg, CURSOR, "{rows}");
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_selection_over_a_break_covers_all_of_its_glyph() {
    let mut page = Page::open("ab\ncd\n", render_all).await;
    // from `a` to `c`: the cursor is on `c`, the break of the first line is selected
    page.select(&[(0, 4)]).await;
    let rows = page.session.rows().join("\n");
    // `ab` and the two cells of the glyph
    for column in 0..4 {
        assert_eq!(
            page.text_cell(column, 0).bg,
            SELECTION,
            "column {column}:\n{rows}"
        );
    }
    // not past the glyph
    assert_ne!(page.text_cell(4, 0).bg, SELECTION, "{rows}");
    assert_eq!(page.text_cell(0, 1).bg, CURSOR, "{rows}");
    assert_eq!(page.text_cell(0, 1).symbol.as_str(), "c");
    page.close().await;
}

// 5. Soft wrap

/// No glyph is cut: after a `\` there is the letter of its escape, on the same row.
fn assert_glyphs_whole(page: &Page, rows: usize) {
    for row in 0..rows {
        let body: Vec<char> = page.body(row).chars().collect();
        for (at, c) in body.iter().enumerate() {
            if *c == '\\' {
                assert!(
                    matches!(body.get(at + 1), Some('n' | 't' | 'r')),
                    "a glyph is cut in row {row}: {:?}\n{}",
                    page.body(row),
                    page.session.rows().join("\n")
                );
            }
        }
    }
}

fn wrapping(render: bool) -> impl FnOnce(&mut Config) {
    move |config| {
        config.editor.soft_wrap.enable = Some(true);
        if render {
            render_all(config);
        }
    }
}

/// A line of `width - missing` cells: a long word, a space and `tail`.
fn line_of(width: usize, missing: usize) -> String {
    let total = width - missing;
    format!("{} tail\n", "w".repeat(total - " tail".len()))
}

#[tokio::test(flavor = "multi_thread")]
async fn soft_wrap_moves_the_word_and_its_glyph_when_the_glyph_would_pass_the_edge() {
    // without the glyphs the line and its break (1 cell) fit exactly
    let probe = Page::open("x\n", wrapping(false)).await;
    let (_, width) = probe.area();
    probe.close().await;
    let text = line_of(width, 1);
    assert_eq!(text.len(), width);

    let off = Page::open(&text, wrapping(false)).await;
    assert!(off.body(0).ends_with(" tail"), "{:#?}", off.session.rows());
    assert_eq!(off.body(1), "", "one visual line");
    off.close().await;

    // with them the break needs two cells: `tail` and its `\n` go to the next row
    let on = Page::open(&text, wrapping(true)).await;
    let rows = on.session.rows().join("\n");
    assert!(on.body(0).ends_with('·'), "{rows}");
    assert!(!on.body(0).contains("tail"), "{rows}");
    assert!(on.body(1).contains("tail\\n"), "{rows}");
    assert_glyphs_whole(&on, 3);
    on.close().await;

    // one cell shorter it fits with its glyph, on one row
    let text = line_of(width, 2);
    let fits = Page::open(&text, wrapping(true)).await;
    let rows = fits.session.rows().join("\n");
    assert!(fits.body(0).ends_with("tail\\n"), "{rows}");
    assert_eq!(fits.body(1), "", "{rows}");
    fits.close().await;
}

/// A word ending one cell before the right edge, without a space to wrap at, keeps its break's
/// glyph: the break goes to the next row on its own (found by this test).
#[tokio::test(flavor = "multi_thread")]
async fn soft_wrap_never_cuts_a_glyph_after_a_word_without_spaces() {
    let probe = Page::open("x\n", wrapping(false)).await;
    let (_, width) = probe.area();
    probe.close().await;
    // a single long word: there is no space to wrap at, for each length around the edge
    let mut problems = Vec::new();
    for length in width - 3..=width + 3 {
        let text = format!("{}\nnext\n", "w".repeat(length));
        let page = Page::open(&text, wrapping(true)).await;
        assert_glyphs_whole(&page, 5);
        let joined: String = page.bodies(5).concat();
        if joined.matches("\\n").count() != 2 {
            problems.push(format!(
                "length {length} (width {width}):\n{}",
                page.bodies(5).join("\n")
            ));
        }
        page.close().await;
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn soft_wrap_does_not_cut_a_crlf_glyph() {
    let probe = Page::open("x\n", wrapping(false)).await;
    let (_, width) = probe.area();
    probe.close().await;
    for missing in 0..=4 {
        let text = line_of(width, missing).replace('\n', "\r\n");
        let page = Page::open_as(text.as_bytes(), ".txt", wrapping(true)).await;
        assert_glyphs_whole(&page, 4);
        let joined: String = page.bodies(4).concat();
        assert!(
            joined.contains("\\r\\n"),
            "missing {missing}:\n{}",
            page.session.rows().join("\n")
        );
        page.close().await;
    }
}

// 7. Terminals

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_windows_lines_draw_no_glyphs() {
    let mut config = test_config();
    render_all(&mut config);
    config.editor.terminal.shell = vec!["sh".to_string()];
    let mut session = Session::with_config(config);
    session.app.editor.set_theme(theme()).unwrap();
    session.first_frame().await;
    session.keys("<C-space>").await;
    session
        .wait_for_screen("the prompt", |rows| {
            rows.iter().any(|row| row.trim_end().ends_with(['$', '#']))
        })
        .await;
    session.keys("echo 'a  b'<ret>").await;
    session
        .wait_for_screen("the output", |rows| {
            rows.iter().any(|row| row.trim() == "a  b")
        })
        .await;
    // the terminal's normal mode: its lines are a read-only text
    session.keys("<C-space>").await;
    session
        .wait_for_screen("the output", |rows| {
            rows.iter().any(|row| row.contains("a  b"))
        })
        .await;
    let focused = doc!(session.app.editor);
    assert!(focused.lines_of().is_some(), "the lines of the terminal");
    assert!(!focused.draws_whitespace());
    let area = {
        let (view, _) = current_ref!(session.app.editor);
        // (without the line under them, which has a `·` of its own)
        view.area.clip_bottom(1)
    };
    let rows = session.rows();
    for (y, text) in rows
        .iter()
        .enumerate()
        .take(area.bottom() as usize)
        .skip(area.y as usize)
    {
        let row: String = text
            .chars()
            .skip(area.x as usize)
            .take(area.width as usize)
            .collect();
        assert!(!row.contains(GLYPHS), "row {y}: {row:?}");
        assert!(
            !row.contains("\\n") && !row.contains("\\t"),
            "row {y}: {row:?}"
        );
    }
    // the output is drawn as it is
    assert!(on_screen(&session.rows(), "a  b"));
    session.keys("<C-space>").await;
    let _ = session.quits_on(":qa!<ret>").await;
}

// 8. Other screens do not go through the text renderer

/// The screen after `keys`, with whitespace rendering on or off.
async fn screen_after(text: &[u8], extension: &str, keys: &str, render: bool) -> Vec<String> {
    let mut page = Page::open_as(text, extension, |config| {
        config.editor.markdown_view = vortex_view::editor::MarkdownViewStartup::Never;
        config.editor.dashboard_background = vortex_view::editor::DashboardBackground::Off;
        if render {
            render_all(config);
        }
    })
    .await;
    page.keys(keys).await;
    page.session.run_for(Duration::from_millis(100)).await;
    let rows = page.session.rows();
    // (the status line shows the file's name, which differs)
    page.close().await;
    rows
}

fn without_chrome(rows: Vec<String>) -> Vec<String> {
    // the last two rows are the statusline and the message line
    let count = rows.len() - 2;
    rows.into_iter().take(count).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hex_view_draws_no_glyphs() {
    let text = b"a b\tc\nd  e\n";
    let off = screen_after(text, ".txt", ":hex<ret>", false).await;
    let on = screen_after(text, ".txt", ":hex<ret>", true).await;
    assert!(
        on_screen(&on, "00000000"),
        "the hex view is up:\n{}",
        on.join("\n")
    );
    assert_eq!(without_chrome(on), without_chrome(off));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rendered_markdown_view_draws_no_glyphs() {
    let text = b"# A title\n\nSome words  in a paragraph.\n\n- one item\n- two\titems\n";
    let off = screen_after(text, ".md", "V", false).await;
    let on = screen_after(text, ".md", "V", true).await;
    assert!(on_screen(&on, "A title"), "{}", on.join("\n"));
    assert_eq!(without_chrome(on), without_chrome(off));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dashboard_draws_no_glyphs() {
    async fn dashboard(render: bool) -> Vec<String> {
        let mut config = test_config();
        config.editor.dashboard = true.into();
        config.editor.dashboard_background = vortex_view::editor::DashboardBackground::Off;
        if render {
            render_all(&mut config);
        }
        let mut session = Session::with_config(config);
        session.first_frame().await;
        session
            .wait_for_screen("the dashboard", |rows| on_screen(rows, "Start typing"))
            .await;
        let rows = session.rows();
        let _ = session.quits_on(":qa!<ret>").await;
        rows
    }
    // (the dashboard moves with time: the glyphs are counted, not the whole screen)
    let count = |rows: Vec<String>| -> Vec<usize> {
        let text = without_chrome(rows).concat();
        GLYPHS
            .iter()
            .map(|glyph| text.matches(*glyph).count())
            .collect()
    };
    let on = count(dashboard(true).await);
    let off = count(dashboard(false).await);
    assert_eq!(on, off);
}

/// The one other place that goes through the text renderer: the preview of a picker.
#[tokio::test(flavor = "multi_thread")]
async fn a_pickers_preview_draws_the_glyphs_of_the_config() {
    // (the buffer has no space: what is drawn with `·` is the preview)
    let mut page = Page::open("x\n", render_all).await;
    page.session.widen().await;
    page.keys("<space>f").await;
    page.session
        .wait_for_screen("the preview with glyphs", |rows| {
            rows.iter().any(|row| row.contains('·'))
        })
        .await;
    page.keys("<esc>").await;
    page.close().await;
}

// Indent guides and tabs

/// A guide doesn't cover a tab's glyph: the glyph marks the level there. A guide still shows
/// where no tab is drawn.
#[tokio::test(flavor = "multi_thread")]
async fn an_indent_guide_leaves_a_shown_tab_whole() {
    let guides = |config: &mut Config| {
        config.editor.indent_guides.render = true;
        config.editor.indent_guides.character = '|';
    };
    let shown = Page::open("\t\tx\n    y\n", |config| {
        render_all(config);
        guides(config);
    })
    .await;
    assert_eq!(shown.body(0), "\\t  \\t  x\\n");
    // spaces are covered as before
    assert!(shown.body(1).starts_with("|···"), "{:?}", shown.body(1));
    shown.close().await;

    // tabs not shown: the guides are on them
    let hidden = Page::open("\t\tx\n", guides).await;
    assert_eq!(hidden.body(0), "|   |   x");
    hidden.close().await;
}
