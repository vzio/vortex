//! How Codex opens the first time in a session, while it reads the repository.
//!
//! - **The book** ([`Opening`], from the dashboard's `c` and `vx --codex`): the dashboard's text
//!   goes, its vortex draws itself together into the emblem of a book's cover, the cover opens,
//!   the pages turn as files are read, and the back of the last one is the Index. A layer of the
//!   compositor over everything, on the clock of [`book`], drawn by [`draw`] with [`paper`].
//! - **The plain screen** ([`plain`], in Codex's window): what is read, in numbers and bars.
//!   From a buffer (`V`, `Space V`, `:codex`), and wherever there is no book: without its
//!   animation (`editor.codex.animations.opening`, over SSH, on the Linux console), with
//!   `vx --plain`, and in a terminal too small for one.
//!
//! The book is only a picture. Codex is open under it from the start and reads as it always
//! does; what it is like there (the Index on the last page) is what the scene draws from. Any
//! key ends the book and goes on to Codex, which keeps what it can't do yet ([`super::screen`]).

pub mod book;
pub mod draw;
pub mod paper;
pub mod plain;

use std::time::{Duration, Instant};

use tui::buffer::Buffer as Surface;
use vortex_view::editor::DashboardBackground;
use vortex_view::graphics::{CursorKind, Rect};
use vortex_view::input::MouseEventKind;
use vortex_view::Editor;

use self::book::Book;
use self::draw::Scene;
use super::session::{self, reading::Loading};
use super::Codex;
use crate::animate::{self, progress, Wake};
use crate::compositor::{self, Component, Compositor, Event, EventResult};
use crate::dashboard::timeline::{Timeline, EDGE};
use crate::dashboard::{Dashboard, Stats};

/// The compositor id of the scene's layer.
pub const ID: &str = "codex-opening";

/// How long a vortex that isn't there, or not all of it, takes to come.
const GROW: Duration = Duration::from_millis(380);
/// The least time between two looks at the counts: adding them up goes through every file.
const COUNTED: Duration = Duration::from_millis(80);

/// `vx --plain`: no book in this editor.
pub(super) struct Plain;

/// The book opening over Codex.
pub struct Opening {
    /// On the clock of the first frame.
    book: Option<Book>,
    /// The dashboard it opens from, whose text goes and whose vortex becomes the emblem.
    dashboard: Option<Dashboard>,
    /// Without one, a vortex of its own.
    background: DashboardBackground,
    loading: Option<(Instant, Loading)>,
    /// Over, or ended by a key: draws nothing, and is off the compositor at the next event.
    gone: bool,
    wake: Wake,
}

/// The book over the Codex that was just opened, or `None` where there is none: the plain screen.
/// It opens over what Codex has yet to read, so only the first time.
pub fn over(editor: &Editor, dashboard: Option<Dashboard>) -> Option<Opening> {
    if !editor.config().codex.animations.opening.is_on() || editor.extensions.has::<Plain>() {
        return None;
    }
    let read = session::with(editor, |session| session.map.is_some());
    if read != Some(false) {
        return None;
    }
    Some(Opening {
        book: None,
        dashboard,
        background: editor.config().dashboard_background,
        loading: None,
        gone: false,
        wake: Wake::default(),
    })
}

/// Shows `opening`, if there is one.
pub fn show(compositor: &mut Compositor, opening: Option<Opening>) {
    if let Some(opening) = opening {
        compositor.remove(ID);
        compositor.push(Box::new(opening));
    }
}

impl Opening {
    fn end(&mut self) {
        self.gone = true;
        self.dashboard = None;
        self.wake.cancel();
    }

    /// The phase and the reach of the vortex at `now`: the dashboard's, which goes on, and what
    /// of it isn't there yet grows.
    fn vortex(&self, born: Instant, now: Instant) -> Option<(f64, f64)> {
        let shown = match &self.dashboard {
            _ if self.background == DashboardBackground::Off => return None,
            Some(dashboard) => {
                let (timeline, stats) = (dashboard.timeline(), dashboard.stats());
                Some((timeline.spin(stats, now)?, timeline.reach(stats, now)))
            }
            None => {
                let timeline = Timeline::new(born, DashboardBackground::On);
                Some((timeline.spin(&Stats::default(), now)?, 0.0))
            }
        };
        shown.map(|(spin, reach)| {
            let grown = 1.0 - (1.0 - progress(born, GROW, now)).powi(2);
            match grown < 1.0 {
                true => (spin, reach.max((1.0 + EDGE) * grown)),
                false => (spin, f64::INFINITY),
            }
        })
    }

    /// Draws the frame of `now` over `surface`, where what is under the scene is. Returns
    /// whether the scene goes on.
    pub fn draw(
        &mut self,
        editor: &Editor,
        area: Rect,
        surface: &mut Surface,
        now: Instant,
    ) -> bool {
        // Codex gone from under it, or a window too small for a book
        let codex = editor
            .focused_screen()
            .and_then(|screen| screen.state::<Codex>());
        let Some(codex) = codex.filter(|_| draw::fits(area)) else {
            return false;
        };
        let shown = codex.shown();
        let book = self.book.get_or_insert_with(|| Book::new(now));
        let born = book.born;
        let vortex = self.vortex(born, now);
        let old = self.loading.as_ref();
        let stale = old.is_none_or(|(at, _)| now.saturating_duration_since(*at) >= COUNTED);
        let drawn = session::with(editor, |session| {
            if stale {
                self.loading = Some((now, session.loading(editor)));
            }
            let ready = shown || session.failed.is_some();
            let reading = session.reading();
            let files = reading.files().unwrap_or_default();
            let read = reading.read().min(files.len());
            let counted = match read == files.len() {
                true => session.counted(),
                false => &[],
            };
            let book = self.book.as_mut()?;
            book.step(now, read + counted.len(), ready, draw::room(area));
            if book.over(now) {
                return None;
            }
            let name = session.root.file_name().unwrap_or_default();
            let scene = Scene {
                book,
                name: &name.to_string_lossy(),
                loading: &self.loading.as_ref()?.1,
                files,
                counted,
                vortex,
            };
            let dashboard = self.dashboard.as_ref();
            let dashboard = dashboard.map(|dashboard| {
                move |surface: &mut Surface| dashboard.render_at(editor, area, surface, now)
            });
            let dashboard = dashboard.as_ref().map(|draw| draw as &dyn Fn(&mut Surface));
            draw::draw(&scene, &editor.theme, area, surface, now, dashboard);
            Some(())
        });
        if progress(born, book::GATHER_AT + book::GATHER, now) >= 1.0 {
            self.dashboard = None;
        }
        drawn.flatten().is_some()
    }
}

impl Component for Opening {
    /// Any key, click or paste ends the scene and does what it does, on what is under it.
    fn handle_event(&mut self, event: &Event, _cx: &mut compositor::Context) -> EventResult {
        let ends = match event {
            Event::Key(_) | Event::Paste(_) => true,
            Event::Mouse(mouse) => !matches!(mouse.kind, MouseEventKind::Moved),
            _ => false,
        };
        if !self.gone && !ends {
            return match event {
                Event::Mouse(_) => EventResult::Consumed(None),
                _ => EventResult::Ignored(None),
            };
        }
        self.end();
        EventResult::Ignored(Some(Box::new(|compositor: &mut Compositor, _| {
            compositor.remove(ID);
        })))
    }

    fn render(&mut self, area: Rect, surface: &mut Surface, cx: &mut compositor::Context) {
        if self.gone {
            return;
        }
        if self.draw(cx.editor, area, surface, animate::now()) {
            self.wake.next_frame();
        } else {
            self.end();
        }
    }

    fn cursor(&self, _area: Rect, _editor: &Editor) -> (Option<vortex_core::Position>, CursorKind) {
        (None, CursorKind::Hidden)
    }

    fn id(&self) -> Option<&'static str> {
        Some(ID)
    }

    fn keeps_main_theme(&self) -> bool {
        !self.gone
    }
}

#[cfg(test)]
mod tests;
