//! Diagrams drawn as text: Mermaid source in, lines of styled cells out, for a
//! width. The render mode draws ```` ```mermaid ```` blocks with it; it is built to be reused
//! (Codex's maps), so it knows nothing of pages.
//!
//! - **Mermaid** is drawn by [`vortex_mermaid`], which knows nothing of the editor: here its runs
//!   get their styles, and its characters are the theme's (`dashboard-charset`).
//! - **A command** can draw a diagram language instead (`[editor.markdown-diagrams]`): it gets the
//!   block on its standard input and the width in `COLUMNS`, and prints text, whose glyphs are
//!   mapped by [`fork_glyph`] to those Vortex draws: arrow tips to `>` `<` `^` `v`, rounded
//!   corners to square ones, dotted vertical lines to `:`, markers to `*` `o` `#` `x`.
//!   Local commands only, run without a shell, killed after [`COMMAND_TIMEOUT`]. It runs on a
//!   thread of its own, never in the way of the editor: until its drawing arrives,
//!   [`Drawings::command`] says it is [`DRAWING`], and once it has, [`Drawings::generation`]
//!   counts one more and a redraw is asked for, so that a page lays itself out again.
//! - What can't be drawn is an `Err` that says why: the caller shows the source and the reason.
//!
//! Drawings are kept in memory by source and width (a few), so laying a page out again doesn't
//! draw them again; nothing is saved.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use vortex_mermaid::{Charset, Ink};
use vortex_view::{graphics::Style, theme::DashboardCharset, Editor};

/// A line of a drawing: runs of text, each in one style.
pub type Line = Vec<(String, Style)>;

/// The styles of a drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Styles {
    /// Labels and other text.
    pub text: Style,
    /// Lines, boxes and blocks.
    pub lines: Style,
    /// Arrow tips and markers.
    pub arrows: Style,
}

/// How long a diagram command may run.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

/// The fork's glyph for one the renderer drew: itself when the fork draws it already (ASCII,
/// the box-drawing and block characters of tables, rules and the dashboard), else an ASCII or
/// fork-drawn stand-in. Text (letters of labels, any script) passes through.
pub fn fork_glyph(c: char) -> char {
    match c {
        // rounded corners: square ones
        '╭' => '┌',
        '╮' => '┐',
        '╰' => '└',
        '╯' => '┘',
        // dotted and light half lines
        '┆' | '┊' | '╎' => ':',
        '┈' | '╌' => '┄',
        '╵' | '╷' => '│',
        '╴' | '╶' => '─',
        // a diamond's sides, as a pair
        '╱' => '/',
        '╲' => '\\',
        // double lines the fork doesn't draw
        '╓' => '╔',
        '╖' => '╗',
        '╙' => '╚',
        '╜' => '╝',
        '╦' | '╩' => '═',
        '╠' | '╣' | '╬' => '║',
        // arrow tips
        '▸' | '►' | '▶' | '▹' | '→' | '⟩' => '>',
        '◂' | '◄' | '◀' | '←' | '⟨' => '<',
        '▴' | '▲' | '↑' => '^',
        '▾' | '▼' | '↓' => 'v',
        // markers
        '◇' | '●' | '•' => '*',
        '◆' => '#',
        '△' => '^',
        '○' | '◯' => 'o',
        '×' => 'x',
        '—' | '–' => '-',
        '…' => '.',
        '≥' => '>',
        '≤' => '<',
        // partial blocks: the fork's
        '▏' => '▎',
        '▍' | '▋' => '▌',
        '▊' | '▉' => '█',
        c => c,
    }
}

/// Whether `c` is drawn by the fork as a line, a box or a block (styled as lines).
fn is_line(c: char) -> bool {
    ('\u{2500}'..='\u{259F}').contains(&c)
}

/// Whether `c`, once mapped, is an arrow tip or a marker (styled as arrows).
fn is_arrow(original: char) -> bool {
    matches!(
        original,
        '▸' | '►'
            | '▶'
            | '▹'
            | '→'
            | '⟩'
            | '◂'
            | '◄'
            | '◀'
            | '←'
            | '⟨'
            | '▴'
            | '▲'
            | '↑'
            | '▾'
            | '▼'
            | '↓'
            | '◇'
            | '●'
            | '•'
            | '◆'
            | '△'
            | '○'
            | '◯'
            | '×'
    )
}

/// Text drawn by a renderer as the fork's lines of styled runs: glyphs mapped, lines and arrows
/// styled, tabs expanded; trailing blank lines dropped.
pub fn styled(text: &str, styles: &Styles) -> Vec<Line> {
    let mut lines: Vec<Line> = text
        .lines()
        .map(|line| {
            let mut runs: Line = Vec::new();
            for original in line.replace('\t', "    ").chars() {
                let c = fork_glyph(original);
                let style = if is_arrow(original) {
                    styles.arrows
                } else if is_line(c) {
                    styles.lines
                } else {
                    styles.text
                };
                match runs.last_mut() {
                    Some((run, run_style)) if *run_style == style => run.push(c),
                    _ => runs.push((c.to_string(), style)),
                }
            }
            runs
        })
        .collect();
    while lines
        .last()
        .is_some_and(|line| line.iter().all(|(run, _)| run.trim().is_empty()))
    {
        lines.pop();
    }
    lines
}

/// What [`Drawings::command`] says while its drawing is on its way.
pub const DRAWING: &str = "drawing";

/// The drawings an editor keeps: a page asks for its diagrams each time it is laid out.
#[derive(Clone, Default)]
pub struct Drawings(Arc<Kept>);

#[derive(Default)]
struct Kept {
    drawn: Mutex<Drawn>,
    /// The drawings of commands on their way.
    pending: Mutex<HashSet<Key>>,
    /// How many of them have arrived.
    arrived: AtomicUsize,
}

/// A drawing's renderer, its source and its width.
type Key = (Renderer, String, usize);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Renderer {
    Mermaid(Charset),
    /// A command, by its line.
    Command(String),
}

/// A drawing without its styles, which come from the theme of the moment.
#[derive(Debug, Clone)]
enum Unstyled {
    Mermaid(Arc<vortex_mermaid::Drawing>),
    /// What a command printed.
    Text(String),
}

impl Unstyled {
    fn styled(&self, styles: &Styles) -> Vec<Line> {
        let drawing = match self {
            Self::Mermaid(drawing) => drawing,
            Self::Text(text) => return styled(text, styles),
        };
        let style = |ink| match ink {
            Ink::Text => styles.text,
            Ink::Line => styles.lines,
            Ink::Arrow => styles.arrows,
        };
        let row = |row: &Vec<(String, Ink)>| {
            row.iter()
                .map(|(text, ink)| (text.clone(), style(*ink)))
                .collect()
        };
        drawing.rows.iter().map(row).collect()
    }
}

/// The drawings kept, and the order they came in (the oldest go first).
#[derive(Default)]
struct Drawn {
    drawings: HashMap<Key, Result<Unstyled, String>>,
    order: VecDeque<Key>,
}

/// How many drawings are kept: the most recent few.
const KEPT: usize = 64;

impl Drawings {
    /// The drawings of `editor`.
    pub fn of(editor: &Editor) -> Self {
        Self::clone(&editor.extensions.shared())
    }

    /// Mermaid `source` drawn as text for `width` columns (a wish: a diagram that can't be
    /// narrower is wider, and scrolls). `Err` says why it can't be drawn.
    pub fn mermaid(
        &self,
        source: &str,
        width: usize,
        charset: DashboardCharset,
        styles: &Styles,
    ) -> Result<Vec<Line>, String> {
        let charset = match charset {
            DashboardCharset::Blocks => Charset::Boxes,
            DashboardCharset::Ascii => Charset::Ascii,
        };
        let key = (Renderer::Mermaid(charset), source.to_string(), width);
        self.kept(key, || {
            let options = vortex_mermaid::Options { width, charset };
            // a mistake in the renderer costs a drawing, never the editor and what isn't saved
            std::panic::catch_unwind(|| vortex_mermaid::draw(source, &options))
                .map_err(|_| "the diagram couldn't be drawn".to_string())?
                .map(|drawing| Unstyled::Mermaid(Arc::new(drawing)))
                .map_err(|error| error.to_string())
        })
        .map(|drawing| drawing.styled(styles))
    }

    /// How many drawings of commands have arrived: a page laid out with an older count has a
    /// diagram to draw again.
    pub fn generation(&self) -> usize {
        self.0.arrived.load(Ordering::Relaxed)
    }

    /// `source` drawn by `command` (a command line, split like a shell's words, run without a
    /// shell): the block on its standard input, the width in `COLUMNS`, its output as the
    /// drawing. The first time, it starts the command on a thread of its own and says
    /// [`DRAWING`].
    pub fn command(
        &self,
        command: &str,
        source: &str,
        width: usize,
        styles: &Styles,
    ) -> Result<Vec<Line>, String> {
        let renderer = Renderer::Command(command.to_string());
        let key = (renderer, source.to_string(), width);
        if let Some(drawn) = self.0.drawn.lock().unwrap().drawings.get(&key) {
            return drawn.clone().map(|drawing| drawing.styled(styles));
        }
        if self.0.pending.lock().unwrap().insert(key.clone()) {
            let drawings = self.clone();
            let command = command.to_string();
            std::thread::spawn(move || {
                let drawn = run(&command, &key.1, key.2).map(Unstyled::Text);
                let _ = drawings.kept(key.clone(), || drawn);
                drawings.0.pending.lock().unwrap().remove(&key);
                drawings.0.arrived.fetch_add(1, Ordering::Relaxed);
                vortex_event::request_redraw();
            });
        }
        Err(DRAWING.to_string())
    }

    /// The drawing kept for `key`, or `draw`'s, kept now.
    fn kept(
        &self,
        key: Key,
        draw: impl FnOnce() -> Result<Unstyled, String>,
    ) -> Result<Unstyled, String> {
        if let Some(drawn) = self.0.drawn.lock().unwrap().drawings.get(&key) {
            return drawn.clone();
        }
        let drawn = draw();
        let mut kept = self.0.drawn.lock().unwrap();
        if kept.drawings.insert(key.clone(), drawn.clone()).is_none() {
            kept.order.push_back(key);
            while kept.order.len() > KEPT {
                if let Some(old) = kept.order.pop_front() {
                    kept.drawings.remove(&old);
                }
            }
        }
        drawn
    }
}

fn run(command: &str, source: &str, width: usize) -> Result<String, String> {
    let words = shell_words(command);
    let Some((program, args)) = words.split_first() else {
        return Err("no command".to_string());
    };
    let mut child = Command::new(program)
        .args(args)
        .env("COLUMNS", width.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("{program}: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let source = source.to_string();
        // written from a thread: a command that prints before reading all of it can't block us
        std::thread::spawn(move || {
            let _ = stdin.write_all(source.as_bytes());
        });
    }
    let mut stdout = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            break status;
        }
        if started.elapsed() > COMMAND_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{program} took too long"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let out = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("{program} failed"));
    }
    let text = String::from_utf8_lossy(&out);
    // colors and other escapes have no place in the page's cells
    Ok(strip_escapes(&text))
}

/// `line` split into words like a shell's: spaces separate, quotes group, `\` escapes.
fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (Some(open), c) if c == open => quote = None,
            (None | Some('"'), '\\') => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (_, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// `text` without terminal escape sequences.
fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.next_if_eq(&'[').is_some() {
            // CSI: up to a final byte in @..~
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            chars.next();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|line| line.iter().map(|(run, _)| run.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_diagram_has_the_styles_and_characters_of_the_theme() {
        use vortex_view::graphics::Color;
        let styles = Styles {
            text: Style::default().fg(Color::White),
            lines: Style::default().fg(Color::Gray),
            arrows: Style::default().fg(Color::Yellow),
        };
        let drawings = Drawings::default();
        let source = "flowchart LR\nA -.-> B";
        let lines = drawings
            .mermaid(source, 80, DashboardCharset::Blocks, &styles)
            .unwrap();
        let run = |text: &str, style| (text.to_string(), style);
        assert_eq!(
            lines[1],
            vec![
                run("│", styles.lines),
                run(" A ", styles.text),
                run("├┄┄┄┄", styles.lines),
                run(">", styles.arrows),
                run("│", styles.lines),
                run(" B ", styles.text),
                run("│", styles.lines),
            ]
        );
        // kept apart: another theme's characters, and the reason of one that isn't drawn
        let plain = drawings.mermaid(source, 80, DashboardCharset::Ascii, &styles);
        assert!(text(&plain.unwrap()).is_ascii());
        let error = "flowchart LR\nA -=> B";
        for _ in 0..2 {
            assert_eq!(
                drawings.mermaid(error, 80, DashboardCharset::Blocks, &styles),
                Err("line 2: unknown arrow -=>".to_string())
            );
        }
    }

    #[test]
    fn lines_and_arrows_have_their_styles() {
        use vortex_view::graphics::Color;
        let styles = Styles {
            text: Style::default().fg(Color::White),
            lines: Style::default().fg(Color::Gray),
            arrows: Style::default().fg(Color::Yellow),
        };
        let lines = styled("┌─╮\n│A▸\n", &styles);
        assert_eq!(
            lines,
            vec![
                vec![("┌─┐".to_string(), styles.lines)],
                vec![
                    ("│".to_string(), styles.lines),
                    ("A".to_string(), styles.text),
                    (">".to_string(), styles.arrows)
                ],
            ]
        );
    }

    /// `command`, once its drawing has arrived.
    fn drawn(
        drawings: &Drawings,
        line: &str,
        source: &str,
        width: usize,
    ) -> Result<Vec<Line>, String> {
        let started = Instant::now();
        loop {
            match drawings.command(line, source, width, &Styles::default()) {
                Err(err) if err == DRAWING && started.elapsed() < Duration::from_secs(10) => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                drawn => return drawn,
            }
        }
    }

    #[test]
    fn a_command_draws_and_its_output_is_mapped() {
        let drawings = Drawings::default();
        let before = drawings.generation();
        assert_eq!(
            drawings.command("tr a-z A-Z", "a ▸ b\n", 81, &Styles::default()),
            Err(DRAWING.to_string()),
            "on its own thread"
        );
        let lines = drawn(&drawings, "tr a-z A-Z", "a ▸ b\n", 81).unwrap();
        assert_eq!(text(&lines), "A > B");
        assert!(drawings.generation() > before);
        let lines = drawn(&drawings, "sh -c 'echo $COLUMNS'", "", 42).unwrap();
        assert_eq!(text(&lines), "42");
        assert!(drawn(&drawings, "false", "x", 80).is_err());
        assert!(drawn(&drawings, "vx-no-such-command", "x", 80).is_err());
    }

    #[test]
    fn shell_words_split_like_a_shell() {
        assert_eq!(
            shell_words(r#"graph-easy --as="box art" 'a b' c\ d"#),
            ["graph-easy", "--as=box art", "a b", "c d"]
        );
        assert_eq!(strip_escapes("\u{1b}[31mred\u{1b}[0m"), "red");
    }
}
