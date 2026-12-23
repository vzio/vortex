//! requirement diagrams.

use crate::source::Source;
use crate::{Drawing, Error, Options};

pub fn draw(source: &Source, _options: &Options) -> Result<Drawing, Error> {
    Err(Error::at(source.first, "not drawn yet"))
}
