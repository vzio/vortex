//! How things are named and counted: a node's name, what it holds, how long it is, and a text cut to
//! the room there is.

use crate::graph::{Graph, Kind, NodeId, SymbolKind};

/// The mark of a line cut short.
pub const CUT: char = '~';

/// `1234` as `1234`, `12345` as `12.3k`, `1234567` as `1.2M`.
pub fn count(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{:.1}k", n as f64 / 1000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

/// A size on disk: `512 B`, `14 KB`, `1.2 MB`.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", (bytes + 512) / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// `1 caller`, `0 callers`, `12.3k callers`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

/// The lines of code of a node and everything under it (a file's own; a symbol's own).
/// What a folder holding another repository says before its contents are scanned.
pub const NOT_SCANNED: &str = "repository, not scanned";

/// A node's name as a card says it: a folder ends with `/`, something possibly incomplete
/// with ` ?`.
pub fn title(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut name = node.name.clone();
    if node.kind == Kind::Folder {
        name.push('/');
    }
    if node.kind == Kind::Member && node.callable && node.detail.is_none() {
        name.push_str("()");
    }
    if node.incomplete {
        name.push_str(" ?");
    }
    name
}

/// What a container holds, when it says so: a module its items (`module, 3 items`), a type its
/// methods (`4 methods`); `None` for a type without methods (never `0 methods`).
pub fn holds(graph: &Graph, id: NodeId) -> Option<String> {
    let node = graph.node(id);
    if node.what == SymbolKind::Module {
        let items = node.children.len() as u64;
        return Some(match items {
            0 => "module".to_string(),
            n => format!("module, {}", plural(n, "item", "items")),
        });
    }
    let methods = node
        .children
        .iter()
        .filter(|&&child| graph.node(child).callable)
        .count() as u64;
    (methods > 0).then(|| plural(methods, "method", "methods"))
}

/// A symbol's lines, and of a function how many ways there are through it, its branches and one
/// more: `120 loc, 34 branches`. The branches only where the language's query counts them.
pub fn length(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut length = format!("{} loc", count(node.lines as u64));
    if let Some(branches) = node.branches.filter(|_| node.callable) {
        let branches = plural(branches as u64 + 1, "branch", "branches");
        length += &format!(", {branches}");
    }
    length
}

/// `text` cut to `width` characters, the last one [`CUT`] when cut.
pub fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push(CUT);
    out
}

/// The mark that leading folders were dropped from a path.
pub const MORE: &str = ".../";

/// A path trimmed to `width` characters at whole segments: the leading folders give way to
/// `.../` (`.../auth/login.rs`), as many trailing ones kept as fit, and the last one (the file's
/// name, or the folder's) always whole. When not even `.../name` fits, the name alone; only
/// when the name alone is wider than `width` is it cut, at its end, with [`CUT`]. A trailing
/// `/` (a folder) and a leading `.../` (an already trimmed path) are kept as they are.
pub fn trim_path(path: &str, width: usize) -> String {
    let length = |text: &str| text.chars().count();
    if length(path) <= width {
        return path.to_string();
    }
    let bare = path.strip_prefix(MORE).unwrap_or(path);
    let tail = if bare.ends_with('/') { "/" } else { "" };
    let parts: Vec<&str> = bare.trim_end_matches('/').split('/').collect();
    // the most trailing segments that fit after `.../`, at least the last
    for from in 1..parts.len() {
        let rest = parts[from..].join("/") + tail;
        if length(MORE) + length(&rest) <= width {
            return format!("{MORE}{rest}");
        }
    }
    let name = parts.last().copied().unwrap_or("").to_string() + tail;
    cut(&name, width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Facts;

    #[test]
    fn only_one_is_singular() {
        assert_eq!(plural(1, "caller", "callers"), "1 caller");
        assert_eq!(plural(0, "caller", "callers"), "0 callers");
        assert_eq!(plural(2, "caller", "callers"), "2 callers");
        assert_eq!(plural(12_345, "caller", "callers"), "12.3k callers");
    }

    #[test]
    fn trimmed_paths_drop_whole_segments_and_keep_the_name() {
        let path = "vortex-term/src/codex/screen.rs";
        assert_eq!(trim_path(path, 40), path);
        assert_eq!(trim_path(path, 31), path);
        assert_eq!(trim_path(path, 30), ".../src/codex/screen.rs");
        assert_eq!(trim_path(path, 23), ".../src/codex/screen.rs");
        assert_eq!(trim_path(path, 22), ".../codex/screen.rs");
        assert_eq!(trim_path(path, 19), ".../codex/screen.rs");
        assert_eq!(trim_path(path, 18), ".../screen.rs");
        assert_eq!(trim_path(path, 13), ".../screen.rs");
        // not even `.../name`: the name alone, whole
        assert_eq!(trim_path(path, 12), "screen.rs");
        assert_eq!(trim_path(path, 9), "screen.rs");
        // a name longer than the width is cut at its end, as a last resort
        assert_eq!(trim_path(path, 8), "screen.~");
        assert_eq!(
            trim_path("a/averyveryverylongname.rs", 14),
            "averyveryvery~"
        );
        assert_eq!(trim_path("a/b/c.rs", 1), "~");
        // a trimmed path trims again, a folder keeps its slash
        assert_eq!(
            trim_path(".../src/modules/auth/login.rs", 24),
            ".../auth/login.rs"
        );
        assert_eq!(trim_path("vortex-codex-layout/src/", 12), ".../src/");
        assert_eq!(trim_path("vortex-codex-layout/src/", 5), "src/");
        // never a name cut in the middle of a path
        for width in 1..40 {
            let text = trim_path(path, width);
            assert!(text.chars().count() <= width, "{text}");
            assert!(!text.contains(".../") || !text.contains(CUT), "{text}");
        }
    }

    #[test]
    fn a_module_says_what_it_holds_and_never_zero_methods() {
        let mut graph = Graph::new("demo");
        let file = graph.file("src/lib.rs", 200);
        let module = graph.symbol(file, Kind::Type, "cycles", 60);
        graph.set_what(module, SymbolKind::Module);
        for name in ["one", "two", "three"] {
            graph.symbol(module, Kind::Member, name, 5);
        }
        // a struct without methods: its detail, or its kind and lines
        let plain = graph.symbol(file, Kind::Type, "Plain", 12);
        graph.set_what(plain, SymbolKind::Struct);
        let typed = graph.symbol(file, Kind::Type, "Typed", 12);
        graph.set_detail(typed, Some("struct Typed".into()));
        let unknown = graph.symbol(file, Kind::Type, "Odd", 4);
        // a type with methods: unchanged
        let app = graph.symbol(file, Kind::Type, "App", 40);
        graph.set_what(app, SymbolKind::Struct);
        for name in ["new", "run"] {
            let method = graph.symbol(app, Kind::Member, name, 5);
            graph.set_callable(method, true);
        }
        let facts = Facts::new(&graph);
        for id in [module, plain, typed, unknown, app] {
            assert!(!crate::index::compact_line(&graph, id).contains("0 methods"));
            assert!(!crate::index::full_lines_of(&graph, &facts, id)
                .join(" ")
                .contains("0 methods"));
        }
        assert_eq!(
            crate::index::compact_line(&graph, module),
            "module, 3 items, 60 loc"
        );
        assert_eq!(crate::index::compact_line(&graph, plain), "struct, 12 loc");
    }
}
