use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tui::buffer::Buffer as Surface;
use vortex_codex::scan::ReadFile;
use vortex_view::editor::DashboardBackground;
use vortex_view::graphics::{Color, Rect};
use vortex_view::Theme;

use super::book::Book;
use super::draw::{self, Scene};
use super::*;
use crate::dashboard::render::{self, tests as dashboard, Model};

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A repository and how fast it is read.
struct Stage {
    files: Vec<ReadFile>,
    /// When the first file is read and when the last one is.
    reads: (u64, u64),
    /// When its Index can be drawn.
    ready: u64,
    from_dashboard: bool,
}

/// The files of a repository, in the order they are read.
fn files(count: usize) -> Vec<ReadFile> {
    let folders = [
        "src/account",
        "src/account/session",
        "src/server/http",
        "src/server/http/routes",
        "src/store",
        "src/ui/widgets",
    ];
    let names = [
        "mod.rs",
        "user.rs",
        "token.rs",
        "cache.rs",
        "router.rs",
        "handler.rs",
        "query.rs",
        "schema.rs",
        "pool.rs",
        "error.rs",
        "config.rs",
        "render.rs",
    ];
    (0..count)
        .map(|i| {
            let folder = folders[i * folders.len() / count.max(1)];
            let name = names[i % names.len()];
            let nth = i / names.len();
            let path = match nth {
                0 => format!("{folder}/{name}"),
                nth => format!("{folder}/{nth}_{name}"),
            };
            ReadFile::new(PathBuf::from(path), (i as u32 * 7919) % 1400 + 12)
        })
        .collect()
}

impl Stage {
    fn read(&self, at: u64) -> usize {
        let (from, to) = self.reads;
        let share = at.saturating_sub(from) as f64 / (to - from).max(1) as f64;
        (self.files.len() as f64 * share.min(1.0)) as usize
    }

    fn counted(&self, at: u64) -> usize {
        let since = at.saturating_sub(self.reads.1) as usize;
        since.min(self.files.len())
    }

    fn loading(&self, at: u64) -> Loading {
        let read = self.read(at);
        let found = at > self.reads.0;
        let counted = self.counted(at);
        Loading {
            files: match found {
                true => (read, Some(self.files.len())),
                false => (at as usize, None),
            },
            symbols: counted * 7,
            symbols_in: (at > self.reads.1).then_some((counted, self.files.len())),
            imports: (counted, counted * 5),
            waiting_for: None,
        }
    }

    /// The frame at `at`, after all the frames before it.
    fn frame(&self, theme: &Theme, size: (u16, u16), at: u64) -> Option<Surface> {
        let born = Instant::now();
        let mut book = Book::new(born);
        for frame in (0..=at * 3 / 50).map(|n| n * 50 / 3).chain([at]) {
            self.step(&mut book, size, frame);
        }
        self.draw(&book, theme, size, at)
    }

    fn step(&self, book: &mut Book, (width, height): (u16, u16), at: u64) {
        let read = self.read(at) + self.counted(at);
        let room = draw::room(Rect::new(0, 0, width, height));
        book.step(book.born + ms(at), read, at >= self.ready, room);
    }

    /// The frame of `book` at `at`, or `None` once it is over.
    fn draw(
        &self,
        book: &Book,
        theme: &Theme,
        (width, height): (u16, u16),
        at: u64,
    ) -> Option<Surface> {
        let area = Rect::new(0, 0, width, height);
        let born = book.born;
        let now = born + ms(at);
        if book.over(now) {
            return None;
        }
        let mut surface = Surface::empty(area);
        surface.set_style(area, theme.get("ui.background"));
        if at >= self.ready {
            index(theme, area, &mut surface);
        }
        let stats = dashboard::loaded(born - ms(5000));
        let hints = dashboard::hints();
        let timeline = Timeline::new(born - ms(5000), DashboardBackground::On);
        let spin = timeline.spin(&stats, now).unwrap();
        let grown = 1.0 - (1.0 - progress(born, GROW, now)).powi(2);
        let files = self.files.iter().take(self.counted(at));
        let counted: Vec<_> = files
            .map(|file| (file.path.clone(), file.lines() % 41))
            .collect();
        let scene = Scene {
            book,
            name: "vortex",
            loading: &self.loading(at),
            files: &self.files,
            counted: &counted,
            vortex: Some(match self.from_dashboard {
                true => (spin, f64::INFINITY),
                false => (spin, (1.0 + EDGE) * grown),
            }),
        };
        let model = Model {
            stats: &stats,
            timeline,
            dir: Path::new("/src/vortex"),
            hints: &hints,
            title: true,
            vortex_only: false,
            glitches: None,
        };
        let from = |surface: &mut Surface| render::render(&model, theme, area, surface, now);
        let from = self
            .from_dashboard
            .then_some(&from as &dyn Fn(&mut Surface));
        draw::draw(&scene, theme, area, &mut surface, now, from);
        Some(surface)
    }
}

/// An Index, as Codex would have it under the scene.
fn index(theme: &Theme, area: Rect, surface: &mut Surface) {
    let (text, dim) = (theme.get("ui.text"), theme.get("ui.text.inactive"));
    let columns = [0, area.width / 5, area.width * 11 / 20];
    surface.set_string(0, 0, "vortex  imports 12/1204", dim);
    let folders = [
        "vortex-term/",
        "vortex-core/",
        "vortex-view/",
        "vortex-codex/",
        "runtime/",
    ];
    surface.set_string(columns[0], 1, "■ vortex", text);
    for (column, width) in [
        (columns[1], columns[2] - columns[1] - 2),
        (columns[2], area.width - columns[2] - 1),
    ] {
        for (i, folder) in folders.iter().enumerate() {
            let y = 1 + i as u16 * 4;
            if y + 4 >= area.height - 2 {
                break;
            }
            let line = "─".repeat(width as usize - 2);
            let (left, right) = if i == 0 {
                ('┌', '┐')
            } else {
                ('├', '┤')
            };
            surface.set_string(column, y, &format!("{left}{line}{right}"), dim);
            surface.set_string(column + 2, y, &format!(" {} {folder} ", i + 1), text);
            for y in y + 1..y + 4 {
                surface.set_string(column, y, "│", dim);
                surface.set_string(column + width - 1, y, "│", dim);
            }
            surface.set_string(
                column + 2,
                y + 1,
                &format!("{} loc", 90_000 / (i + 1)),
                text,
            );
            surface.set_string(column + 2, y + 2, "12 folders, 40 files", dim);
        }
    }
    let status = theme.get("ui.statusline");
    surface.set_style(Rect::new(0, area.height - 1, area.width, 1), status);
    surface.set_string(1, area.height - 1, "NOR   codex vortex", status);
}

/// Compares with `snapshots/<name>.txt`, or writes it with `UPDATE_SNAPSHOTS=1`.
fn snapshot(name: &str, drawn: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/codex/opening/snapshots")
        .join(format!("{name}.txt"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, drawn).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == drawn,
        "{name} differs from {}, run with UPDATE_SNAPSHOTS=1 to update it:\n{drawn}",
        path.display()
    );
}

fn theme(name: &str) -> Theme {
    vortex_view::theme::Loader::new(&[]).load(name).unwrap()
}

fn stage(ready: u64, from_dashboard: bool) -> Stage {
    Stage {
        files: files(1204),
        reads: (60, ready * 9 / 10),
        ready,
        from_dashboard,
    }
}

/// The moments of the scene, each with when its Index can be drawn.
const MOMENTS: [(u64, u64, &str); 8] = [
    (150, 300, "the text dissolves"),
    (350, 300, "the vortex gathers"),
    (650, 300, "the emblem"),
    (830, 300, "the closed cover with the name"),
    (1000, 300, "the cover opens"),
    (2500, 2900, "pages turn, a slow repository"),
    (1200, 300, "the last page begins"),
    (1420, 300, "the last page is nearly down"),
];

const SIZES: [(u16, u16); 3] = [(80, 24), (100, 30), (160, 50)];

fn scene_text(theme: &Theme, size: (u16, u16)) -> String {
    let mut out = String::new();
    for (at, ready, what) in MOMENTS {
        let surface = stage(ready, true).frame(theme, size, at);
        let surface = surface.expect("the scene goes on");
        out.push_str(&format!("── {at} ms: {what}\n"));
        out.push_str(&dashboard::text(&surface));
    }
    out
}

#[test]
fn the_moments_of_the_scene_in_blocks() {
    let default = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    let mono = theme(vortex_view::theme::MONO_THEME_NAME);
    for size in SIZES {
        let drawn = scene_text(&default, size);
        // the same characters, the colours differ
        assert_eq!(drawn, scene_text(&mono, size), "{size:?}");
        snapshot(&format!("blocks-{}x{}", size.0, size.1), &drawn);
    }
}

#[test]
fn the_moments_of_the_scene_in_ascii() {
    let phosphor = theme(vortex_view::theme::PHOSPHOR_THEME_NAME);
    for size in SIZES {
        let drawn = scene_text(&phosphor, size);
        snapshot(&format!("ascii-{}x{}", size.0, size.1), &drawn);
    }
}

/// How far `color` is from the shades between `bg`, `red` and `white`.
fn off_shades(color: Color, bg: Color, red: Color, white: Color) -> f64 {
    let rgb = |color| match color {
        Color::Rgb(r, g, b) => [r as f64, g as f64, b as f64],
        other => panic!("{other:?}"),
    };
    let from = |color| {
        let (c, o) = (rgb(color), rgb(bg));
        [c[0] - o[0], c[1] - o[1], c[2] - o[2]]
    };
    let (c, r, w) = (from(color), from(red), from(white));
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // the nearest point of the plane through the three
    let det = dot(r, r) * dot(w, w) - dot(r, w) * dot(r, w);
    let a = (dot(c, r) * dot(w, w) - dot(c, w) * dot(r, w)) / det;
    let b = (dot(c, w) * dot(r, r) - dot(c, r) * dot(r, w)) / det;
    let off = [0, 1, 2].map(|i| c[i] - a * r[i] - b * w[i]);
    dot(off, off).sqrt()
}

/// The colour of the scene's frames that is farthest from red, white and the background.
fn worst_colour(theme: &Theme, red: Color, size: (u16, u16)) -> (f64, String) {
    let bg = theme.get("ui.background").bg.unwrap();
    let white = Color::Rgb(255, 255, 255);
    let mut worst = (0.0, String::new());
    for from_dashboard in [false, true] {
        // the dashboard's own text has colours of its own until it is gone
        let first = if from_dashboard { 300 } else { 0 };
        for at in (first..1500).step_by(50) {
            let surface = stage(300, from_dashboard).frame(theme, size, at).unwrap();
            for y in 0..size.1 {
                for x in 0..size.0 {
                    let cell = &surface[(x, y)];
                    for color in [cell.fg, cell.bg] {
                        if !matches!(color, Color::Rgb(..)) {
                            continue;
                        }
                        let off = off_shades(color, bg, red, white);
                        if off > worst.0 {
                            let symbol = cell.symbol.as_str();
                            let at = format!("{at} ms ({x},{y}) {symbol:?} {color:?}");
                            worst = (off, at);
                        }
                    }
                }
            }
        }
    }
    worst
}

#[test]
fn the_mono_theme_has_no_purple_in_the_scene() {
    let mono = theme(vortex_view::theme::MONO_THEME_NAME);
    let red = mono.get("ui.dashboard.logo").fg.unwrap();
    let (off, at) = worst_colour(&mono, red, (100, 30));
    assert!(off < 8.0, "{off}: {at}");
    // (the check sees purple: the default theme has it)
    let default = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    assert!(worst_colour(&default, red, (100, 30)).0 > 20.0);
}

/// Steps a new book every `every` ms until `until`, ready from `ready` on; `read` says what was
/// read by a time.
fn book(every: u64, until: u64, ready: u64, read: impl Fn(u64) -> usize) -> Book {
    let mut book = Book::new(Instant::now());
    for at in (0..=until).step_by(every as usize) {
        book.step(book.born + ms(at), read(at), at >= ready, 10);
    }
    book
}

#[test]
fn a_repository_read_at_once_lasts_until_the_last_page_lies() {
    let book = book(10, 2000, 0, |_| 100);
    let end = book::LAST_PAGE + book::LAST;
    assert_eq!(book.last(book.born + book::LAST_PAGE), Some(0.0));
    assert!(!book.over(book.born + end - ms(1)));
    assert!(book.over(book.born + end));
}

#[test]
fn the_last_page_starts_at_the_first_frame_that_is_ready() {
    let waiting = book(50, 1950, 2000, |_| 0);
    assert_eq!(waiting.last(waiting.born + ms(1950)), None);
    assert!(!waiting.over(waiting.born + ms(60_000)));
    // ready at 1730, seen by the frame of 1750
    let ready = book(50, 2400, 1730, |_| 0);
    assert_eq!(ready.last(ready.born + ms(1750)), Some(0.0));
    assert!(ready.over(ready.born + ms(1750) + book::LAST));
}

#[test]
fn late_frames_do_not_stretch_the_scene() {
    let book = book(300, 1200, 0, |_| 0);
    let last = book.last(book.born + ms(1200)).expect("the last page");
    assert!((last - 100.0 / 420.0).abs() < 1e-6, "{last}");
    assert!(book.over(book.born + book::LAST_PAGE + book::LAST));
}

#[test]
fn a_page_turns_only_for_what_was_read_since() {
    assert!(book(10, 3000, u64::MAX, |_| 0).turns().is_empty());
    assert_eq!(book(10, 3000, u64::MAX, |_| 5).turns().len(), 1);
    let twice = book(10, 3000, u64::MAX, |at| if at < 2000 { 5 } else { 9 });
    let at: Vec<_> = twice.turns().iter().map(|t| t.at - twice.born).collect();
    assert_eq!(at, [book::FIRST_PAGE, ms(2000)]);
}

#[test]
fn pages_keep_their_distance() {
    let book = book(10, 3000, u64::MAX, |at| at as usize);
    let turns = book.turns();
    assert!(turns.len() > 5);
    assert_eq!(turns[0].at, book.born + book::FIRST_PAGE);
    for pair in turns.windows(2) {
        assert!(pair[1].at - pair[0].at >= book::GAP);
    }
}

#[test]
fn a_book_needs_56_by_16() {
    assert!(draw::fits(Rect::new(0, 0, 56, 16)));
    assert!(!draw::fits(Rect::new(0, 0, 55, 16)));
    assert!(!draw::fits(Rect::new(0, 0, 56, 15)));
}

#[test]
fn every_size_a_book_fits_in_can_be_drawn() {
    let themes = [
        theme(vortex_view::theme::DEFAULT_THEME_NAME),
        theme(vortex_view::theme::PHOSPHOR_THEME_NAME),
    ];
    let stage = stage(1000, true);
    let widths = (56..=200).step_by(13).chain([57, 200]);
    for (i, width) in widths.enumerate() {
        for height in (16..=60).step_by(7).chain([17, 60]) {
            for at in [0, 200, 500, 700, 860, 960, 1050, 1150, 1300, 1450] {
                stage.frame(&themes[i % 2], (width, height), at);
            }
        }
    }
}

#[test]
fn a_window_resized_in_the_middle_of_the_scene_can_be_drawn() {
    let theme = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    let stage = stage(1500, true);
    let sizes = [(100, 30), (56, 16), (200, 60), (57, 41), (160, 17)];
    let mut book = Book::new(Instant::now());
    for (frame, at) in (0..2000).step_by(16).enumerate() {
        let size = sizes[frame / 3 % sizes.len()];
        stage.step(&mut book, size, at);
        stage.draw(&book, &theme, size, at);
    }
    assert!(book.over(book.born + ms(2000)));
}

fn plain_screen(loading: &Loading, theme: &Theme, width: u16) -> String {
    let area = Rect::new(0, 0, width, 6);
    let mut surface = Surface::empty(area);
    plain::draw(loading, theme, area, &mut surface);
    dashboard::text(&surface)
}

fn plain_states() -> [(&'static str, Loading); 5] {
    let walking = Loading {
        files: (312, None),
        ..Loading::default()
    };
    let reading = Loading {
        files: (450, Some(9870)),
        ..Loading::default()
    };
    let counting = Loading {
        files: (9870, Some(9870)),
        symbols: 15_300,
        symbols_in: Some((4935, 9870)),
        imports: (0, 4210),
        waiting_for: None,
    };
    let resolving = Loading {
        symbols: 61_204,
        symbols_in: Some((9870, 9870)),
        imports: (2114, 9870),
        ..counting.clone()
    };
    let server = Loading {
        waiting_for: Some("rust-analyzer is loading the workspace".into()),
        ..resolving.clone()
    };
    [
        ("the walk is not finished", walking),
        ("files are read", reading),
        ("symbols are counted", counting),
        ("everything is known", resolving),
        ("a server is not ready", server),
    ]
}

#[test]
fn the_plain_screen() {
    let default = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    let phosphor = theme(vortex_view::theme::PHOSPHOR_THEME_NAME);
    let mut drawn = String::new();
    for (name, theme, width) in [
        ("80", &default, 80),
        ("24", &default, 24),
        ("phosphor", &phosphor, 80),
    ] {
        for (what, loading) in plain_states() {
            let screen = plain_screen(&loading, theme, width);
            if name == "phosphor" {
                assert!(screen.is_ascii(), "{screen}");
            }
            drawn.push_str(&format!("── {name}: {what}\n{screen}"));
        }
    }
    snapshot("plain", &drawn);
}

#[test]
fn a_bar_shows_only_where_the_end_is_known() {
    let default = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    let states = plain_states();
    let bars = |i: usize| {
        let screen = plain_screen(&states[i].1, &default, 80);
        let lines = screen.lines().filter(|line| !line.is_empty()).take(3);
        lines
            .map(|line| line.contains('━') || line.contains('─'))
            .collect::<Vec<_>>()
    };
    assert_eq!(bars(0), [false, false, false]);
    assert_eq!(bars(1), [true, false, false]);
    assert_eq!(bars(2), [true, true, false]);
    assert_eq!(bars(3), [true, true, true]);
    assert!(plain_screen(&states[3].1, &default, 80).contains("2,114 of 9,870"));
}

#[test]
fn a_narrow_window_does_not_cut_a_number() {
    let default = theme(vortex_view::theme::DEFAULT_THEME_NAME);
    let screen = plain_screen(&plain_states()[3].1, &default, 24);
    assert!(screen.contains("2,114"), "{screen}");
    assert!(!screen.contains("9,87\n"), "{screen}");
}

/// Writes the scene to `$PREVIEW_DIR/sheet.html`, the frames beside one another:
/// `PREVIEW_DIR=/tmp/p cargo test -p vortex-term opening::tests::preview -- --ignored`.
/// `PREVIEW_THEME`, `PREVIEW_SIZE` and `PREVIEW_TIMES` (in milliseconds) as the dashboard's
/// preview; `PREVIEW_READY` is when the Index can be drawn, `PREVIEW_MODE=codex` the scene of
/// `vx --codex`, without a dashboard.
#[test]
#[ignore]
fn preview() {
    let Some(dir) = std::env::var_os("PREVIEW_DIR").map(PathBuf::from) else {
        return;
    };
    let set = |name: &str| std::env::var(name).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../runtime");
    let loader = vortex_view::theme::Loader::new(&[runtime]);
    let theme = match set("PREVIEW_THEME") {
        Some(name) => loader.load(&name).unwrap(),
        None => loader.default(),
    };
    let size = set("PREVIEW_SIZE").unwrap_or("100x30".into());
    let (width, height) = size.split_once('x').unwrap();
    let size = (width.parse().unwrap(), height.parse().unwrap());
    let ready = set("PREVIEW_READY").map_or(300, |ready| ready.parse().unwrap());
    let times = set("PREVIEW_TIMES").unwrap_or("0,150,300,450,600,750,900,1050,1200,1350".into());
    let stage = Stage {
        files: files(1204),
        reads: (60, ready * 9 / 10),
        ready,
        from_dashboard: set("PREVIEW_MODE").as_deref() != Some("codex"),
    };
    let mut sheet = String::from(
        "<meta charset=utf-8><div style='display:flex;flex-wrap:wrap;background:#555;gap:6px'>",
    );
    for time in times.split(',') {
        let at = time.parse().unwrap();
        if let Some(surface) = stage.frame(&theme, size, at) {
            let html = dashboard::html(&surface);
            sheet.push_str(&format!("<div><b>{at} ms</b>{html}</div>"));
        }
    }
    std::fs::write(dir.join("sheet.html"), sheet).unwrap();
}
