//! Mermaid diagrams drawn as text: source in, character cells out.
//!
//! Pure and deterministic: no editor, no I/O, no clock; the same source, width and character set
//! always give the same cells. `vortex-term` puts them on the Markdown page.
//!
//! - [`source`]: what every kind shares: comments, directives, the front matter, the first line
//!   that says the kind.
//! - [`text`]: labels (entities, `<br>`, Markdown), how wide they are, how they wrap.
//! - [`canvas`]: the cells, where lines join, cross and turn, and their characters.
//! - [`graph`]: boxes joined by lines, laid out in layers: flowcharts, states, classes, entities
//!   and requirements are parsed into its model.
//! - [`kinds`]: a parser per kind; sequences, Gantt charts, pies and the like have a drawing of
//!   their own there.
//!
//! What can't be drawn is an [`Error`] that says why and where, never a wrong drawing.

pub mod canvas;
pub mod graph;
pub mod kinds;
pub mod source;
pub mod text;

use std::fmt;

/// The characters of a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Charset {
    /// Box-drawing characters and ASCII.
    #[default]
    Boxes,
    /// ASCII alone (labels stay as written).
    Ascii,
}

/// How a diagram is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The width wished for: a diagram that can't be narrower is wider.
    pub width: usize,
    pub charset: Charset,
}

/// What a run of a drawing is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Ink {
    /// Labels.
    #[default]
    Text,
    /// Lines, boxes and bars.
    Line,
    /// Arrow tips and the other ends of lines.
    Arrow,
}

/// A diagram, drawn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drawing {
    /// The width of its widest row.
    pub width: usize,
    /// Its rows, as runs of one ink, without blanks at their ends.
    pub rows: Vec<Vec<(String, Ink)>>,
}

impl Drawing {
    /// The characters alone, a line per row.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            row.iter().for_each(|(run, _)| out.push_str(run));
            out.push('\n');
        }
        out
    }
}

/// Why a diagram isn't drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The line of the source it is about, from 1.
    pub line: Option<usize>,
    pub why: String,
}

impl Error {
    pub fn at(line: usize, why: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            why: why.into(),
        }
    }

    /// About the whole diagram.
    pub fn whole(why: impl Into<String>) -> Self {
        Self {
            line: None,
            why: why.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.why),
            None => f.write_str(&self.why),
        }
    }
}

impl std::error::Error for Error {}

/// The longest source that is read, in bytes: Mermaid's own limit is 50,000 characters.
const LONGEST: usize = 200_000;

/// Draws the Mermaid diagram `source`.
pub fn draw(source: &str, options: &Options) -> Result<Drawing, Error> {
    if source.len() > LONGEST {
        return Err(Error::whole("the source is too long to draw"));
    }
    let source = source::Source::read(source)?;
    let drawing = kinds::draw(&source, options)?;
    if drawing.rows.is_empty() {
        return Err(Error::whole("an empty diagram"));
    }
    Ok(drawing)
}
