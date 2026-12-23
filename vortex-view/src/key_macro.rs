//! Macros as steps: what `Q` records and `q` plays.
//!
//! A macro is a list of steps: keys, and literal insertions. A literal insertion is what a paste
//! from the literal register ([`LITERAL_REGISTER`]) becomes while recording: the text itself,
//! one value per cursor, instead of the keys that pasted it, so that playing the macro inserts
//! what was yanked when it was recorded, whatever the register holds by then.
//!
//! A macro is kept as text, in the macro register and in the saved macros' files: keys in the
//! key notation of the keymap (`ihello<esc>`), and a literal insertion as the paste it replays,
//! its values quoted between angle brackets: `<paste_after "one" "two">`. The quoted values
//! escape `\`, `"`, new lines (`\n`), tabs (`\t`) and carriage returns (`\r`).
//!
//! [`Playback`] is the state of a macro that plays one step at a time (`macro-speed`); the loop
//! that plays it is the terminal UI's.

use std::{
    collections::VecDeque,
    fmt::Write,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail};
use vortex_core::history::State;

use crate::{input::KeyEvent, DocumentId};

/// The register whose pastes a recording keeps as text. None of the registers Vortex reserves: `"`
/// yanks, `@` records, `_` `#` `.` `%` `*` `+` `/` are special.
pub const LITERAL_REGISTER: char = '=';

/// How a literal insertion puts its text in, as the paste it was recorded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paste {
    /// After the selections, as `p` does.
    After,
    /// Before the selections, as `P` does.
    Before,
    /// Replacing the selections, as `R` does.
    Replace,
    /// At the cursors, in insert mode, as `C-r` does.
    Cursor,
}

impl Paste {
    const ALL: [Paste; 4] = [Paste::After, Paste::Before, Paste::Replace, Paste::Cursor];

    /// The name of the command it replays, as a literal insertion is written.
    pub fn name(self) -> &'static str {
        match self {
            Paste::After => "paste_after",
            Paste::Before => "paste_before",
            Paste::Replace => "replace_with_yanked",
            Paste::Cursor => "insert_register",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|paste| paste.name() == name)
    }
}

/// A literal insertion: the values a paste from [`LITERAL_REGISTER`] put in while recording,
/// one per cursor (a count already repeated in them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Literal {
    pub paste: Paste,
    pub values: Vec<String>,
}

/// One step of a macro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Key(KeyEvent),
    Literal(Literal),
}

/// A key as a macro writes it: `a`, `<esc>`, `<C-w>`, `<lt>`.
pub fn format_key(key: &KeyEvent) -> String {
    let s = key.to_string();
    if s.chars().count() == 1 {
        s
    } else {
        format!("<{s}>")
    }
}

/// A macro as text: the inverse of [`parse`].
pub fn format(steps: &[Step]) -> String {
    let mut out = String::new();
    for step in steps {
        match step {
            Step::Key(key) => out.push_str(&format_key(key)),
            Step::Literal(literal) => {
                out.push('<');
                out.push_str(literal.paste.name());
                for value in &literal.values {
                    out.push_str(" \"");
                    for c in value.chars() {
                        match c {
                            '\\' => out.push_str("\\\\"),
                            '"' => out.push_str("\\\""),
                            '\n' => out.push_str("\\n"),
                            '\t' => out.push_str("\\t"),
                            '\r' => out.push_str("\\r"),
                            c => out.push(c),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
            }
        }
    }
    out
}

/// Reads a macro written as text: keys in the keymap's notation, and literal insertions
/// (`<paste_after "text">`).
pub fn parse(text: &str) -> anyhow::Result<Vec<Step>> {
    let mut steps = Vec::new();
    // the keys since the last literal insertion, parsed together
    let mut keys_from = 0;
    let mut i = 0;
    while let Some(offset) = text[i..].find('<') {
        let start = i + offset;
        let rest = &text[start + 1..];
        let name_len = rest.find(['>', ' ']).unwrap_or(rest.len());
        let name = &rest[..name_len];
        let is_literal = rest[name_len..].starts_with(" \"");
        if !is_literal {
            i = start + 1 + name_len.max(1).min(rest.len());
            continue;
        }
        let paste = Paste::from_name(name)
            .ok_or_else(|| anyhow!("'{name}' isn't a paste a literal insertion can replay"))?;
        let (values, len) = parse_values(&rest[name_len..])
            .map_err(|err| anyhow!("in the literal insertion '<{name} ...>': {err}"))?;
        push_keys(&mut steps, &text[keys_from..start])?;
        steps.push(Step::Literal(Literal { paste, values }));
        i = start + 1 + name_len + len;
        keys_from = i;
    }
    push_keys(&mut steps, &text[keys_from..])?;
    Ok(steps)
}

fn push_keys(steps: &mut Vec<Step>, keys: &str) -> anyhow::Result<()> {
    if !keys.is_empty() {
        steps.extend(crate::input::parse_macro(keys)?.into_iter().map(Step::Key));
    }
    Ok(())
}

/// The quoted values of a literal insertion and the length up to its closing `>` included:
/// ` "one" "two">`.
fn parse_values(text: &str) -> anyhow::Result<(Vec<String>, usize)> {
    let mut values = Vec::new();
    let mut chars = text.char_indices().peekable();
    loop {
        match chars.next() {
            Some((_, ' ')) => continue,
            Some((end, '>')) if !values.is_empty() => return Ok((values, end + 1)),
            Some((_, '"')) => {
                let mut value = String::new();
                loop {
                    match chars.next() {
                        Some((_, '"')) => break,
                        Some((_, '\\')) => match chars.next() {
                            Some((_, '\\')) => value.push('\\'),
                            Some((_, '"')) => value.push('"'),
                            Some((_, 'n')) => value.push('\n'),
                            Some((_, 't')) => value.push('\t'),
                            Some((_, 'r')) => value.push('\r'),
                            Some((_, c)) => bail!("unknown escape '\\{c}'"),
                            None => bail!("the text ends in a value"),
                        },
                        Some((_, c)) => value.push(c),
                        None => bail!("a value isn't closed with '\"'"),
                    }
                }
                values.push(value);
            }
            Some((_, c)) => bail!("'{c}' where a quoted value or '>' was expected"),
            None => bail!("'>' expected"),
        }
    }
}

/// What the editor knows of macros: the one being recorded, the registers being replayed and the
/// playback in progress.
#[derive(Debug, Default)]
pub struct Macros {
    /// The macro being recorded: keys, and literal insertions.
    pub recording: Option<Recording>,
    /// The registers of the macros being replayed, innermost last.
    pub replaying: Vec<char>,
    /// The macro playing one step at a time (`macro-speed`), or all at once.
    pub playback: Option<Playback>,
    /// The playbacks started so far: the token of the next.
    pub started: u64,
}

/// A macro being recorded.
#[derive(Debug)]
pub struct Recording {
    /// The register it goes to.
    pub register: char,
    pub steps: Vec<Step>,
    /// Where the keys of the command being typed begin (a count and a register included): a
    /// paste from the literal register replaces them with its text.
    pub command_start: usize,
}

impl Recording {
    pub fn new(register: char) -> Self {
        Self {
            register,
            steps: Vec::new(),
            command_start: 0,
        }
    }

    /// The key just recorded starts a command.
    pub fn command_starts(&mut self) {
        self.command_start = self.steps.len().saturating_sub(1);
    }

    /// The command being typed pasted from the literal register: its keys become the text.
    pub fn literal(&mut self, literal: Literal) {
        self.steps.truncate(self.command_start);
        self.steps.push(Step::Literal(literal));
        self.command_start = self.steps.len();
    }
}

/// What a playing macro has left to do.
#[derive(Debug)]
pub enum Queued {
    Step(Step),
    /// A macro played from this register is over (it may play again, and it can't play inside
    /// itself until then).
    End(char),
}

/// Where a document's history stood when a macro began: the macro becomes one revision from
/// there (see [`vortex_core::history::History::squash`]).
#[derive(Debug)]
pub struct UndoBase {
    pub doc: DocumentId,
    pub revision: usize,
    pub len: usize,
    pub original: State,
    /// The bookmarks at that moment, which undoing the macro brings back.
    pub(crate) bookmarks: Vec<crate::bookmarks::Mark>,
}

/// A macro that plays one step at a time (`macro-speed`), or all at once.
#[derive(Debug)]
pub struct Playback {
    pub queue: VecDeque<Queued>,
    /// The time between steps; `None` plays them all at once.
    pub interval: Option<Duration>,
    pub started: Instant,
    /// The steps played so far, macros played inside it included.
    pub played: u32,
    /// The steps it has in all, for the mode bar (it grows when a macro plays inside it).
    pub total: u32,
    /// What plays, for the mode bar: `@`, `q` or a saved macro's name.
    pub name: String,
    /// Which playback a scheduled step belongs to: a step scheduled for one that ended does
    /// nothing.
    pub token: u64,
    pub undo: Vec<UndoBase>,
}

impl Playback {
    /// The time between steps at `speed` steps per second; `0` is all at once.
    pub fn interval(speed: u32) -> Option<Duration> {
        (speed > 0).then(|| Duration::from_secs(1) / speed)
    }

    /// When the next step plays: a step every interval from the start, so that a slow frame
    /// doesn't slow the macro down.
    pub fn next_at(&self) -> Instant {
        match self.interval {
            Some(interval) => self.started + interval * self.played,
            None => self.started,
        }
    }

    /// Plays `steps` `times` times, from register `register`, before what is left.
    pub fn push_front(&mut self, register: char, steps: &[Step], times: usize) {
        self.queue.push_front(Queued::End(register));
        for _ in 0..times {
            for step in steps.iter().rev() {
                self.queue.push_front(Queued::Step(step.clone()));
            }
        }
        self.total = self
            .total
            .saturating_add((steps.len() * times).try_into().unwrap_or(u32::MAX));
    }
}

/// A macro's keys for a message: its first `max` characters as text.
pub fn preview(steps: &[Step], max: usize) -> String {
    let text = format(steps);
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == max {
            let _ = write!(out, "…");
            break;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod test {
    use super::*;

    fn keys(text: &str) -> Vec<Step> {
        crate::input::parse_macro(text)
            .unwrap()
            .into_iter()
            .map(Step::Key)
            .collect()
    }

    #[test]
    fn keys_alone_parse_as_the_keymap_does() {
        assert_eq!(parse("ihello<esc>").unwrap(), keys("ihello<esc>"));
        assert_eq!(parse("<lt><gt><C-w>v").unwrap(), keys("<lt><gt><C-w>v"));
        assert_eq!(parse("").unwrap(), Vec::new());
    }

    #[test]
    fn a_literal_insertion_reads_and_writes_back_the_same() {
        let steps = vec![
            Step::Key("x".parse().unwrap()),
            Step::Literal(Literal {
                paste: Paste::After,
                values: vec!["one \"two\"\n".into(), "tab\there \\ <gt> >".into()],
            }),
            Step::Key("esc".parse().unwrap()),
            Step::Literal(Literal {
                paste: Paste::Cursor,
                values: vec!["a".into()],
            }),
        ];
        let text = format(&steps);
        assert_eq!(
            text,
            r#"x<paste_after "one \"two\"\n" "tab\there \\ <gt> >"><esc><insert_register "a">"#
        );
        assert_eq!(parse(&text).unwrap(), steps);
    }

    #[test]
    fn every_paste_has_a_name_that_parses_back() {
        for paste in Paste::ALL {
            let literal = Step::Literal(Literal {
                paste,
                values: vec!["x".into()],
            });
            assert_eq!(
                parse(&format(std::slice::from_ref(&literal))).unwrap(),
                vec![literal]
            );
        }
    }

    #[test]
    fn broken_literal_insertions_say_what_is_wrong() {
        let err = |text: &str| parse(text).unwrap_err().to_string();
        assert!(err(r#"<yank "x">"#).contains("isn't a paste"));
        assert!(err(r#"<paste_after "x>"#).contains("isn't closed"));
        assert!(err(r#"<paste_after "x""#).contains("'>' expected"));
        assert!(err(r#"<paste_after "\q">"#).contains("unknown escape"));
        assert!(err(r#"<paste_after "x" y>"#).contains("where a quoted value"));
    }

    #[test]
    fn a_recording_replaces_the_keys_of_the_pasting_command() {
        let mut recording = Recording::new('@');
        for key in ["i", "a", "esc", "3", "\"", "=", "p"] {
            recording.steps.push(Step::Key(key.parse().unwrap()));
            if matches!(key, "i" | "a" | "esc" | "3") {
                recording.command_starts();
            }
        }
        recording.literal(Literal {
            paste: Paste::After,
            values: vec!["xxx".into()],
        });
        assert_eq!(format(&recording.steps), r#"ia<esc><paste_after "xxx">"#);
    }

    #[test]
    fn steps_play_on_a_clock_that_does_not_drift() {
        let interval = Playback::interval(20).unwrap();
        assert_eq!(interval, Duration::from_millis(50));
        assert_eq!(Playback::interval(0), None);
        let mut playback = Playback {
            queue: VecDeque::new(),
            interval: Some(interval),
            started: Instant::now(),
            played: 0,
            total: 0,
            name: "@".into(),
            token: 0,
            undo: Vec::new(),
        };
        assert_eq!(playback.next_at(), playback.started);
        playback.played = 3;
        assert_eq!(
            playback.next_at(),
            playback.started + Duration::from_millis(150)
        );
    }

    #[test]
    fn a_macro_played_inside_another_goes_first_and_ends_with_its_register() {
        let mut playback = Playback {
            queue: VecDeque::new(),
            interval: None,
            started: Instant::now(),
            played: 0,
            total: 1,
            name: "@".into(),
            token: 0,
            undo: Vec::new(),
        };
        playback
            .queue
            .push_back(Queued::Step(Step::Key("z".parse().unwrap())));
        playback.push_front('a', &keys("xy"), 2);
        let text: Vec<String> = playback
            .queue
            .iter()
            .map(|queued| match queued {
                Queued::Step(step) => format(std::slice::from_ref(step)),
                Queued::End(register) => format!("end {register}"),
            })
            .collect();
        assert_eq!(text, ["x", "y", "x", "y", "end a", "z"]);
        assert_eq!(playback.total, 5);
    }
}
