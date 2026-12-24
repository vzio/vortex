//! Drawing the dashboard: a game main menu, centered, with generous spacing that collapses in
//! small windows, over a vortex.
//!
//! From top to bottom: the title and the credit line, the project and its languages (side by
//! side in wide windows, stacked otherwise; only in git repositories), and the actions. Each of
//! the three sits on a panel of the theme's background, cut out of the vortex ([`vortex`]) with a
//! margin around its text. When the window is too short, the layout gives up room step by step
//! (`Layout::all`): smaller gaps, long values back on one row, fewer rows of languages, a
//! smaller title, fewer worktrees, the actions on one row, the smallest title, and at last the
//! stats.

use std::cell::RefCell;
use std::path::Path;
use std::time::Instant;

use vortex_core::unicode::width::{UnicodeWidthChar, UnicodeWidthStr};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::Theme;

use tui::buffer::Buffer as Surface;

use vortex_view::graphics::Color;

use super::languages::OTHER;
use super::stats::Stats;
use super::timeline::Timeline;
use super::title::{self};
use super::vortex;
use super::wrap::Span;
use crate::ui::glitch;

pub use self::draw::shimmer;
use self::{
    actions::{actions, actions_rect, draw_actions, row_lines},
    draw::{draw_languages, draw_project, draw_title, glitch_title},
    layout::{center, margin, Layout, MARGIN_X, MARGIN_Y, PANEL, PANEL_GAP, STACKED, WIDE},
    rows::{legend_rows, project_height, project_rows},
};

mod actions;
mod draw;
mod layout;
mod rows;

/// What the dashboard draws, apart from the time.
pub struct Model<'a> {
    pub stats: &'a Stats,
    /// When the dashboard opened and how its background moves.
    pub timeline: Timeline,
    /// The folder it opened in.
    pub dir: &'a Path,
    pub hints: &'a Hints,
    /// Whether the title and its credit line are shown (`dashboard-title`).
    pub title: bool,
    /// Only the vortex and the logo, none of the other blocks (`:vortex`).
    pub vortex_only: bool,
    /// The glitches of the title and of the background, kept from frame to frame; `None`
    /// draws none, whatever the theme says (the tests' frames are functions of the time).
    pub glitches: Option<&'a RefCell<Glitches>>,
}

/// The glitches of the dashboard, at the rates of the theme's `[effects]`.
#[derive(Debug, Default)]
pub struct Glitches {
    pub logo: glitch::Slot,
    pub background: glitch::Slot,
}

/// The keys of the keymap that do what the actions do, so the dashboard teaches them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hints {
    pub files: Option<String>,
    pub tree: Option<String>,
    pub history: Option<String>,
    /// `:worktrees`, which has no key by default (`:wt`).
    pub worktrees: Option<String>,
    /// `:watch`, which has no key by default.
    pub watch: Option<String>,
    /// Codex (`Space V` from a buffer; `:codex` for the whole repository).
    pub codex: Option<String>,
    pub quit: Option<String>,
}

/// The styles of the dashboard, from the theme: the `ui.dashboard.*` scopes, else common scopes
/// every theme has.
pub struct Styles {
    logo: Style,
    shadow: Style,
    credit: Style,
    heading: Style,
    pub(crate) detail: Style,
    pub(crate) label: Style,
    pub(crate) value: Style,
    pub(crate) good: Style,
    pub(crate) warning: Style,
    key: Style,
    action: Style,
    hint: Style,
    spinner: Style,
    track: Style,
    /// The colors of the languages in the bar, in order.
    palette: Vec<Style>,
    other: Style,
    /// What the panels under the text are filled with.
    panel: Style,
    pub(crate) vortex: vortex::Colors,
}

/// The first of `scopes` the theme has (exactly), else the default style.
fn pick(theme: &Theme, scopes: &[&str]) -> Style {
    scopes
        .iter()
        .find_map(|scope| theme.try_get_exact(scope))
        .unwrap_or_default()
}

/// The scopes the bar takes its colors from, in order (their foreground only).
pub const PALETTE: [&str; 5] = ["function", "string", "keyword", "type", "constant"];

impl Styles {
    pub fn new(theme: &Theme) -> Self {
        let text = pick(theme, &["ui.text"]);
        let dim = pick(theme, &["ui.text.inactive", "comment", "ui.linenr"]);
        let logo = pick(theme, &["ui.dashboard.logo", "keyword", "ui.text.focus"]);
        let key = theme.try_get_exact("ui.dashboard.key").unwrap_or_else(|| {
            match theme.try_get_exact("ui.selection") {
                Some(selection) => selection
                    .patch(pick(theme, &["ui.text.focus", "ui.text"]))
                    .add_modifier(Modifier::BOLD),
                None => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            }
        });
        let foreground = |style: Style| match style.fg {
            Some(fg) => Style::default().fg(fg),
            None => text,
        };
        // the languages' colors: `ui.dashboard.language.1`, `.2`, ... when the theme sets them
        // (a theme whose syntax is one grey), else the syntax scopes of `PALETTE`
        let numbered_languages: Vec<Color> = (1..)
            .map_while(|n| theme.try_get_exact(&format!("ui.dashboard.language.{n}")))
            .filter_map(|style| style.fg)
            .collect();
        let palette_colors: Vec<Color> = if numbered_languages.is_empty() {
            PALETTE
                .iter()
                .filter_map(|scope| theme.try_get(scope).and_then(|style| style.fg))
                .collect()
        } else {
            numbered_languages
        };
        let palette = palette_colors
            .iter()
            .map(|&fg| Style::default().fg(fg))
            .collect();
        let background = theme.get("ui.background");
        let panel = theme
            .try_get_exact("ui.dashboard.panel")
            .unwrap_or(background);
        // the vortex, in two tones: the color of the title at the eye (or
        // `ui.dashboard.vortex`), fading into the color of the text at the rim; or the stops
        // `ui.dashboard.vortex.1`, `.2`, ... from the eye out
        let numbered: Vec<Color> = (1..)
            .map_while(|n| theme.try_get_exact(&format!("ui.dashboard.vortex.{n}")))
            .filter_map(|style| style.fg)
            .collect();
        let gradient = if !numbered.is_empty() {
            numbered
        } else {
            let eye = theme
                .try_get_exact("ui.dashboard.vortex")
                .and_then(|style| style.fg)
                .or(logo.fg)
                .or(palette_colors.first().copied());
            eye.into_iter().chain(text.fg).collect()
        };
        Self {
            logo,
            shadow: pick(
                theme,
                &["ui.dashboard.logo.shadow", "ui.text.inactive", "comment"],
            ),
            credit: pick(
                theme,
                &["ui.dashboard.credit", "ui.text.inactive", "comment"],
            ),
            heading: pick(theme, &["ui.dashboard.heading", "ui.text.focus", "ui.text"])
                .add_modifier(Modifier::BOLD),
            detail: dim,
            label: pick(
                theme,
                &["ui.dashboard.label", "ui.text.inactive", "comment"],
            ),
            value: pick(theme, &["ui.dashboard.value", "ui.text"]),
            good: foreground(pick(theme, &["diff.plus", "ui.text"])),
            warning: foreground(pick(theme, &["warning", "ui.text"])),
            key,
            action: pick(theme, &["ui.dashboard.action", "ui.text"]),
            hint: pick(theme, &["ui.dashboard.hint", "ui.text.inactive", "comment"]),
            spinner: theme.try_get_exact("ui.dashboard.spinner").unwrap_or(logo),
            track: dim,
            palette,
            other: foreground(dim),
            panel,
            vortex: vortex::Colors {
                gradient,
                background: background.bg,
            },
        }
    }

    fn language(&self, index: usize, language: &str) -> Style {
        if language == OTHER || self.palette.is_empty() {
            self.other
        } else {
            self.palette[index % self.palette.len()]
        }
    }
}

/// Drawing clipped to an area.
struct Canvas<'a> {
    area: Rect,
    surface: &'a mut Surface,
}

impl Canvas<'_> {
    /// Draws `spans` from column `x` of row `y`, in at most `width` columns, cutting the last
    /// visible one with `…` when they don't fit. Returns the column after the last cell drawn.
    fn spans(&mut self, x: u16, y: u16, spans: &[Span], width: u16) -> u16 {
        if y < self.area.top() || y >= self.area.bottom() {
            return x;
        }
        let right = x.saturating_add(width).min(self.area.right());
        let total: usize = spans.iter().map(|(text, _)| text.width()).sum();
        let fits = total <= right.saturating_sub(x) as usize;
        let mut col = x;
        for (text, style) in spans {
            for c in text.chars() {
                let w = c.width().unwrap_or(0) as u16;
                if w == 0 {
                    continue;
                }
                // room for the ellipsis when cutting
                let limit = if fits { right } else { right.saturating_sub(1) };
                if col + w > limit {
                    if !fits && col < right {
                        self.surface.set_string(col, y, "…", *style);
                        col += 1;
                    }
                    return col;
                }
                if col >= self.area.left() {
                    self.surface
                        .set_string(col, y, c.encode_utf8(&mut [0; 4]), *style);
                }
                col += w;
            }
        }
        col
    }

    fn text(&mut self, x: u16, y: u16, text: &str, style: Style, width: u16) -> u16 {
        self.spans(x, y, &[(text.to_string(), style)], width)
    }
}

fn spans_width(spans: &[Span]) -> u16 {
    spans.iter().map(|(text, _)| text.width() as u16).sum()
}

/// Draws the dashboard of `model` in `area` as it is at `now`.
pub fn render(model: &Model, theme: &Theme, area: Rect, surface: &mut Surface, now: Instant) {
    let styles = Styles::new(theme);
    let s = &styles;
    let effects = theme.effects();
    surface.clear_with(area, theme.get("ui.background"));
    let look = vortex::Look {
        colors: &s.vortex,
        charset: effects.dashboard_charset,
        reach: model.timeline.reach(model.stats, now),
    };
    let mut glitches = model.glitches.map(|glitches| glitches.borrow_mut());
    let mut background_glitch = glitches
        .as_mut()
        .and_then(|glitches| glitches.background.at(effects.glitch_background));
    // the places of the vortex's cells, only for a glitch over them
    let mut drawn = background_glitch.as_ref().map(|_| Vec::new());
    if model.vortex_only {
        // the vortex and the logo (unless `dashboard-title = false`) on its panel, centered: the
        // largest title that fits with its margin, no credit line, no stats, no actions
        let logo = model
            .title
            .then(|| {
                [
                    title::large(effects.dashboard_logo),
                    title::MEDIUM,
                    title::SMALL,
                ]
                .into_iter()
                .find(|logo| {
                    logo.width() + MARGIN_X * 2 <= area.width
                        && logo.height() + MARGIN_Y * 2 <= area.height
                })
            })
            .flatten();
        let cells = logo
            .map(|logo| {
                logo.cells_in(
                    model.timeline.title(model.stats, now),
                    effects.dashboard_charset,
                )
            })
            .unwrap_or_default();
        let (title_x, title_y) = logo
            .map(|logo| {
                let y = area.y + area.height.saturating_sub(logo.height()) / 2;
                (center(area, logo.width()), y)
            })
            .unwrap_or_default();
        // the panel follows the title as it opens, like the dashboard's
        let panel = logo.map(|logo| {
            let left = cells.iter().map(|cell| cell.x).min().unwrap_or(0);
            let right = cells.iter().map(|cell| cell.x + 1).max().unwrap_or(0);
            let part = Rect::new(
                title_x + left,
                title_y,
                right.saturating_sub(left),
                logo.height(),
            );
            margin(part, area)
        });
        let spin = model.timeline.spin(model.stats, now);
        if let Some(spin) = spin {
            let holes: Vec<Rect> = panel.into_iter().collect();
            vortex::draw(surface, area, spin, &holes, &look, drawn.as_mut());
            if let Some(panel) = panel.filter(|_| vortex::fits(area)) {
                surface.clear_with(panel, s.panel);
            }
        }
        if let Some(glitch) = background_glitch {
            glitch.draw(now, surface, drawn.as_deref().unwrap_or(&[]));
        }
        if !cells.is_empty() {
            let mut canvas = Canvas { area, surface };
            draw_title(&mut canvas, &cells, title_x, title_y, s);
            let logo_glitch = glitches
                .as_mut()
                .and_then(|glitches| glitches.logo.at(effects.glitch_logo));
            if let Some(glitch) = logo_glitch {
                glitch_title(canvas.surface, glitch, &cells, title_x, title_y, area, now);
            }
        }
        return;
    }
    let git = model.stats.shows_git();
    let wide = area.width >= WIDE;
    let panel = if wide {
        PANEL
    } else {
        STACKED.min(area.width.saturating_sub(4)).max(1)
    };
    let actions = actions(model);
    // the rows of the title and its credit line, with the gap under them; none without the
    // title (`dashboard-title = false`)
    let head = |layout: &Layout| -> u16 {
        if !model.title {
            return 0;
        }
        let rows = layout.title.height();
        rows + if rows > 1 { 2 } else { 1 } + layout.gap + 1
    };
    let title_width = |layout: &Layout| if model.title { layout.title.width() } else { 0 };
    let languages_height = |layout: &Layout| 2 + legend_rows(panel, layout.legend);

    let height = |layout: &Layout| -> u16 {
        let menu = if layout.menu {
            actions.len() as u16
        } else {
            row_lines(&actions, area.width).len() as u16
        };
        let mut total = head(layout) + menu;
        if git && layout.stats {
            let rows = project_rows(model.stats, s, layout.worktrees);
            let project = project_height(&rows, panel, layout.wrap);
            let languages = languages_height(layout);
            let stats = if wide {
                project.max(languages)
            } else {
                project + layout.gap.max(1) + languages
            };
            total += stats + layout.gap + 1;
        }
        total
    };
    let layouts = Layout::all(title::large(effects.dashboard_logo));
    // the actions on one row, or two when one is too narrow for them
    let row_fits = row_lines(&actions, area.width).len() <= 2;
    let fits = |layout: &&Layout| {
        height(layout) <= area.height
            && title_width(layout) <= area.width
            && (layout.menu || row_fits)
    };
    let layout = layouts
        .iter()
        .find(fits)
        .or_else(|| layouts.iter().rfind(|l| title_width(l) <= area.width))
        .copied()
        .unwrap_or(*layouts.last().unwrap());

    // where each part goes
    let total = height(&layout);
    let mut y = area.y + area.height.saturating_sub(total) / 2;
    let title_y = y;
    let credit_y = y + layout.title.height() + u16::from(layout.title.height() > 1);
    y += head(&layout);
    let mut stats_part = None;
    if git && layout.stats {
        let rows = project_rows(model.stats, s, layout.worktrees);
        let project = project_height(&rows, panel, layout.wrap);
        let (width, height) = if wide {
            (
                PANEL * 2 + PANEL_GAP,
                project.max(languages_height(&layout)),
            )
        } else {
            (
                panel,
                project + layout.gap.max(1) + languages_height(&layout),
            )
        };
        stats_part = Some(Rect::new(center(area, width), y, width, height));
        y += height + layout.gap + 1;
    }
    let actions_part = actions_rect(area, &actions, y, layout.menu);

    // the title as it is now: its cells, and how wide they spread
    let opened = model.timeline.title(model.stats, now);
    let cells = if model.title {
        layout.title.cells_in(opened, effects.dashboard_charset)
    } else {
        Vec::new()
    };
    let title_x = center(area, title_width(&layout));
    let credit = title::CREDIT;
    let credit_width = credit.width() as u16;

    // the vortex, and the panels cut out of it
    let spin = model.timeline.spin(model.stats, now);
    if let Some(spin) = spin.filter(|_| vortex::fits(area)) {
        let left = cells.iter().map(|cell| cell.x).min().unwrap_or(0);
        let right = cells.iter().map(|cell| cell.x + 1).max().unwrap_or(0);
        let credit_x = center(area, credit_width);
        let title_left = (title_x + left).min(credit_x);
        let title_right = (title_x + right).max(credit_x + credit_width);
        let title_part = Rect::new(
            title_left,
            title_y,
            title_right - title_left,
            credit_y + 1 - title_y,
        );
        let title_part = model.title.then_some(title_part);
        let panels: Vec<Rect> = [title_part, stats_part, Some(actions_part)]
            .into_iter()
            .flatten()
            .map(|part| margin(part, area))
            .collect();
        vortex::draw(surface, area, spin, &panels, &look, drawn.as_mut());
        if let (Some(glitch), Some(drawn)) = (background_glitch.take(), &drawn) {
            glitch.draw(now, surface, drawn);
        }
        for &panel in &panels {
            surface.clear_with(panel, s.panel);
        }
    }
    // with no vortex drawn (a small window, `off`), no glitch over it either
    if let Some(glitch) = background_glitch {
        glitch.draw(now, surface, &[]);
    }

    let mut canvas = Canvas { area, surface };
    if model.title {
        draw_title(&mut canvas, &cells, title_x, title_y, s);
        let logo_glitch = glitches
            .as_mut()
            .and_then(|glitches| glitches.logo.at(effects.glitch_logo));
        if let Some(glitch) = logo_glitch {
            glitch_title(canvas.surface, glitch, &cells, title_x, title_y, area, now);
        }
        canvas.text(
            center(area, credit_width),
            credit_y,
            credit,
            s.credit,
            area.width,
        );
    }

    if let Some(part) = stats_part {
        let y = part.y;
        if wide {
            let left = part.x;
            draw_project(&mut canvas, model, left, y, PANEL, layout, now, s);
            draw_languages(
                &mut canvas,
                model,
                left + PANEL + PANEL_GAP,
                y,
                PANEL,
                layout,
                now,
                s,
            );
        } else {
            let left = part.x;
            let project = draw_project(&mut canvas, model, left, y, panel, layout, now, s);
            let y = y + project + layout.gap.max(1);
            draw_languages(&mut canvas, model, left, y, panel, layout, now, s);
        }
    }

    draw_actions(&mut canvas, &actions, actions_part, layout.menu, s);
}

#[cfg(test)]
pub(crate) mod tests;
