//! Boxes joined by lines: the model that flowcharts, states, classes, entities and requirements
//! are parsed into, and its drawing.
//!
//! - [`shape`]: a box, its text, its corners and sides, what stands beside it; the ends of lines.
//! - [`layered`] and [`channel`]: one level laid out in layers.
//! - [`compound`]: the levels, one per group, from the innermost out.
//!
//! A drawing that is wider than wished is made again, tighter: labels wrap, then the gaps shrink.

pub mod channel;
pub mod compound;
pub mod layered;
pub mod shape;

pub use crate::canvas::Stroke;
use crate::{Drawing, Error, Options};
pub use shape::{Shape, Tip};

/// Where a graph flows to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Down,
    Up,
    Right,
    Left,
}

impl Direction {
    /// `TB`, `TD`, `BT`, `LR` or `RL`.
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "TB" | "TD" | "v" => Self::Down,
            "BT" | "^" => Self::Up,
            "LR" | ">" => Self::Right,
            "RL" | "<" => Self::Left,
            _ => return None,
        })
    }

    pub fn is_sideways(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
}

/// A part of a box, between two of its lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Section {
    pub lines: Vec<String>,
    /// From the left, not in the middle.
    pub left: bool,
}

impl Section {
    pub fn middle(lines: Vec<String>) -> Self {
        Self { lines, left: false }
    }

    pub fn left(lines: Vec<String>) -> Self {
        Self { lines, left: true }
    }
}

/// A box.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    pub shape: Shape,
    pub sections: Vec<Section>,
    /// The group it is in.
    pub group: Option<usize>,
    /// The notes beside it.
    pub notes: Vec<Vec<String>>,
}

/// A frame around boxes and other groups.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Group {
    pub title: String,
    pub group: Option<usize>,
    pub direction: Option<Direction>,
    /// Its frame's stroke and corners.
    pub stroke: Stroke,
    pub round: bool,
    pub notes: Vec<Vec<String>>,
}

/// What a line leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum End {
    Node(usize),
    Group(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: End,
    pub to: End,
    pub stroke: Stroke,
    pub tips: [Tip; 2],
    pub label: Vec<String>,
    /// What is said at each end: `1`, `0..*`.
    pub ends: [String; 2],
    /// The fewest ranks it spans.
    pub span: usize,
    /// The line of the source it is on.
    pub line: usize,
}

impl Edge {
    pub fn new(from: End, to: End, line: usize) -> Self {
        Self {
            from,
            to,
            stroke: Stroke::Light,
            tips: [Tip::None, Tip::Arrow],
            label: Vec::new(),
            ends: Default::default(),
            span: 1,
            line,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graph {
    pub title: Vec<String>,
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    pub edges: Vec<Edge>,
}

/// More boxes or lines than this can't be read as text, nor laid out while a page waits.
const MOST_NODES: usize = 1500;
const MOST_EDGES: usize = 3000;

/// A diagram with more boxes and lines than this is laid out once, not at several widths.
const LARGE: usize = 400;

/// How tight a drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    /// Where the text of boxes and of lines wraps.
    pub text: usize,
    pub label: usize,
    /// The small gaps.
    pub tight: bool,
}

const FITS: [Fit; 5] = [
    Fit {
        text: 44,
        label: 30,
        tight: false,
    },
    Fit {
        text: 30,
        label: 22,
        tight: false,
    },
    Fit {
        text: 24,
        label: 18,
        tight: true,
    },
    Fit {
        text: 18,
        label: 14,
        tight: true,
    },
    Fit {
        text: 13,
        label: 11,
        tight: true,
    },
];

/// The fit of a diagram that is too wide in any: it scrolls, so its text stays readable.
const SCROLLS: Fit = Fit {
    text: 24,
    label: 18,
    tight: true,
};

impl Graph {
    pub fn draw(&self, options: &Options) -> Result<Drawing, Error> {
        if self.nodes.is_empty() && self.groups.is_empty() {
            return Err(Error::whole("an empty diagram"));
        }
        if self.nodes.len() > MOST_NODES || self.edges.len() > MOST_EDGES {
            return Err(Error::whole(format!(
                "too large to draw: {} boxes, {} lines",
                self.nodes.len(),
                self.edges.len()
            )));
        }
        let room = options.width as i32;
        let is_large = self.nodes.len() + self.edges.len() > LARGE;
        for fit in FITS.into_iter().filter(|_| !is_large) {
            let laid = compound::lay_out(self, options, fit)?;
            let width = laid.width();
            if width <= room {
                return compound::paint(self, &laid, options, fit);
            }
            if width > room.saturating_mul(4) {
                break;
            }
        }
        let laid = compound::lay_out(self, options, SCROLLS)?;
        compound::paint(self, &laid, options, SCROLLS)
    }
}
