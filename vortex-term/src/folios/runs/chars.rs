//! The characters of a command that ask before it runs, and those drawn as marks.
//!
//! - **Asking**: any character that isn't ASCII, and any ASCII control character but tab and
//!   newline. A command of plain ASCII runs without a question.
//! - **Marks**: the characters you can't see or can't tell from others (zero-width characters,
//!   bidirectional controls, control characters, spaces other than the space), drawn as
//!   `<U+202E>` or `<ESC>` in runnable blocks. Visible characters (an accented letter, an emoji)
//!   are drawn as themselves, and still ask.

/// A character that asks before the command runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspect {
    pub ch: char,
    /// Its line in the text that runs, from 1.
    pub line: usize,
    /// Its column in that line, in characters, from 1.
    pub column: usize,
}

/// Whether `ch` makes a command ask before it runs.
pub fn asks(ch: char) -> bool {
    !ch.is_ascii() || (ch.is_ascii_control() && ch != '\t' && ch != '\n')
}

/// The characters of `text` that ask, in order.
pub fn suspects(text: &str) -> Vec<Suspect> {
    let mut found = Vec::new();
    for (line, content) in text.split('\n').enumerate() {
        for (column, ch) in content.chars().enumerate() {
            if asks(ch) {
                found.push(Suspect {
                    ch,
                    line: line + 1,
                    column: column + 1,
                });
            }
        }
    }
    found
}

/// The abbreviations of the ASCII control characters.
const ASCII: [&str; 32] = [
    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR",
    "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC",
    "FS", "GS", "RS", "US",
];

/// The names of the ASCII control characters that have a common one.
fn ascii_name(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\0' => "null",
        '\x07' => "bell",
        '\x08' => "backspace",
        '\x0b' => "vertical tab",
        '\x0c' => "form feed",
        '\r' => "carriage return",
        '\x1b' => "escape",
        '\x7f' => "delete",
        _ if ch.is_ascii_control() => "control character",
        _ => return None,
    })
}

/// The names of the characters you can't see or can't tell from others.
fn hidden_name(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\u{00a0}' => "no-break space",
        '\u{00ad}' => "soft hyphen",
        '\u{034f}' => "combining grapheme joiner",
        '\u{061c}' => "arabic letter mark",
        '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}' => "hangul filler",
        '\u{1680}' => "ogham space mark",
        '\u{180e}' => "mongolian vowel separator",
        '\u{2000}'..='\u{200a}' => "space",
        '\u{200b}' => "zero width space",
        '\u{200c}' => "zero width non-joiner",
        '\u{200d}' => "zero width joiner",
        '\u{200e}' => "left-to-right mark",
        '\u{200f}' => "right-to-left mark",
        '\u{2028}' => "line separator",
        '\u{2029}' => "paragraph separator",
        '\u{202a}' => "left-to-right embedding",
        '\u{202b}' => "right-to-left embedding",
        '\u{202c}' => "pop directional formatting",
        '\u{202d}' => "left-to-right override",
        '\u{202e}' => "right-to-left override",
        '\u{202f}' => "narrow no-break space",
        '\u{205f}' => "medium mathematical space",
        '\u{2060}' => "word joiner",
        '\u{2061}' => "function application",
        '\u{2062}' => "invisible times",
        '\u{2063}' => "invisible separator",
        '\u{2064}' => "invisible plus",
        '\u{2066}' => "left-to-right isolate",
        '\u{2067}' => "right-to-left isolate",
        '\u{2068}' => "first strong isolate",
        '\u{2069}' => "pop directional isolate",
        '\u{206a}'..='\u{206f}' => "deprecated format character",
        '\u{3000}' => "ideographic space",
        '\u{fe00}'..='\u{fe0f}' => "variation selector",
        '\u{feff}' => "zero width no-break space",
        '\u{fff9}'..='\u{fffb}' => "interlinear annotation",
        '\u{e0000}'..='\u{e007f}' => "tag character",
        '\u{80}'..='\u{9f}' => "control character",
        _ => return None,
    })
}

/// Whether `ch` is drawn as a mark in a runnable block: it can't be seen, or not told from
/// another (tab and newline are what they look like).
pub fn is_hidden(ch: char) -> bool {
    (ch.is_ascii_control() && ch != '\t' && ch != '\n') || hidden_name(ch).is_some()
}

/// How `ch` is drawn when it is hidden: `<ESC>`, `<U+202E>`.
pub fn mark(ch: char) -> String {
    match ch {
        '\x7f' => "<DEL>".to_string(),
        _ if ch.is_ascii_control() => format!("<{}>", ASCII[ch as usize]),
        _ => format!("<U+{:04X}>", ch as u32),
    }
}

/// `text` with its hidden characters as their marks.
pub fn marked(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_hidden(ch) && ch != '\n' {
            out.push_str(&mark(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

/// What the question says of `ch`: `U+202E right-to-left override`, `U+001B escape (ESC)`,
/// `U+00E9 'é'`.
pub fn describe(ch: char) -> String {
    let code = format!("U+{:04X}", ch as u32);
    if let Some(name) = ascii_name(ch) {
        let short = if ch == '\x7f' {
            "DEL"
        } else {
            ASCII[ch as usize]
        };
        return format!("{code} {name} ({short})");
    }
    match hidden_name(ch) {
        Some(name) => format!("{code} {name}"),
        None => format!("{code} '{ch}'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_ascii_doesnt_ask() {
        assert!(suspects("cargo test --release\n\techo 'done' | tr a-z A-Z").is_empty());
    }

    #[test]
    fn what_asks() {
        let found = suspects("echo ok\necho \u{202e}gpj.exe\x1b[2J\rx é");
        let described: Vec<_> = found
            .iter()
            .map(|s| (describe(s.ch), s.line, s.column))
            .collect();
        assert_eq!(
            described,
            [
                ("U+202E right-to-left override".to_string(), 2, 6),
                ("U+001B escape (ESC)".to_string(), 2, 14),
                ("U+000D carriage return (CR)".to_string(), 2, 18),
                ("U+00E9 'é'".to_string(), 2, 21),
            ]
        );
    }

    #[test]
    fn marks() {
        assert_eq!(
            marked("a\u{200b}b\x1bc\u{202e}d\x08é😀\tx"),
            "a<U+200B>b<ESC>c<U+202E>d<BS>é😀\tx"
        );
        assert!(is_hidden('\r'));
        assert!(is_hidden('\u{00a0}'));
        assert!(!is_hidden('é'));
        assert!(!is_hidden('\t'));
        assert_eq!(mark('\x7f'), "<DEL>");
    }
}
