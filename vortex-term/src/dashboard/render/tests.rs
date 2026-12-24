use super::*;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;
use vortex_vcs::summary::{
    Changes, Commit, Dated, Head, InProgress, Operation, Remote, Upstream, Worktree,
};
use vortex_view::editor::DashboardBackground;

/// The text of a buffer, one line per row, without trailing spaces.
pub fn text(buffer: &Surface) -> String {
    let area = buffer.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        let mut line = String::new();
        for x in area.left()..area.right() {
            line.push_str(buffer[(x, y)].symbol.as_str());
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

pub fn hints() -> Hints {
    Hints {
        files: Some("space f".into()),
        tree: Some("space e".into()),
        history: Some("space l".into()),
        worktrees: Some(":wt".into()),
        watch: Some(":watch".into()),
        codex: Some(":codex".into()),
        quit: Some(":q".into()),
    }
}

/// The stats of a repository, all loaded at `at`.
pub fn loaded(at: Instant) -> Stats {
    let stats = Stats {
        git: true,
        ..Stats::default()
    };
    stats.work_dir.set_at(Ok(PathBuf::from("/src/vortex")), at);
    stats.head.set_at(
        Ok(Head {
            branch: Some("dashboard".into()),
            commit: Some(Commit {
                short_id: "3768ea4".into(),
                summary: "feat: remove microslop support and fix CI (#27)".into(),
            }),
        }),
        at,
    );
    stats.remote.set_at(
        Ok(Some(Remote {
            name: "origin".into(),
            url: "https://github.com/vzio/vortex".into(),
        })),
        at,
    );
    stats.upstream.set_at(
        Ok(Some(Upstream {
            name: Some("origin/main".into()),
            ahead: 3,
        })),
        at,
    );
    stats.changes.set_at(
        Ok(Changes {
            staged: 2,
            unstaged: 5,
            untracked: 1,
        }),
        at,
    );
    stats.in_progress.set_at(
        Ok(Some(InProgress {
            operation: Operation::Rebase,
            conflicted: 2,
        })),
        at,
    );
    stats.worktrees.set_at(
        Ok(vec![Dated {
            worktree: Worktree {
                path: PathBuf::from("/src/vortex-review"),
                branch: Some("review".into()),
                short_id: Some("8b83cad".into()),
                git_dir: PathBuf::from("/src/vortex/.git/worktrees/vortex-review"),
                missing: false,
            },
            modified: None,
        }]),
        at,
    );
    {
        let mut counts = stats.languages.lock().unwrap();
        counts.files = Some(1200);
        counts.done = 1200;
        counts.finished = true;
        for (language, lines) in [
            ("rust", 48210),
            ("markdown", 3377),
            ("toml", 1904),
            ("tsq", 12650),
            ("other", 2210),
        ] {
            counts.lines.insert(language.into(), lines);
        }
    }
    stats.languages_done.set_at(Ok(()), at);
    stats
}

pub fn draw(stats: &Stats, width: u16, height: u16, born: Instant, now: Instant) -> String {
    draw_with(
        stats,
        width,
        height,
        Timeline::new(born, DashboardBackground::Off),
        now,
    )
}

pub fn draw_with(
    stats: &Stats,
    width: u16,
    height: u16,
    timeline: Timeline,
    now: Instant,
) -> String {
    text(&surface(stats, width, height, timeline, now))
}

pub fn surface(
    stats: &Stats,
    width: u16,
    height: u16,
    timeline: Timeline,
    now: Instant,
) -> Surface {
    surface_titled(stats, width, height, timeline, now, true)
}

/// [`surface`], with the title shown or not.
pub fn surface_titled(
    stats: &Stats,
    width: u16,
    height: u16,
    timeline: Timeline,
    now: Instant,
    title: bool,
) -> Surface {
    let theme = vortex_view::theme::Loader::new(&[]).default();
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Surface::empty(area);
    let hints = hints();
    let model = Model {
        stats,
        timeline,
        dir: Path::new("/src/vortex"),
        hints: &hints,
        title,
        vortex_only: false,
        glitches: None,
    };
    render(&model, &theme, area, &mut buffer, now);
    buffer
}

/// Compares the drawing with `snapshots/<name>.txt`, or writes it there with
/// `UPDATE_SNAPSHOTS=1`.
fn snapshot(name: &str, drawn: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/dashboard/snapshots")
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

/// Long after everything arrived: nothing moves.
fn settled(born: Instant) -> Instant {
    born + Duration::from_secs(8)
}

/// The stats still loading (the shimmer frozen at one frame), the title still `VX`.
fn loading_time(born: Instant) -> Instant {
    born + Duration::from_millis(830)
}

fn timeline(born: Instant, background: DashboardBackground) -> Timeline {
    Timeline::new(born, background)
}

const SIZES: [(u16, u16); 4] = [(160, 50), (100, 44), (60, 24), (120, 40)];
const MODES: [DashboardBackground; 3] = [
    DashboardBackground::On,
    DashboardBackground::Settle,
    DashboardBackground::Static,
];

fn is_blank(surface: &Surface, x: u16, y: u16) -> bool {
    surface[(x, y)].symbol.trim().is_empty()
}

/// The cells the vortex drew: those that differ from the same frame without a vortex.
fn vortex_cells(with: &Surface, without: &Surface) -> Vec<(u16, u16)> {
    let area = with.area;
    let mut cells = Vec::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if with[(x, y)].symbol != without[(x, y)].symbol {
                cells.push((x, y));
            }
        }
    }
    cells
}

/// [`surface_titled`] with a theme, and the glitches of a run when given.
fn surface_themed(
    theme: &Theme,
    stats: &Stats,
    (width, height): (u16, u16),
    timeline: Timeline,
    now: Instant,
    glitches: Option<&RefCell<Glitches>>,
) -> Surface {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Surface::empty(area);
    let hints = hints();
    let model = Model {
        stats,
        timeline,
        dir: Path::new("/src/vortex"),
        hints: &hints,
        title: true,
        vortex_only: false,
        glitches,
    };
    render(&model, theme, area, &mut buffer, now);
    buffer
}

/// The mono theme's syntax is one grey: the languages take the colors it sets in turn, and
/// the vortex fades from the title's red at the eye into the background's black at the rim.
#[test]
fn the_mono_theme_colors_the_languages_and_the_vortex_red() {
    let loader = vortex_view::theme::Loader::new(&[]);
    let mono = loader.load(vortex_view::theme::MONO_THEME_NAME).unwrap();
    let styles = Styles::new(&mono);
    assert_eq!(styles.palette.len(), 5);
    for pair in styles.palette.windows(2) {
        assert_ne!(pair[0].fg, pair[1].fg);
    }
    let red = mono.get("ui.dashboard.logo").fg;
    assert_eq!(styles.logo.fg, red);
    assert_eq!(styles.vortex.gradient.first().copied(), red);
    assert_eq!(
        styles.vortex.gradient.last().copied(),
        mono.get("ui.background").bg
    );
    // a theme without them still takes the languages' colors from its syntax
    let vortex = loader.load(vortex_view::theme::DEFAULT_THEME_NAME).unwrap();
    let styles = Styles::new(&vortex);
    assert_eq!(styles.palette[0].fg, vortex.get(PALETTE[0]).fg);
}

fn phosphor() -> Theme {
    vortex_view::theme::Loader::new(&[])
        .load(vortex_view::theme::PHOSPHOR_THEME_NAME)
        .unwrap()
}

/// A theme inheriting the default one with the given `[effects]` lines, in a temp dir.
fn themed(effects: &str) -> Theme {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("themes")).unwrap();
    std::fs::write(
        dir.path().join("themes/glitchy.toml"),
        format!("inherits = \"vortex\"\n[effects]\n{effects}\n"),
    )
    .unwrap();
    vortex_view::theme::Loader::new(&[dir.path().to_path_buf()])
        .load("glitchy")
        .unwrap()
}

#[test]
fn the_runes_logo_settled() {
    let born = Instant::now();
    let stats = loaded(born);
    let drawn = draw(&stats, 160, 50, born, settled(born));
    assert!(drawn.contains("▀█      █▀     ▄██▄"), "{drawn}");
    snapshot("runes-160", &drawn);
}

#[test]
fn the_phosphor_theme_draws_the_classic_logo_and_an_ascii_vortex() {
    let born = Instant::now();
    let stats = loaded(born);
    let theme = phosphor();
    let effects = theme.effects();
    assert_eq!(
        effects.dashboard_logo,
        vortex_view::theme::DashboardLogo::Classic
    );
    assert_eq!(
        effects.dashboard_charset,
        vortex_view::theme::DashboardCharset::Ascii
    );
    let now = settled(born);
    let off = surface_themed(
        &theme,
        &stats,
        (160, 50),
        timeline(born, DashboardBackground::Off),
        now,
        None,
    );
    let off_text = text(&off);
    assert!(off_text.contains("██╗   ██╗ ██████╗ ██████╗ ████████╗███████╗██╗  ██╗"));
    snapshot("classic-160", &off_text);

    let still = surface_themed(
        &theme,
        &stats,
        (160, 50),
        timeline(born, DashboardBackground::Static),
        now,
        None,
    );
    let still_text = text(&still);
    snapshot("ascii-static-160", &still_text);
    assert!(
        !still_text.chars().any(|c| "░▒▓".contains(c)),
        "{still_text}"
    );
    // `·` is also the panels' separator (`2 staged · 5 unstaged`): as many as without a vortex
    let dots = |text: &str| text.chars().filter(|&c| c == '·').count();
    assert_eq!(dots(&still_text), dots(&off_text));
    // the same blocks as without the vortex, in the same places: the title's
    let blocks = |surface: &Surface| -> Vec<(u16, u16)> {
        vortex_cells(surface, &Surface::empty(surface.area))
            .into_iter()
            .filter(|&(x, y)| surface[(x, y)].symbol.as_str() == "█")
            .collect()
    };
    assert!(!blocks(&off).is_empty());
    assert_eq!(blocks(&still), blocks(&off));
    // everything the vortex drew is in the ascii ramp
    let changed = vortex_cells(&still, &off);
    assert!(changed.len() > 500);
    for (x, y) in changed {
        let c = still[(x, y)].symbol.chars().next().unwrap();
        assert!(
            super::super::charset::ASCII.contains(&c),
            "{c:?} at {x},{y}"
        );
    }
}

#[test]
fn the_logo_glitches_only_over_the_title() {
    let born = Instant::now();
    let stats = loaded(born);
    let theme = themed("glitch-logo = 10.0");
    assert_eq!(theme.effects().glitch_logo, 10.0);
    let still = timeline(born, DashboardBackground::Static);
    let glitches = RefCell::new(Glitches::default());
    let mut differing: Vec<(u16, u16)> = Vec::new();
    for k in 0..40 {
        let now = settled(born) + Duration::from_millis(k * 50);
        let plain = surface_themed(&theme, &stats, (160, 50), still, now, None);
        let glitched = surface_themed(&theme, &stats, (160, 50), still, now, Some(&glitches));
        for (x, y) in vortex_cells(&glitched, &plain) {
            let was = plain[(x, y)].symbol.chars().next().unwrap();
            let now = glitched[(x, y)].symbol.chars().next().unwrap();
            assert!("▀▄█".contains(was), "{was:?} at {x},{y} was not a letter");
            assert!(glitch::CHARS.contains(&(now as u8)), "{now:?}");
            differing.push((x, y));
        }
    }
    assert!(differing.len() > 20, "{}", differing.len());
    // all within the rows of the title
    let top = differing.iter().map(|&(_, y)| y).min().unwrap();
    let bottom = differing.iter().map(|&(_, y)| y).max().unwrap();
    assert!(bottom - top < title::RUNES.height(), "{top}..{bottom}");
    assert!(glitches.borrow().logo.get().is_some());
    assert!(glitches.borrow().background.get().is_none());
}

#[test]
fn a_theme_without_effects_draws_no_glitch() {
    let born = Instant::now();
    let stats = loaded(born);
    let theme = vortex_view::theme::Loader::new(&[]).default();
    let glitches = RefCell::new(Glitches::default());
    for mode in [DashboardBackground::Static, DashboardBackground::Off] {
        for k in 0..10 {
            let now = settled(born) + Duration::from_millis(k * 70);
            let plain = surface_themed(&theme, &stats, (160, 50), timeline(born, mode), now, None);
            let with = surface_themed(
                &theme,
                &stats,
                (160, 50),
                timeline(born, mode),
                now,
                Some(&glitches),
            );
            assert_eq!(with, plain, "{mode:?} frame {k}");
        }
    }
    assert!(glitches.borrow().logo.get().is_none());
    assert!(glitches.borrow().background.get().is_none());
}

#[test]
fn the_background_glitches_over_the_vortex_and_never_the_panels() {
    let born = Instant::now();
    let stats = loaded(born);
    let theme = themed("glitch-background = 10.0");
    let still = timeline(born, DashboardBackground::Static);
    let off = surface_themed(
        &theme,
        &stats,
        (160, 50),
        timeline(born, DashboardBackground::Off),
        settled(born),
        None,
    );
    let glitches = RefCell::new(Glitches::default());
    let mut changes = 0;
    let mut seen = std::collections::HashSet::<char>::new();
    for k in 0..30 {
        let now = settled(born) + Duration::from_millis(k * 50);
        let plain = surface_themed(&theme, &stats, (160, 50), still, now, None);
        let glitched = surface_themed(&theme, &stats, (160, 50), still, now, Some(&glitches));
        let vortex: std::collections::HashSet<_> = vortex_cells(&plain, &off).into_iter().collect();
        assert!(vortex.len() > 500);
        for (x, y) in vortex_cells(&glitched, &plain) {
            assert!(
                vortex.contains(&(x, y)),
                "glitch outside the vortex at {x},{y}"
            );
            let c = glitched[(x, y)].symbol.chars().next().unwrap();
            assert!(glitch::CHARS.contains(&(c as u8)), "{c:?}");
            changes += 1;
            seen.insert(c);
        }
        // the panels and the title are as without the glitch
        for y in 0..50 {
            for x in 0..160 {
                if !vortex.contains(&(x, y)) {
                    assert_eq!(glitched[(x, y)].symbol, plain[(x, y)].symbol, "{x},{y}");
                }
            }
        }
    }
    assert!(changes > 100, "{changes}");
    assert!(seen.len() > 5);
    assert!(glitches.borrow().background.get().is_some());
    assert!(glitches.borrow().logo.get().is_none());
}

#[test]
fn the_vortex_never_draws_on_the_panels() {
    let born = Instant::now();
    let stats = loaded(born);
    for (width, height) in SIZES {
        for mode in MODES {
            let mut t = 0;
            while t < 8000 {
                let now = born + Duration::from_millis(t);
                t += 97;
                let without = surface(
                    &stats,
                    width,
                    height,
                    timeline(born, DashboardBackground::Off),
                    now,
                );
                let with = surface(&stats, width, height, timeline(born, mode), now);
                // a panel is the margin of 2 columns and 1 row around the text of a part: the
                // text is all there, and nothing else is in the margin
                for y in 0..height {
                    for x in 0..width {
                        if is_blank(&without, x, y) {
                            continue;
                        }
                        assert_eq!(
                            with[(x, y)].symbol,
                            without[(x, y)].symbol,
                            "{mode:?} {width}x{height} at {}ms: text lost at {x},{y}:\n{}",
                            t - 97,
                            text(&with)
                        );
                        for ty in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                            for tx in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                                assert_eq!(
                                    with[(tx, ty)].symbol,
                                    without[(tx, ty)].symbol,
                                    "{mode:?} {width}x{height} at {}ms: the vortex at \
                                         {tx},{ty} is next to the text at {x},{y}:\n{}",
                                    t - 97,
                                    text(&with)
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_vortex_is_drawn_in_the_modes_that_have_one() {
    let born = Instant::now();
    let stats = loaded(born);
    let now = settled(born);
    let off = surface(
        &stats,
        160,
        50,
        timeline(born, DashboardBackground::Off),
        now,
    );
    for mode in [DashboardBackground::On, DashboardBackground::Static] {
        let with = surface(&stats, 160, 50, timeline(born, mode), now);
        assert!(vortex_cells(&with, &off).len() > 100, "{mode:?}");
    }
}

#[test]
fn the_off_mode_draws_no_shades_once_the_title_is_open() {
    let born = Instant::now();
    let stats = loaded(born);
    let open = born + super::super::timeline::MIN_LOADING + super::super::timeline::TITLE;
    for (width, height) in SIZES {
        let mut t = open;
        while t < born + Duration::from_secs(8) {
            let drawn = surface(
                &stats,
                width,
                height,
                timeline(born, DashboardBackground::Off),
                t,
            );
            let shades = text(&drawn).chars().filter(|c| "░▒▓".contains(*c)).count();
            assert_eq!(shades, 0, "{width}x{height}:\n{}", text(&drawn));
            t += Duration::from_millis(397);
        }
    }
}

#[test]
fn a_small_window_draws_no_vortex() {
    let born = Instant::now();
    let stats = loaded(born);
    for mode in MODES {
        for t in (0..8000).step_by(331) {
            let now = born + Duration::from_millis(t);
            let off = surface(
                &stats,
                40,
                12,
                timeline(born, DashboardBackground::Off),
                now,
            );
            let with = surface(&stats, 40, 12, timeline(born, mode), now);
            assert_eq!(text(&with), text(&off), "{mode:?} at {t}ms");
        }
    }
}

#[test]
fn without_the_title_its_block_is_gone() {
    let born = Instant::now();
    let stats = loaded(born + Duration::from_millis(300));
    let now = settled(born);
    let draw = |width, height, title| {
        let off = timeline(born, DashboardBackground::Off);
        text(&surface_titled(&stats, width, height, off, now, title))
    };
    let titled = draw(100, 44, true);
    let untitled = draw(100, 44, false);
    assert!(titled.contains("██▀▀▄▄") && titled.contains(title::CREDIT));
    assert!(
        !untitled.contains('█') && !untitled.contains('▀'),
        "{untitled}"
    );
    assert!(!untitled.contains(title::CREDIT), "{untitled}");
    let row = |drawn: &str, text: &str| drawn.lines().position(|line| line.contains(text));
    // the rows of the title are gone, so what was under it moves up
    assert!(row(&untitled, "PROJECT") < row(&titled, "PROJECT"));
    // and a short window keeps what the title would have pushed out
    let shows = |height, title, text| draw(100, height, title).contains(text);
    for height in 10..44 {
        if shows(height, true, "LANGUAGES") {
            assert!(shows(height, false, "LANGUAGES"), "{height} rows");
        }
    }
    assert!((10..44).any(|h| !shows(h, true, "LANGUAGES") && shows(h, false, "LANGUAGES")));
    snapshot(
        "no-title-100",
        &text(&surface_titled(
            &stats,
            100,
            44,
            timeline(born, DashboardBackground::Static),
            now,
            false,
        )),
    );
}

/// `:vortex`: the vortex and the logo on its panel, nothing else.
fn vortex_only(title: bool, width: u16, height: u16) -> String {
    let born = Instant::now();
    let stats = loaded(born + Duration::from_millis(300));
    let theme = vortex_view::theme::Loader::new(&[]).default();
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Surface::empty(area);
    let hints = hints();
    let model = Model {
        stats: &stats,
        timeline: timeline(born, DashboardBackground::Static),
        dir: Path::new("/src/vortex"),
        hints: &hints,
        title,
        vortex_only: true,
        glitches: None,
    };
    render(&model, &theme, area, &mut buffer, settled(born));
    text(&buffer)
}

#[test]
fn the_vortex_alone_keeps_the_logo_unless_the_title_is_off() {
    let titled = vortex_only(true, 160, 50);
    assert!(titled.contains("██▀▀▄▄"), "{titled}");
    // the logo on its panel, centered, with no credit line, stats or actions
    let row = titled
        .lines()
        .position(|line| line.contains("██▀▀▄▄"))
        .unwrap();
    assert!((20..=25).contains(&row), "row {row}");
    let line = titled.lines().nth(row).unwrap();
    let left = line.find("▀█      █▀").unwrap();
    assert!(line[..left].ends_with("  "), "no panel margin: {line}");
    for gone in [title::CREDIT, "PROJECT", "Start typing"] {
        assert!(!titled.contains(gone), "{gone}");
    }
    let untitled = vortex_only(false, 160, 50);
    assert!(!untitled.contains('▀'), "{untitled}");
    // a narrow window takes a smaller title
    let narrow = vortex_only(true, 60, 20);
    assert!(
        !narrow.contains("██▀▀▄▄") && narrow.contains("┏━┓"),
        "{narrow}"
    );
}

#[test]
fn the_first_frame_has_the_title_as_vx() {
    let born = Instant::now();
    let stats = loaded(born);
    let drawn = surface(
        &stats,
        160,
        50,
        timeline(born, DashboardBackground::Off),
        born,
    );
    let cells = title::RUNES.cells(0.0);
    let open = title::RUNES.cells(1.0);
    assert!(!cells.is_empty() && cells.len() < open.len());
    let left = (160 - title::RUNES.width()) / 2;
    let rows = title::RUNES.height();
    // some row puts the title there, and nothing else is in its box
    let found = (0..50 - rows).any(|top| {
        let drawn_cells = cells
            .iter()
            .all(|cell| drawn[(left + cell.x, top + cell.y)].symbol.as_str() == cell.c.to_string());
        let used = (top..top + rows)
            .flat_map(|y| (left..left + title::RUNES.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| !is_blank(&drawn, x, y))
            .count();
        drawn_cells && used == cells.len()
    });
    assert!(found, "no VX on:\n{}", text(&drawn));
}

#[test]
fn a_still_vortex() {
    let born = Instant::now();
    let stats = loaded(born);
    let still = timeline(born, DashboardBackground::Static);
    snapshot(
        "static-160",
        &draw_with(&stats, 160, 50, still, settled(born)),
    );
    snapshot(
        "static-100",
        &draw_with(&stats, 100, 44, still, settled(born)),
    );
}

#[test]
fn no_vortex() {
    let born = Instant::now();
    let stats = loaded(born);
    snapshot("off-160", &draw(&stats, 160, 44, born, settled(born)));
    snapshot("off-100", &draw(&stats, 100, 44, born, settled(born)));
}

#[test]
fn vx_opens_to_vortex() {
    let born = Instant::now();
    let stats = Stats::default();
    let ready = born + super::super::timeline::MIN_LOADING;
    let title = super::super::timeline::TITLE;
    let off = timeline(born, DashboardBackground::Off);
    snapshot(
        "title-vx",
        &draw_with(&stats, 100, 20, off, born + title / 2),
    );
    snapshot(
        "title-opening",
        &draw_with(&stats, 100, 20, off, ready + title.mul_f64(0.55)),
    );
    snapshot(
        "title-vortex",
        &draw_with(&stats, 100, 20, off, ready + title),
    );
}

#[test]
fn git_repository_loading() {
    let born = Instant::now();
    let stats = Stats {
        git: true,
        ..Stats::default()
    };
    snapshot(
        "loading-160",
        &draw(&stats, 160, 44, born, loading_time(born)),
    );
    // the language bar filling in: half of the files read
    {
        let mut counts = stats.languages.lock().unwrap();
        counts.files = Some(1000);
        counts.done = 500;
        counts.lines.insert("rust".into(), 20000);
        counts.lines.insert("markdown".into(), 4000);
    }
    stats.head.set_at(
        Ok(Head {
            branch: None,
            commit: Some(Commit {
                short_id: "8b83cad".into(),
                summary: "feat(blame): .git-blame-ignore-revs".into(),
            }),
        }),
        born,
    );
    snapshot(
        "loading-100",
        &draw(&stats, 100, 44, born, loading_time(born)),
    );
}

#[test]
fn folder_outside_git() {
    let born = Instant::now();
    let stats = Stats::default();
    let still = timeline(born, DashboardBackground::Static);
    snapshot(
        "folder-160",
        &draw_with(&stats, 160, 44, still, settled(born)),
    );
    snapshot("folder-100", &draw(&stats, 100, 44, born, settled(born)));
}

#[test]
fn narrow_and_short_windows() {
    let born = Instant::now();
    let stats = loaded(born);
    let still = timeline(born, DashboardBackground::Static);
    snapshot(
        "narrow-60x24",
        &draw_with(&stats, 60, 24, still, settled(born)),
    );
    // too small for a vortex
    snapshot(
        "narrow-40x12",
        &draw_with(&stats, 40, 12, still, settled(born)),
    );
}

#[test]
fn long_values_wrap() {
    let born = Instant::now();
    let stats = loaded(born);
    stats.head.set_at(
        Ok(Head {
            branch: Some("feature/dashboard-background-and-title".into()),
            commit: Some(Commit {
                short_id: "a72b8d0".into(),
                summary: "feat(dashboard): a startup dashboard for vx and vx <folder>, \
                              with the stats of the project and its languages (#28)"
                    .into(),
            }),
        }),
        born,
    );
    stats.remote.set_at(
        Ok(Some(Remote {
            name: "upstream".into(),
            url: "https://git.example.org/some-organization/a-rather-long-repository-name.git"
                .into(),
        })),
        born,
    );
    snapshot("wrapped-160", &draw(&stats, 160, 44, born, settled(born)));
    snapshot("wrapped-100", &draw(&stats, 100, 44, born, settled(born)));
}

#[test]
fn a_repository_that_cant_be_read_shows_no_stats() {
    let born = Instant::now();
    let stats = Stats {
        git: true,
        ..Stats::default()
    };
    stats.gone.store(true, Ordering::Relaxed);
    let drawn = draw(&stats, 100, 44, born, settled(born));
    assert!(!drawn.contains("PROJECT"), "{drawn}");
    assert!(!drawn.contains("Git history"), "{drawn}");
    assert!(drawn.contains("File tree"), "{drawn}");
}

#[test]
fn calm_errors_in_place() {
    let born = Instant::now();
    let stats = loaded(born);
    stats.upstream.set_at(Ok(None), born);
    stats.remote.set_at(Ok(None), born);
    stats.changes.set_at(Err("couldn't read".into()), born);
    stats.head.set_at(
        Ok(Head {
            branch: None,
            commit: Some(Commit {
                short_id: "8b83cad".into(),
                summary: "x".into(),
            }),
        }),
        born,
    );
    let drawn = draw(&stats, 100, 44, born, settled(born));
    for text in [
        "detached at 8b83cad",
        "none while detached",
        "no remote",
        "couldn't read",
    ] {
        assert!(drawn.contains(text), "{text}:\n{drawn}");
    }
    stats.head.set_at(
        Ok(Head {
            branch: Some("main".into()),
            commit: None,
        }),
        born,
    );
    let drawn = draw(&stats, 100, 44, born, settled(born));
    assert!(
        drawn.contains("no upstream") && drawn.contains("no commits yet"),
        "{drawn}"
    );
}

/// A branch with no upstream has pushed nothing: its commits not on the base are unpushed.
#[test]
fn no_upstream_shows_what_is_unpushed() {
    let born = Instant::now();
    let stats = loaded(born);
    stats.upstream.set_at(
        Ok(Some(Upstream {
            name: None,
            ahead: 3,
        })),
        born,
    );
    let drawn = draw(&stats, 100, 44, born, settled(born));
    for text in ["no upstream", "3 unpushed"] {
        assert!(drawn.contains(text), "{text}:\n{drawn}");
    }
    assert!(!drawn.contains("all pushed"), "{drawn}");

    stats.upstream.set_at(
        Ok(Some(Upstream {
            name: None,
            ahead: 0,
        })),
        born,
    );
    let drawn = draw(&stats, 100, 44, born, settled(born));
    assert!(drawn.contains("no upstream"), "{drawn}");
    assert!(
        !drawn.contains("unpushed") && !drawn.contains("all pushed"),
        "{drawn}"
    );
}

/// Writes HTML pictures of the dashboard to `$PREVIEW_DIR`, for looking at it while
/// working on it: `PREVIEW_DIR=/tmp/p cargo test -p vortex-term preview -- --ignored`.
/// `PREVIEW_THEME` picks a theme by name, `PREVIEW_TIMES` the times in milliseconds,
/// `PREVIEW_SIZE` the size (`160x50`) and `PREVIEW_MODE` the background.
#[test]
#[ignore]
fn preview() {
    let Some(dir) = std::env::var_os("PREVIEW_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let loader =
        vortex_view::theme::Loader::new(
            &[Path::new(env!("CARGO_MANIFEST_DIR")).join("../runtime")],
        );
    let theme = match std::env::var("PREVIEW_THEME") {
        Ok(name) => loader.load(&name).unwrap(),
        Err(_) => loader.default(),
    };
    let (width, height) = std::env::var("PREVIEW_SIZE")
        .ok()
        .and_then(|size| {
            let (w, h) = size.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((160, 50));
    let mode = match std::env::var("PREVIEW_MODE").as_deref() {
        Ok("settle" | "load") => DashboardBackground::Settle,
        Ok("drain") => DashboardBackground::Drain,
        Ok("grow") => DashboardBackground::Grow,
        Ok("grow-on") => DashboardBackground::GrowOn,
        Ok("static") => DashboardBackground::Static,
        Ok("off") => DashboardBackground::Off,
        _ => DashboardBackground::On,
    };
    let times: Vec<u64> = std::env::var("PREVIEW_TIMES")
        .unwrap_or_else(|_| "5000".into())
        .split(',')
        .map(|t| t.parse().unwrap())
        .collect();
    let born = Instant::now();
    let stats = loaded(born + Duration::from_millis(300));
    let hints = hints();
    for t in times {
        let area = Rect::new(0, 0, width, height);
        let mut buffer = Surface::empty(area);
        let model = Model {
            stats: &stats,
            timeline: Timeline::new(born, mode),
            dir: Path::new("/src/vortex"),
            hints: &hints,
            title: true,
            vortex_only: false,
            glitches: None,
        };
        render(
            &model,
            &theme,
            area,
            &mut buffer,
            born + Duration::from_millis(t),
        );
        std::fs::write(dir.join(format!("frame-{t:05}.html")), html(&buffer)).unwrap();
    }
}

fn css(color: Color, fallback: &str) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Reset => fallback.to_string(),
        Color::Black => "#000".into(),
        Color::Red => "#c33".into(),
        Color::Green => "#3c3".into(),
        Color::Yellow => "#cc3".into(),
        Color::Blue => "#36c".into(),
        Color::Magenta => "#c3c".into(),
        Color::Cyan => "#3cc".into(),
        Color::Gray => "#888".into(),
        Color::LightRed => "#f66".into(),
        Color::LightGreen => "#6f6".into(),
        Color::LightYellow => "#ff6".into(),
        Color::LightBlue => "#69f".into(),
        Color::LightMagenta => "#f6f".into(),
        Color::LightCyan => "#6ff".into(),
        Color::LightGray => "#bbb".into(),
        Color::White => "#fff".into(),
        Color::Indexed(i) => format!("hsl({}, 50%, 60%)", i as u32 * 37 % 360),
    }
}

pub fn html(buffer: &Surface) -> String {
    let area = buffer.area;
    let mut out = String::from(
            "<html><body style='margin:0;background:#1d1d1d'><pre style='font: 14px/17px \"DejaVu Sans Mono\", monospace; margin:8px'>",
        );
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &buffer[(x, y)];
            let fg = css(cell.fg, "#ddd");
            let bg = css(cell.bg, "#1d1d1d");
            let symbol = match cell.symbol.as_str() {
                "<" => "&lt;",
                ">" => "&gt;",
                "&" => "&amp;",
                s => s,
            };
            let bold = if cell.modifier.contains(Modifier::BOLD) {
                "font-weight:bold;"
            } else {
                ""
            };
            out.push_str(&format!(
                "<span style='color:{fg};background:{bg};{bold}'>{symbol}</span>"
            ));
        }
        out.push('\n');
    }
    out.push_str("</pre></body></html>");
    out
}
