//! Names in the code, for the variables of the debugger: the expression under the cursor, the
//! places where a name stands in a function, and the lines a declaration holds for.
//!
//! All of it comes from the syntax tree. What a name means is the language server's to say
//! (see [`super::follow`]).

use std::ops::Range;

use vortex_core::{syntax::Syntax, tree_sitter::Node, RopeSlice};
use vortex_view::Document;

/// The nodes that take a field of a value: the value first, the field last.
const FIELDS: &[&str] = &[
    "attribute",
    "dot_index_expression",
    "field_access",
    "field_expression",
    "member_access_expression",
    "member_expression",
    "navigation_expression",
    "optional_chain",
    "selector_expression",
];

/// Whether `text` is the name of a variable, and nothing else.
pub fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '$' | '@'))
        && chars.all(|c| is_word(c) || c == '$')
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn leaf<'a>(syntax: &'a Syntax, text: RopeSlice<'_>, at: usize) -> Option<Node<'a>> {
    let byte = text.char_to_byte(at) as u32;
    syntax.descendant_for_byte_range(byte, byte)
}

/// Whether a leaf holds words that aren't code.
fn is_prose(node: &Node) -> bool {
    let mut node = Some(node.clone());
    for _ in 0..2 {
        let Some(here) = node else {
            return false;
        };
        let kind = here.kind();
        if ["comment", "string", "char_literal"]
            .iter()
            .any(|prose| kind.contains(prose))
            && !kind.contains("interpolation")
        {
            return true;
        }
        node = here.parent();
    }
    false
}

/// The variable at `at`: its name, or on a field the whole expression up to it
/// (`order.items` in `order.items.len`), and where it starts.
pub fn expression_at(doc: &Document, at: usize) -> Option<(String, usize)> {
    let text = doc.text().slice(..);
    let here = text.get_char(at)?;
    if !is_word(here) && here != '$' && here != '@' {
        return None;
    }
    let word = |c: char| is_word(c) || c == '$' || c == '@';
    let start = at
        - text
            .chars_at(at)
            .reversed()
            .take_while(|c| word(*c))
            .count();
    let end = at + text.chars_at(at).take_while(|c| word(*c)).count();
    let name = text.slice(start..end).to_string();
    if !is_name(&name) {
        return None;
    }
    let Some(syntax) = doc.syntax() else {
        return Some((name, start));
    };
    let mut node = leaf(syntax, text, at)?;
    // a type has no value, and a keyword is a node whose kind is its text
    let kind = node.kind();
    if is_prose(&node)
        || matches!(
            kind,
            "primitive_type" | "predefined_type" | "type_identifier"
        )
        || (!node.is_named() && kind != "self" && kind != "this")
    {
        return None;
    }
    let mut from = node.start_byte();
    let to = node.end_byte();
    while let Some(parent) = node.parent() {
        let same = parent.byte_range() == node.byte_range();
        let field = FIELDS.contains(&parent.kind())
            && parent.end_byte() == node.end_byte()
            && parent.start_byte() < node.start_byte();
        if !same && !field {
            break;
        }
        from = parent.start_byte();
        node = parent;
    }
    let start = text.byte_to_char(from as usize);
    let text = text.byte_slice(from as usize..to as usize).to_string();
    Some((text.split_whitespace().collect(), start))
}

/// The variable an expression starts with and the fields taken from it, when it is nothing
/// but that: `order.items` is `order` and `items`.
pub fn fields(expression: &str) -> Option<(String, Vec<String>)> {
    let plain = expression.replace("?.", ".").replace("->", ".");
    let mut names = plain.split('.').map(str::to_owned);
    let first = names.next().filter(|name| is_name(name))?;
    let rest: Vec<String> = names.collect();
    rest.iter()
        .all(|name| !name.is_empty() && name.chars().all(is_word))
        .then_some((first, rest))
}

fn is_function(kind: &str) -> bool {
    // the declaration of one (`function_declarator`) isn't its body
    let whole = !kind.contains("declarator") && !kind.contains("type") && !kind.contains("call");
    whole
        && [
            "function",
            "func_literal",
            "method",
            "closure",
            "lambda",
            "constructor",
        ]
        .iter()
        .any(|function| kind.contains(function))
}

/// Whether what is declared in a node can't be seen after it.
fn is_scope(kind: &str) -> bool {
    is_function(kind)
        || kind.ends_with("block")
        || kind.ends_with("body")
        || [
            "arrow_function",
            "case_clause",
            "catch_clause",
            "compound_statement",
            "do_statement",
            "else_clause",
            "for_expression",
            "for_in_statement",
            "for_range_loop",
            "for_statement",
            "if_expression",
            "if_statement",
            "match_arm",
            "switch_statement",
            "try_statement",
            "while_expression",
            "while_statement",
        ]
        .contains(&kind)
}

fn lines_of(text: RopeSlice, node: &Node) -> Range<usize> {
    let end = (node.end_byte() as usize).min(text.len_bytes());
    text.byte_to_line(node.start_byte() as usize)..text.byte_to_line(end) + 1
}

fn line_leaf<'a>(syntax: &'a Syntax, text: RopeSlice<'_>, line: usize) -> Option<Node<'a>> {
    if line >= text.len_lines() {
        return None;
    }
    leaf(syntax, text, super::cursors::text_start(text, line))
}

/// The lines of the function around `line`, the outermost one: a closure sees the variables of
/// the function it is in. `None` outside any, or without a syntax tree.
pub fn function_around(doc: &Document, line: usize) -> Option<Range<usize>> {
    let text = doc.text().slice(..);
    let mut node = line_leaf(doc.syntax()?, text, line);
    let mut function = None;
    while let Some(here) = node {
        if is_function(here.kind()) {
            function = Some(lines_of(text, &here));
        }
        node = here.parent();
    }
    function
}

/// The lines where what is declared at `at` can be seen: the declaration's own line and what
/// follows it in its block, and with `function` in its whole function.
pub fn scope_of(doc: &Document, at: usize, function: bool) -> Range<usize> {
    let text = doc.text().slice(..);
    let line = text.char_to_line(at);
    let mut node = doc.syntax().and_then(|syntax| leaf(syntax, text, at));
    while let Some(here) = node {
        let kind = here.kind();
        if is_function(kind) || (!function && is_scope(kind)) {
            return line..lines_of(text, &here).end.max(line + 1);
        }
        node = here.parent();
    }
    line..text.len_lines()
}

/// Where `name` stands as a word of its own in `lines`, in the code.
pub fn occurrences(doc: &Document, name: &str, lines: Range<usize>) -> Vec<usize> {
    let text = doc.text().slice(..);
    let end = lines.end.min(text.len_lines());
    let syntax = doc.syntax();
    let mut found = Vec::new();
    for line in lines.start.min(end)..end {
        let start = text.line_to_char(line);
        let content = text.line(line).to_string();
        for (byte, _) in content.match_indices(name) {
            let before = content[..byte].chars().next_back();
            let after = content[byte + name.len()..].chars().next();
            if before.is_some_and(is_word) || after.is_some_and(is_word) {
                continue;
            }
            let at = start + content[..byte].chars().count();
            let prose = syntax
                .and_then(|syntax| leaf(syntax, text, at))
                .is_some_and(|node| is_prose(&node));
            if !prose {
                found.push(at);
            }
        }
    }
    found
}
