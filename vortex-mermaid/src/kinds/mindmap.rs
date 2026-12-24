//! Mindmaps: the indented lines are a tree, drawn from its root down.

use crate::kinds::gantt::sheet::Sheet;
use crate::source::{uncommented, without_descriptions, Source};
use crate::{text, Charset, Drawing, Error, Ink, Options};

/// The most nodes a mindmap may have, and the deepest one may be.
const MOST: usize = 2000;
const DEEPEST: usize = 64;

struct Node {
    label: Vec<String>,
    /// Whether the shape written for it has round corners.
    round: bool,
    children: Vec<usize>,
}

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let nodes = parse(source)?;
    paint(&source.title, &nodes, options)
}

fn parse(source: &Source) -> Result<Vec<Node>, Error> {
    let first = source.rest.trim_start_matches([';', ':']).trim();
    let lines = (!first.is_empty())
        .then(|| (source.first, first.to_string()))
        .into_iter()
        .chain(source.lines.iter().cloned());
    let mut lines = without_descriptions(lines).into_iter();
    let mut nodes: Vec<Node> = Vec::new();
    // the nodes above the next one, with their indents
    let mut above: Vec<(usize, usize)> = Vec::new();
    while let Some((number, line)) = lines.next() {
        let indent = line.chars().take_while(|c| c.is_whitespace()).count();
        let mut line = line.trim().to_string();
        // a text in quotes may go on for lines
        while line.matches('"').count() % 2 == 1 {
            let Some((_, next)) = lines.next() else {
                return Err(Error::at(number, "a quote isn't closed"));
            };
            line.push_str("<br>");
            line.push_str(next.trim());
        }
        let line = uncommented(&line).trim();
        // classes and icons only decorate
        let line = line.split(":::").next().unwrap_or(line);
        let line = line.split("::icon(").next().unwrap_or(line).trim();
        if line.is_empty() {
            continue;
        }
        while above.last().is_some_and(|&(other, _)| other >= indent) {
            above.pop();
        }
        if above.is_empty() && !nodes.is_empty() {
            return Err(Error::at(
                number,
                format!("a second root `{line}`: indent it"),
            ));
        }
        if nodes.len() >= MOST || above.len() >= DEEPEST {
            return Err(Error::at(number, "the mindmap is too large"));
        }
        let at = nodes.len();
        nodes.push(node(number, line)?);
        if let Some(&(_, parent)) = above.last() {
            nodes[parent].children.push(at);
        }
        above.push((indent, at));
    }
    Ok(nodes)
}

/// The ends of a shape, the longer first.
const CLOSERS: [&str; 8] = ["))", "((", "}}", "(-", "-)", ")", "(", "]"];

/// A node as written: `text`, `id[text]`, `((text))`, `id))text((`, ...
fn node(number: usize, line: &str) -> Result<Node, Error> {
    let opener = line.find(['[', '(', ')', '{']);
    let shaped = opener.and_then(|at| {
        let (id, rest) = line.split_at(at);
        // `Uses (many)` is all text: only an id stands right before a shape
        if id.ends_with(char::is_whitespace) {
            return None;
        }
        let open = ["((", "))", "{{", "(-", "(", ")", "["]
            .into_iter()
            .find(|open| rest.starts_with(open))?;
        let open = if rest.starts_with("-)") { "-)" } else { open };
        let inside = &rest[open.len()..];
        let close = CLOSERS.into_iter().find(|close| inside.ends_with(close))?;
        Some((open, &inside[..inside.len() - close.len()]))
    });
    let (label, round) = match shaped {
        Some((open, inside)) => (text::label(inside), open != "[" && open != "{{"),
        None if opener.is_some_and(|at| unclosed(&line[at..])) => {
            return Err(Error::at(number, format!("`{line}` isn't closed")));
        }
        None => (text::label(line), true),
    };
    Ok(Node {
        label: if label.is_empty() {
            vec![String::new()]
        } else {
            label
        },
        round,
        children: Vec::new(),
    })
}

/// Whether a bracket is opened and nothing closes it.
fn unclosed(text: &str) -> bool {
    (text.starts_with('[') && !text.contains(']'))
        || (text.starts_with("((") && !text.contains(')'))
        || (text.starts_with("{{") && !text.contains('}'))
}

struct Branches {
    /// Before a child that has siblings below, and before the last one.
    tee: &'static str,
    end: &'static str,
    bar: &'static str,
}

fn paint(title: &[String], nodes: &[Node], options: &Options) -> Result<Drawing, Error> {
    let mut sheet = Sheet::default();
    sheet.title(title, options.width);
    let Some(root) = nodes.first() else {
        return sheet.finish(options.charset);
    };
    let ascii = options.charset == Charset::Ascii;
    let branches = if ascii {
        Branches {
            tee: "|- ",
            end: "`- ",
            bar: "|",
        }
    } else {
        Branches {
            tee: "├─ ",
            end: "└─ ",
            bar: "│",
        }
    };
    frame(&mut sheet, root, options);
    // branches stand apart when any has branches of its own
    let apart = root
        .children
        .iter()
        .any(|&child| !nodes[child].children.is_empty());
    // what is left to draw, the next one last: a node, its indent, whether it is the last child
    let mut todo: Vec<(usize, String, bool, bool)> = root
        .children
        .iter()
        .enumerate()
        .rev()
        .map(|(at, &child)| {
            (
                child,
                "  ".to_string(),
                at + 1 == root.children.len(),
                apart,
            )
        })
        .collect();
    while let Some((at, indent, last, gap)) = todo.pop() {
        let node = &nodes[at];
        if gap {
            let row = sheet.height();
            sheet.put(0, row, format!("{indent}{}", branches.bar), Ink::Line);
        }
        let below = if last { " " } else { branches.bar };
        let used = text::width(&indent) + 3;
        let room = options.width.saturating_sub(used).max(16);
        let lines = text::wrap_all(&node.label, room);
        for (line_at, line) in lines.into_iter().enumerate() {
            let row = sheet.height();
            let lead = if line_at == 0 {
                format!("{indent}{}", if last { branches.end } else { branches.tee })
            } else {
                format!("{indent}{below}")
            };
            let x = text::width(&indent) + 3;
            sheet.put(0, row, lead.trim_end(), Ink::Line);
            sheet.put(x, row, line, Ink::Text);
        }
        let inner = format!("{indent}{below}  ");
        for (child_at, &child) in node.children.iter().enumerate().rev() {
            todo.push((
                child,
                inner.clone(),
                child_at + 1 == node.children.len(),
                false,
            ));
        }
    }
    sheet.finish(options.charset)
}

/// The root in a box.
fn frame(sheet: &mut Sheet, root: &Node, options: &Options) {
    let lines = text::wrap_all(&root.label, options.width.saturating_sub(4).max(16));
    let inner = text::widest(&lines).max(3);
    let (corners, side, rule, joint) = match (options.charset, root.round) {
        (Charset::Ascii, false) => (["+", "+", "+", "+"], "|", "-", "+"),
        (Charset::Ascii, true) => ([".", ".", "'", "'"], "|", "-", "+"),
        (Charset::Boxes, false) => (["┌", "┐", "└", "┘"], "│", "─", "┬"),
        (Charset::Boxes, true) => (["╭", "╮", "╰", "╯"], "│", "─", "┬"),
    };
    let row = sheet.height();
    sheet.put(
        0,
        row,
        format!("{}{}{}", corners[0], rule.repeat(inner + 2), corners[1]),
        Ink::Line,
    );
    for line in lines {
        let row = sheet.height();
        sheet.put(0, row, side, Ink::Line);
        sheet.put(2, row, line, Ink::Text);
        sheet.put(inner + 3, row, side, Ink::Line);
    }
    let row = sheet.height();
    let under = if root.children.is_empty() {
        rule.to_string()
    } else {
        joint.to_string()
    };
    sheet.put(
        0,
        row,
        format!(
            "{}{rule}{under}{}{}",
            corners[2],
            rule.repeat(inner),
            corners[3]
        ),
        Ink::Line,
    );
}

#[cfg(test)]
mod tests {
    use crate::{draw, Charset, Options};

    fn render(source: &str, width: usize, charset: Charset) -> String {
        match draw(source, &Options { width, charset }) {
            Ok(drawing) => drawing.to_text(),
            Err(error) => error.to_string(),
        }
    }

    const MAP: &str = "mindmap
  root((Release))
    Plan
      id[Write it down]:::big
      ::icon(fa fa-book)
    Build
    Ship (soon)";

    #[test]
    fn a_tree() {
        assert_eq!(
            render(MAP, 40, Charset::Boxes),
            "\
╭─────────╮
│ Release │
╰─┬───────╯
  │
  ├─ Plan
  │  └─ Write it down
  │
  ├─ Build
  │
  └─ Ship (soon)
"
        );
        assert!(render(MAP, 40, Charset::Ascii).contains("  `- Ship (soon)"));
    }

    #[test]
    fn labels_wrap_under_themselves() {
        assert_eq!(
            render(
                "mindmap\n a\n  数据库服务器数据库服务器\n   b\n  c",
                20,
                Charset::Boxes
            ),
            "\
╭─────╮
│ a   │
╰─┬───╯
  │
  ├─ 数据库服务器数据
  │  库服务器
  │  └─ b
  │
  └─ c
"
        );
    }

    #[test]
    fn what_is_wrong_says_where() {
        for (source, error) in [
            ("a\nb", "line 3: a second root `b`: indent it"),
            ("a\n  b[c", "line 3: `b[c` isn't closed"),
            ("a\n  \"b", "line 3: a quote isn't closed"),
        ] {
            assert_eq!(
                render(&format!("mindmap\n{source}"), 40, Charset::Boxes),
                error
            );
        }
    }

    #[test]
    fn garbage_does_not_panic() {
        let deep: String = (0..500).map(|n| format!("{}x\n", " ".repeat(n))).collect();
        for source in [
            "mindmap",
            "mindmap\n ((",
            "mindmap\n ))((",
            "mindmap\n -)",
            "mindmap\n a(-",
            &format!("mindmap\n{deep}"),
        ] {
            render(source, 0, Charset::Boxes);
        }
    }
}
