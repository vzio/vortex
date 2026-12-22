//! Whitespace rendering and indent guides: `editor.whitespace`, `editor.indent-guides` and the
//! save fixes `editor.whitespace-fixes`.

use serde::{Deserialize, Serialize};

/// Where the whitespace fixes of a save apply: `editor.whitespace-fixes` (this fork).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhitespaceFixes {
    /// Only the lines that differ from git's `HEAD`, and the end of the file only if it
    /// differs; a file not in `HEAD`, or outside git, is changed all over.
    #[default]
    ChangedLines,
    /// The whole file, every save.
    WholeFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WhitespaceConfig {
    pub render: WhitespaceRender,
    pub characters: WhitespaceCharacters,
}

impl Default for WhitespaceConfig {
    fn default() -> Self {
        Self {
            render: WhitespaceRender::Basic(WhitespaceRenderValue::None),
            characters: WhitespaceCharacters::default(),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, rename_all = "kebab-case")]
pub enum WhitespaceRender {
    Basic(WhitespaceRenderValue),
    Specific {
        default: Option<WhitespaceRenderValue>,
        space: Option<WhitespaceRenderValue>,
        nbsp: Option<WhitespaceRenderValue>,
        nnbsp: Option<WhitespaceRenderValue>,
        tab: Option<WhitespaceRenderValue>,
        newline: Option<WhitespaceRenderValue>,
    },
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhitespaceRenderValue {
    None,
    // TODO
    // Selection,
    All,
}

impl WhitespaceRender {
    pub fn space(&self) -> WhitespaceRenderValue {
        match *self {
            Self::Basic(val) => val,
            Self::Specific { default, space, .. } => {
                space.or(default).unwrap_or(WhitespaceRenderValue::None)
            }
        }
    }
    pub fn nbsp(&self) -> WhitespaceRenderValue {
        match *self {
            Self::Basic(val) => val,
            Self::Specific { default, nbsp, .. } => {
                nbsp.or(default).unwrap_or(WhitespaceRenderValue::None)
            }
        }
    }
    pub fn nnbsp(&self) -> WhitespaceRenderValue {
        match *self {
            Self::Basic(val) => val,
            Self::Specific { default, nnbsp, .. } => {
                nnbsp.or(default).unwrap_or(WhitespaceRenderValue::None)
            }
        }
    }
    pub fn tab(&self) -> WhitespaceRenderValue {
        match *self {
            Self::Basic(val) => val,
            Self::Specific { default, tab, .. } => {
                tab.or(default).unwrap_or(WhitespaceRenderValue::None)
            }
        }
    }
    pub fn newline(&self) -> WhitespaceRenderValue {
        match *self {
            Self::Basic(val) => val,
            Self::Specific {
                default, newline, ..
            } => newline.or(default).unwrap_or(WhitespaceRenderValue::None),
        }
    }
}

/// The glyphs whitespace is drawn with when `editor.whitespace.render` turns it on. Each is a
/// string of 1 to [`MAX_WHITESPACE_GLYPH_WIDTH`] cells (this fork: the escapes people know for
/// line breaks and tabs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WhitespaceCharacters {
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub space: String,
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub nbsp: String,
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub nnbsp: String,
    /// A tab 2 cells wide or more: the glyph, then `tabpad` to the tab's width. A tab only 1
    /// cell wide that can't fit it draws `→`.
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub tab: String,
    #[serde(deserialize_with = "deserialize_tabpad")]
    pub tabpad: String,
    /// A line break (a line feed).
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub newline: String,
    /// A line break in a file with Windows line endings (this fork).
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub crlf: String,
    /// A carriage return that isn't part of a line break (this fork).
    #[serde(deserialize_with = "deserialize_whitespace_glyph")]
    pub cr: String,
}

/// The widest a whitespace glyph may be, in cells.
pub const MAX_WHITESPACE_GLYPH_WIDTH: usize = 4;

impl Default for WhitespaceCharacters {
    fn default() -> Self {
        Self {
            space: "·".into(), // U+00B7
            nbsp: "⍽".into(),  // U+237D, the symbol for a no-break space
            nnbsp: "␣".into(), // U+2423
            tab: "\\t".into(),
            tabpad: " ".into(),
            newline: "\\n".into(),
            crlf: "\\r\\n".into(),
            cr: "\\r".into(),
        }
    }
}

/// Checks a whitespace glyph: not empty, at most [`MAX_WHITESPACE_GLYPH_WIDTH`] cells wide.
fn check_whitespace_glyph(glyph: &str) -> Result<(), String> {
    use vortex_core::unicode::width::UnicodeWidthStr;

    if glyph.is_empty() {
        return Err("whitespace glyph can't be empty".into());
    }
    let width = glyph.width();
    if width > MAX_WHITESPACE_GLYPH_WIDTH {
        return Err(format!(
            "whitespace glyph \"{glyph}\" is {width} cells wide, at most \
             {MAX_WHITESPACE_GLYPH_WIDTH} are allowed"
        ));
    }
    Ok(())
}

fn deserialize_whitespace_glyph<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let glyph = String::deserialize(deserializer)?;
    check_whitespace_glyph(&glyph).map_err(serde::de::Error::custom)?;
    Ok(glyph)
}

/// `tabpad` pads a tab cell by cell, so it is exactly one cell wide.
fn deserialize_tabpad<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use vortex_core::unicode::width::UnicodeWidthStr;

    let glyph = String::deserialize(deserializer)?;
    check_whitespace_glyph(&glyph).map_err(serde::de::Error::custom)?;
    let width = glyph.width();
    if width != 1 {
        return Err(serde::de::Error::custom(format!(
            "whitespace tabpad \"{glyph}\" is {width} cells wide, it must be exactly 1"
        )));
    }
    Ok(glyph)
}

#[cfg(test)]
mod whitespace_characters_tests {
    use super::*;

    fn parse(toml_src: &str) -> Result<WhitespaceConfig, toml::de::Error> {
        toml::from_str(toml_src)
    }

    #[test]
    fn whitespace_defaults_are_escapes() {
        let c = WhitespaceCharacters::default();
        assert_eq!(c.newline, "\\n");
        assert_eq!(c.crlf, "\\r\\n");
        assert_eq!(c.tab, "\\t");
        assert_eq!(c.cr, "\\r");
        assert_eq!(c.tabpad, " ");
        let parsed = parse("").unwrap();
        assert_eq!(parsed.characters, c);
    }

    #[test]
    fn whitespace_one_character_config_loads() {
        let c = parse("[characters]\nnewline = \"⏎\"\nspace = \"·\"\ntab = \"→\"\n")
            .unwrap()
            .characters;
        assert_eq!(c.newline, "⏎");
        assert_eq!(c.tab, "→");
        // missing keys keep their defaults
        assert_eq!(c.crlf, "\\r\\n");
        assert_eq!(c.nbsp, "⍽");
    }

    #[test]
    fn whitespace_crlf_and_cr_load() {
        let c = parse("[characters]\ncrlf = \"↵\"\ncr = \"CR\"\n")
            .unwrap()
            .characters;
        assert_eq!(c.crlf, "↵");
        assert_eq!(c.cr, "CR");
        assert_eq!(c.newline, "\\n");
    }

    #[test]
    fn whitespace_empty_glyph_is_refused() {
        let err = parse("[characters]\nnewline = \"\"\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("whitespace glyph can't be empty"), "{err}");
    }

    #[test]
    fn whitespace_too_wide_glyph_is_refused() {
        let err = parse("[characters]\ncrlf = \"abcde\"\n")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("\"abcde\" is 5 cells wide, at most 4 are allowed"),
            "{err}"
        );
        // 4 cells are fine
        assert!(parse("[characters]\ncrlf = \"abcd\"\n").is_ok());
    }

    #[test]
    fn whitespace_tabpad_must_be_one_cell() {
        let err = parse("[characters]\ntabpad = \"  \"\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("must be exactly 1"), "{err}");
        let err = parse("[characters]\ntabpad = \"\"\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("can't be empty"), "{err}");
        assert_eq!(
            parse("[characters]\ntabpad = \"-\"\n")
                .unwrap()
                .characters
                .tabpad,
            "-"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct IndentGuidesConfig {
    pub render: bool,
    pub character: char,
    pub skip_levels: u8,
}

impl Default for IndentGuidesConfig {
    fn default() -> Self {
        Self {
            skip_levels: 0,
            render: false,
            character: '│',
        }
    }
}
