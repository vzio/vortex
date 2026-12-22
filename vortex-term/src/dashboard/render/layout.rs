//! The layouts the dashboard gives up room through, step by step, and the margins of its panels.

use vortex_view::graphics::Rect;

use crate::dashboard::title::{self, Title};

use super::rows::WORKTREES;

/// A layout: how much room each part takes. [`Layout::all`] lists them from the roomiest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) title: Title,
    /// The empty rows between the parts.
    pub(super) gap: u16,
    /// Long values on two rows rather than one.
    pub(super) wrap: bool,
    /// The rows of language names under the bar, at most.
    pub(super) legend: u16,
    pub(super) worktrees: usize,
    /// The actions as a column (a menu) rather than one row.
    pub(super) menu: bool,
    pub(super) stats: bool,
}

impl Layout {
    /// The layouts from the roomiest, whose title is `large`.
    pub(super) fn all(large: Title) -> Vec<Layout> {
        let roomy = Layout {
            title: large,
            gap: 2,
            wrap: true,
            legend: 3,
            worktrees: WORKTREES,
            menu: true,
            stats: true,
        };
        let steps: [fn(Layout) -> Layout; 11] = [
            |l| Layout { gap: 1, ..l },
            // long values give up their second row before anything is dropped
            |l| Layout { wrap: false, ..l },
            |l| Layout { legend: 2, ..l },
            |l| Layout { legend: 1, ..l },
            |l| Layout {
                title: title::MEDIUM,
                ..l
            },
            |l| Layout { worktrees: 1, ..l },
            |l| Layout { menu: false, ..l },
            |l| Layout {
                title: title::SMALL,
                ..l
            },
            |l| Layout { legend: 0, ..l },
            |l| Layout { gap: 0, ..l },
            |l| Layout { stats: false, ..l },
        ];
        let mut layouts = vec![roomy];
        for step in steps {
            layouts.push(step(*layouts.last().unwrap()));
        }
        // without the stats, the actions as a menu again if they fit that way
        let last = *layouts.last().unwrap();
        layouts.push(Layout {
            menu: true,
            gap: 1,
            ..last
        });
        layouts.push(Layout { menu: true, ..last });
        layouts.push(last);
        layouts
    }
}

/// The two stats sections side by side from this width on, each this wide.
pub(super) const WIDE: u16 = 108;
pub(super) const PANEL: u16 = 48;
pub(super) const PANEL_GAP: u16 = 8;
/// The widest the sections get when stacked.
pub(super) const STACKED: u16 = 72;

/// The margin between a panel's text and the vortex.
pub(super) const MARGIN_X: u16 = 2;
pub(super) const MARGIN_Y: u16 = 1;

/// `part` with the margin of its panel, within `area`.
pub(super) fn margin(part: Rect, area: Rect) -> Rect {
    let left = part.x.saturating_sub(MARGIN_X).max(area.x);
    let top = part.y.saturating_sub(MARGIN_Y).max(area.y);
    let right = (part.x + part.width + MARGIN_X).min(area.right());
    let bottom = (part.y + part.height + MARGIN_Y).min(area.bottom());
    Rect::new(
        left,
        top,
        right.saturating_sub(left),
        bottom.saturating_sub(top),
    )
}

pub(super) fn center(area: Rect, width: u16) -> u16 {
    area.x + area.width.saturating_sub(width) / 2
}
