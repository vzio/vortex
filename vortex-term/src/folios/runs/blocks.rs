//! The runnable blocks and task items of a Folio document, read as CommonMark by the parser
//! render mode uses, so that what is a block here is what any viewer shows as one: a fence indented
//! as its list item's text is in the item; one indented further is the item's text (inline code).

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag as MdTag, TagEnd};

/// The first word of a runnable block's info string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tag {
    Sh,
    Bash,
    Zsh,
    Fish,
    Shell,
    Console,
}

impl Tag {
    /// The tag of an info string (`sh`, `bash title="x"`), if it is a shell's.
    pub fn of_info(info: &str) -> Option<Tag> {
        Some(match info.split_whitespace().next()? {
            "sh" => Tag::Sh,
            "bash" => Tag::Bash,
            "zsh" => Tag::Zsh,
            "fish" => Tag::Fish,
            "shell" => Tag::Shell,
            "console" => Tag::Console,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Tag::Sh => "sh",
            Tag::Bash => "bash",
            Tag::Zsh => "zsh",
            Tag::Fish => "fish",
            Tag::Shell => "shell",
            Tag::Console => "console",
        }
    }

    /// The shell it names; `None`: the editor's configured shell (`[editor] shell`).
    pub fn program(self) -> Option<&'static str> {
        match self {
            Tag::Bash => Some("bash"),
            Tag::Zsh => Some("zsh"),
            Tag::Fish => Some("fish"),
            Tag::Sh | Tag::Shell | Tag::Console => None,
        }
    }
}

/// What a block's result is kept by: its tag and its text, and which of the blocks with the same
/// tag and text it is, so that editing other text keeps it, and editing the block's own text
/// drops it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub tag: Tag,
    pub text: String,
    pub nth: usize,
}

/// A runnable block: a fenced code block whose info string's first word is a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub tag: Tag,
    /// The line of its opening fence.
    pub fence: usize,
    /// Its last line: the closing fence, or its last line when it isn't closed.
    pub last: usize,
    /// Its lines as any viewer shows them (the indentation of the list items around it left
    /// out): line `i` is the document's line `fence + 1 + i`.
    pub lines: Vec<String>,
    pub key: Key,
}

impl Block {
    /// The document's lines it takes, its fences included.
    pub fn span(&self) -> Range<usize> {
        self.fence..self.last + 1
    }

    /// The document's line of its line `i`.
    pub fn line_of(&self, i: usize) -> usize {
        self.fence + 1 + i
    }

    /// The text that runs: of its lines `only` (indices, all of them when `None`), the commands.
    /// In a `console` block those are the lines starting with `$ ` (after any indentation), the
    /// `$ ` left out; other lines are its output and never run. Elsewhere, the lines as written.
    /// `None` when that leaves nothing to run.
    pub fn script(&self, only: Option<&[usize]>) -> Option<String> {
        let lines: Vec<&str> = match only {
            Some(only) => only
                .iter()
                .filter_map(|&i| self.lines.get(i))
                .map(String::as_str)
                .collect(),
            None => self.lines.iter().map(String::as_str).collect(),
        };
        let script: Vec<&str> = if self.tag == Tag::Console {
            lines.into_iter().filter_map(command).collect()
        } else {
            lines
        };
        let text = script.join("\n");
        (!text.trim().is_empty()).then_some(text)
    }

    /// Whether its line `i` is output in a `console` block (shown dimmed, never run).
    pub fn is_output(&self, i: usize) -> bool {
        self.tag == Tag::Console
            && self
                .lines
                .get(i)
                .is_some_and(|line| command(line).is_none())
    }
}

/// The command of a `console` line, `$ ` left out; `None` for output.
pub fn command(line: &str) -> Option<&str> {
    line.trim_start().strip_prefix("$ ")
}

/// A task list item (`- [ ]`, `- [x]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// The line of its box.
    pub line: usize,
    /// The bytes of its box (`[ ]`).
    pub marker: Range<usize>,
    pub checked: bool,
    /// The text after its box, on its line.
    pub text: String,
    /// The runnable blocks under it, its sub-items' included: indices into
    /// [`Runnable::blocks`].
    pub blocks: Vec<usize>,
    /// How many task items it is in.
    pub depth: usize,
}

/// A document's runnable blocks and task items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runnable {
    pub blocks: Vec<Block>,
    pub tasks: Vec<Task>,
    /// The line of its first heading: the summary goes under it.
    pub title: Option<usize>,
}

impl Runnable {
    /// The block whose lines (fences included) hold `line`.
    pub fn block_at(&self, line: usize) -> Option<usize> {
        self.blocks
            .iter()
            .position(|block| block.span().contains(&line))
    }

    /// The block of `key`.
    pub fn find(&self, key: &Key) -> Option<&Block> {
        self.blocks.iter().find(|block| block.key == *key)
    }
}

/// Reads `text`'s runnable blocks and task items.
pub fn read(text: &str) -> Runnable {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let line_of = |byte: usize| {
        starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    };

    let mut runnable = Runnable::default();
    // the items open: their task, if they are one
    let mut items: Vec<Option<usize>> = Vec::new();
    // the block being read: its tag, its fence line, its text
    let mut code: Option<(Tag, usize, String)> = None;
    let options = pulldown_cmark::Options::ENABLE_TASKLISTS
        | pulldown_cmark::Options::ENABLE_TABLES
        | pulldown_cmark::Options::ENABLE_FOOTNOTES
        | pulldown_cmark::Options::ENABLE_STRIKETHROUGH
        | pulldown_cmark::Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(MdTag::Heading { .. }) if runnable.title.is_none() => {
                runnable.title = Some(line_of(range.start));
            }
            Event::Start(MdTag::Item) => items.push(None),
            Event::End(TagEnd::Item) => {
                items.pop();
            }
            Event::TaskListMarker(checked) => {
                let line = line_of(range.start);
                let end = starts.get(line + 1).copied().unwrap_or(text.len());
                let depth = items.iter().filter(|item| item.is_some()).count();
                let rest = text[range.end.min(end)..end].trim().to_string();
                if let Some(item) = items.last_mut() {
                    *item = Some(runnable.tasks.len());
                }
                runnable.tasks.push(Task {
                    line,
                    marker: range,
                    checked,
                    text: rest,
                    blocks: Vec::new(),
                    depth,
                });
            }
            Event::Start(MdTag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                if let Some(tag) = Tag::of_info(&info) {
                    code = Some((tag, line_of(range.start), String::new()));
                }
            }
            Event::Text(t) => {
                if let Some((_, _, body)) = &mut code {
                    body.push_str(&t);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                let Some((tag, fence, body)) = code.take() else {
                    continue;
                };
                let body = body.strip_suffix('\n').unwrap_or(&body);
                let lines: Vec<String> = if body.is_empty() {
                    Vec::new()
                } else {
                    body.split('\n').map(str::to_string).collect()
                };
                let last = line_of(range.end.saturating_sub(1)).max(fence + lines.len());
                let text = lines.join("\n");
                let nth = runnable
                    .blocks
                    .iter()
                    .filter(|block| block.key.tag == tag && block.key.text == text)
                    .count();
                let index = runnable.blocks.len();
                runnable.blocks.push(Block {
                    tag,
                    fence,
                    last,
                    lines,
                    key: Key { tag, text, nth },
                });
                for task in items.iter().flatten() {
                    runnable.tasks[*task].blocks.push(index);
                }
            }
            _ => {}
        }
    }
    runnable
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\
# Runbook

Some text.

```sh
cargo test
echo done
```

```rust
fn main() {}
```

- [ ] Login works
  ```bash
  exit 0
  ```
- [x] The API answers
  ```console
  $ build --release
  building...
  $ api --self-check
  ```
  - [ ] and its health
    ```fish
    curl health
    ```
  - [ ] no blocks here
- [ ] Indented too far
      ```sh
      inline code
      ```
";

    #[test]
    fn blocks_and_their_tags() {
        let runnable = read(DOC);
        let tags: Vec<_> = runnable.blocks.iter().map(|block| block.tag).collect();
        assert_eq!(tags, [Tag::Sh, Tag::Bash, Tag::Console, Tag::Fish]);
        let first = &runnable.blocks[0];
        assert_eq!((first.fence, first.last), (4, 7));
        assert_eq!(first.lines, ["cargo test", "echo done"]);
        // in an item, its indentation left out
        assert_eq!(runnable.blocks[3].lines, ["curl health"]);
        assert_eq!(runnable.blocks[3].line_of(0), 25);
        assert_eq!(runnable.title, Some(0));
        assert_eq!(runnable.block_at(6), Some(0));
        assert_eq!(runnable.block_at(10), None);
    }

    #[test]
    fn every_tag_and_others() {
        for (info, tag) in [
            ("sh", Some(Tag::Sh)),
            ("bash", Some(Tag::Bash)),
            ("zsh", Some(Tag::Zsh)),
            ("fish", Some(Tag::Fish)),
            ("shell", Some(Tag::Shell)),
            ("console", Some(Tag::Console)),
            ("sh title=\"x\"", Some(Tag::Sh)),
            ("rust", None),
            ("shellscript", None),
            ("", None),
            ("codex", None),
        ] {
            assert_eq!(Tag::of_info(info), tag, "{info}");
        }
        assert_eq!(Tag::Fish.program(), Some("fish"));
        assert_eq!(Tag::Console.program(), None);
        assert_eq!(Tag::Shell.program(), None);
    }

    #[test]
    fn console_runs_its_dollar_lines_only() {
        let runnable = read(DOC);
        let console = &runnable.blocks[2];
        assert_eq!(
            console.script(None).as_deref(),
            Some("build --release\napi --self-check")
        );
        assert!(console.is_output(1));
        assert!(!console.is_output(0));
        assert_eq!(console.script(Some(&[1])), None);
        assert_eq!(
            console.script(Some(&[1, 2])).as_deref(),
            Some("api --self-check")
        );
        let no_commands = read("```console\noutput only\n```\n");
        assert_eq!(no_commands.blocks[0].script(None), None);
    }

    #[test]
    fn other_blocks_run_as_written() {
        let runnable = read(DOC);
        assert_eq!(
            runnable.blocks[0].script(None).as_deref(),
            Some("cargo test\necho done")
        );
        assert_eq!(
            runnable.blocks[0].script(Some(&[1])).as_deref(),
            Some("echo done")
        );
    }

    #[test]
    fn tasks_and_their_blocks() {
        let runnable = read(DOC);
        let tasks: Vec<_> = runnable
            .tasks
            .iter()
            .map(|task| {
                (
                    task.text.as_str(),
                    task.checked,
                    task.blocks.clone(),
                    task.depth,
                )
            })
            .collect();
        assert_eq!(
            tasks,
            [
                ("Login works", false, vec![1], 0),
                ("The API answers", true, vec![2, 3], 0),
                ("and its health", false, vec![3], 1),
                ("no blocks here", false, vec![], 1),
                // its fence is too far in: the item's text, as on a forge
                ("Indented too far", false, vec![], 0),
            ]
        );
        let task = &runnable.tasks[1];
        assert_eq!(&DOC[task.marker.clone()], "[x]");
    }

    #[test]
    fn keys_tell_identical_blocks_apart() {
        let runnable = read("```sh\nmake\n```\n\n```sh\nmake\n```\n\n```bash\nmake\n```\n");
        let keys: Vec<_> = runnable
            .blocks
            .iter()
            .map(|block| (block.key.tag, block.key.nth))
            .collect();
        assert_eq!(keys, [(Tag::Sh, 0), (Tag::Sh, 1), (Tag::Bash, 0)]);
    }

    #[test]
    fn an_unclosed_block_runs_to_the_end() {
        let runnable = read("```sh\necho a\necho b\n");
        assert_eq!(runnable.blocks[0].lines, ["echo a", "echo b"]);
        assert_eq!(runnable.blocks[0].last, 2);
    }
}
