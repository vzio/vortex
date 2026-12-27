//! A message as somebody saw it, compared with the texts in the code: `proxy [web] already exists`
//! is written by `fmt.Errorf("proxy [%s] already exists", name)`.

/// The fewest letters of a text that tell it from others.
const LETTERS: usize = 8;

/// What was pasted: a sentence, with values in it.
#[derive(Debug, Clone)]
pub(super) struct Message {
    low: String,
    letters: usize,
    /// It looks like one that was printed. A few plain words may as well say what is looked for:
    /// `page fault handler` isn't written by `"page fault"`.
    printed: bool,
}

fn count(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

impl Message {
    /// `None` for what is no sentence: a name or two.
    pub(super) fn new(text: &str) -> Option<Self> {
        let low = text.trim().to_lowercase();
        let letters = count(&low);
        let sentence = low.split_whitespace().count() > 2 && letters > LETTERS;
        let mark = |c: char| c.is_uppercase() || c.is_numeric() || c.is_ascii_punctuation();
        let printed = text.contains(mark) || low.split_whitespace().count() > 3;
        sentence.then_some(Self {
            low,
            letters,
            printed,
        })
    }

    /// How much of the message a line of code writes: 0 is none of it, 1 all.
    pub(super) fn written_by(&self, line: &str) -> f32 {
        let texts = texts(line);
        let whole = texts.iter().map(|text| self.of_text(text));
        whole.fold(0.0, f32::max)
    }

    /// The same of one text. All of it has to be in the message, in its order, with anything in
    /// the place of what the code puts in.
    fn of_text(&self, text: &str) -> f32 {
        let text = text.to_lowercase();
        let pieces = pieces(&text);
        let words = pieces.iter().flat_map(|piece| piece.split_whitespace());
        let words = words.filter(|word| count(word) > 1).count();
        // (a word alone is a key or a name)
        if words < 2 || pieces.iter().map(|piece| count(piece)).sum::<usize>() < LETTERS {
            return 0.0;
        }
        let (mut from, mut found, mut first) = (0, 0, None);
        for piece in pieces {
            let mut piece = piece.trim();
            if piece.is_empty() {
                continue;
            }
            let rest = &self.low[from..];
            let at = rest.find(piece).or_else(|| {
                // one copied what stands after the beginning (`VFS: `), or not up to the end
                piece = match first {
                    None => ends_of(piece).find(|end| rest.starts_with(end))?,
                    Some(_) => begins_with(piece, rest.trim())?,
                };
                rest.find(piece)
            });
            let Some(at) = at else {
                return 0.0;
            };
            first.get_or_insert(from + at);
            from += at + piece.len();
            found += count(piece);
        }
        let part = found as f32 / self.letters.max(1) as f32;
        // what begins it is what was written; the end may be what something else said
        let begins = first.is_some_and(|at| count(&self.low[..at]) == 0);
        if !self.printed && part < 0.9 {
            return 0.0;
        }
        match begins {
            // (two words of a question are no message)
            false if words < 4 && part < 0.6 => 0.0,
            true => 0.4 + 0.6 * part.min(1.0),
            false => 0.6 * part.min(1.0),
        }
    }
}

/// What is left of `piece` without its first words, as long as it tells one text from others.
fn ends_of(piece: &str) -> impl Iterator<Item = &str> {
    let words = piece
        .match_indices(' ')
        .map(|(at, _)| piece[at..].trim_start());
    words.filter(|end| count(end) >= LETTERS && end.contains(' '))
}

/// What `piece` begins with and `rest`, what is left of a message, ends with: a word at least.
fn begins_with<'a>(piece: &'a str, rest: &str) -> Option<&'a str> {
    let ends = rest.char_indices().map(|(at, _)| &rest[at..]);
    let end = ends
        .take_while(|end| count(end) > 3)
        .find(|end| piece.starts_with(end));
    end.map(|end| &piece[..end.len()])
}

/// The texts between quotes in a line; and a line without any, as it is (one of a longer text).
fn texts(line: &str) -> Vec<String> {
    let mut texts = Vec::new();
    let mut chars = line.chars();
    while let Some(quote) = chars.next() {
        if !matches!(quote, '"' | '\'' | '`') {
            continue;
        }
        let rest = chars.clone();
        let mut text = String::new();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n' | 't' | 'r') | None => text.push(' '),
                    Some(c) => text.push(c),
                },
                c if c == quote => {
                    closed = true;
                    break;
                }
                c => text.push(c),
            }
        }
        if !closed && quote == '\'' {
            // (an apostrophe, or a lifetime)
            chars = rest;
            continue;
        }
        texts.push(text);
    }
    if texts.is_empty() {
        texts.push(line.trim().to_string());
    }
    texts
}

/// What of a text is always the same: what is between its placeholders (`%s`, `%-5.2f`, `{}`,
/// `{name}`, `${a.b}`, `#{x}`, `$name`).
fn pieces(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut pieces = Vec::new();
    let (mut from, mut at) = (0, 0);
    while at < bytes.len() {
        let long = match bytes[at] {
            b'%' => format_verb(&bytes[at..]),
            b'$' | b'#' if bytes.get(at + 1) == Some(&b'{') => {
                braces(&bytes[at + 1..]).map(|n| n + 1)
            }
            b'$' => {
                let name = |byte: &&u8| byte.is_ascii_alphanumeric() || **byte == b'_';
                let long = bytes[at + 1..].iter().take_while(name).count();
                (long > 0).then_some(long + 1)
            }
            b'{' => braces(&bytes[at..]),
            _ => None,
        };
        match long {
            Some(long) => {
                pieces.push(&text[from..at]);
                at += long;
                from = at;
            }
            None => at += 1,
        }
    }
    pieces.push(&text[from..]);
    pieces
}

/// How long the placeholder of `printf` that `bytes` begins with is.
fn format_verb(bytes: &[u8]) -> Option<usize> {
    // (`%(name)s` of Python)
    let named = match bytes.get(1) {
        Some(b'(') => bytes.iter().position(|&byte| byte == b')')?,
        _ => 0,
    };
    let flags = bytes[named + 1..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || b"+-#.*lzh".contains(byte))
        .count();
    let verb = *bytes.get(named + 1 + flags)?;
    (verb.is_ascii_alphabetic() || verb == b'@').then_some(named + flags + 2)
}

/// How long the braces that `bytes` begins with are, with those in them.
fn braces(bytes: &[u8]) -> Option<usize> {
    let mut deep = 0;
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'{' => deep += 1,
            b'}' => {
                deep -= 1;
                if deep == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(message: &str, line: &str) -> f32 {
        Message::new(message).unwrap().written_by(line)
    }

    #[test]
    fn a_message_is_written_by_the_text_whose_values_it_has() {
        let cases = [
            (
                "proxy [web] already exists",
                r#"return fmt.Errorf("proxy [%s] already exists", name)"#,
            ),
            (
                "Emoji with name \"party\" already exists.",
                "throw new Error(`Emoji with name \"${this.name}\" already exists.`);",
            ),
            (
                "0.0.0.0:6188 is in use, will try again",
                r#"warn!("{addr} is in use, will try again");"#,
            ),
            (
                "** error loading plugin chroma",
                r#"log.warning("** error loading plugin {}", name)"#,
            ),
            (
                "error loading plugin chroma",
                r#"log.warning("error loading plugin %(name)s" % x)"#,
            ),
            (
                "Unable to mount root fs on unknown-block(0,0)",
                r#"panic("VFS: Unable to mount root fs on %s", b);"#,
            ),
            (
                "proxy [web] already",
                r#"fmt.Errorf("proxy [%s] already exists", name)"#,
            ),
        ];
        for (message, line) in cases {
            assert!(written(message, line) > 0.4, "{message}: {line}");
        }
    }

    #[test]
    fn what_begins_a_message_comes_before_what_ends_it() {
        let message = "Fail to connect to addr: 10.0.0.5:443, scheme: HTTPS";
        let begins = written(message, r#"format!("Fail to connect to {}", peer)"#);
        let ends = written(
            message,
            r#"write!(f, "connect to addr: {}, scheme: {}", a, b)"#,
        );
        assert!(begins > ends && ends > 0.0, "{begins} {ends}");
    }

    #[test]
    fn a_text_of_which_a_part_is_missing_is_another_one() {
        let message = "proxy [web] already exists";
        assert_eq!(
            written(message, r#"("proxy [%s] is not known", name)"#),
            0.0
        );
        assert_eq!(written(message, r#"("%s: %d", name)"#), 0.0);
        assert!(Message::new("rate limit").is_none());
    }
}
