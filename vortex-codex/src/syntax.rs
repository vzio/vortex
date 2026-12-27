//! What tree-sitter says of a file, from its `tags.scm` query (data, never per-language code):
//!
//! - **definitions**, nested by their ranges: the file's skeleton before (or without) its
//!   document symbols;
//! - **`@test`**: the tests, functions and whole modules, with their `@name`;
//! - **`@import`**: the names a file imports, where a language server's go-to-definition tells
//!   which file (or package) they come from;
//! - **`@reference.call`**: call sites, to count the calls a call hierarchy didn't resolve;
//! - **`@entry`**: where the program starts, mostly names of functions (`main`);
//! - **`@public`**: the names visible outside their file or module (patterns without a
//!   definition, so other users of the query skip them). A query with the capture says that
//!   every other name is private; without it, visibility is unknown;
//! - **`@branches`** and **`@branch`**: a function whose branches the query counts, whole, with its
//!   `@name`, and each branch.

use std::path::Path;

use vortex_core::syntax::{Loader, QueryMatchIterEvent};
use vortex_core::{Rope, Syntax};
use vortex_lsp::{util::pos_to_lsp_pos, OffsetEncoding};

use vortex_codex_layout::SymbolKind;

use crate::model::{Span, Symbol};
use crate::scan::{Counts, Name};

/// A place tree-sitter found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Where to ask a server about it (inside quotes, for an imported path).
    pub at: (u32, u32),
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sites {
    pub definitions: Vec<Symbol>,
    /// The tests (`@test`), whole, and the positions of their names.
    pub tests: Vec<Span>,
    pub test_names: std::collections::HashSet<(u32, u32)>,
    pub imports: Vec<Site>,
    pub calls: Vec<Site>,
    /// Where the program starts (`@entry`): the positions of names, or of what says it without one.
    pub entries: std::collections::HashSet<(u32, u32)>,
    /// The positions of the public names, when the query knows (`@public`).
    pub public: Option<std::collections::HashSet<(u32, u32)>>,
    /// Those of them that are public only inside their package (`@public.package`).
    pub internal: std::collections::HashSet<(u32, u32)>,
    /// The branches of each function that the query counts them of, by its name's position.
    pub branches: std::collections::HashMap<(u32, u32), u32>,
}

struct Definition {
    name: String,
    kind: String,
    range: std::ops::Range<u32>,
    span: Span,
    name_at: (u32, u32),
}

/// How many import sites (its `@import` captures) and symbols (its definitions) `text`, the file
/// at `path`, has, and the symbols' names; `None` when its language has no tags query.
pub fn counts(loader: &Loader, path: &Path, text: &Rope) -> Option<Counts> {
    fn add(symbols: &[Symbol], tests: &[Span], names: &mut Vec<Name>) {
        for symbol in symbols {
            let at = symbol.name_at;
            let within = |span: &Span| span.start.0 <= at.0 && at.0 <= span.end.0;
            names.push(Name {
                name: symbol.name.as_str().into(),
                at,
                what: symbol.what,
                test: tests.iter().any(within),
            });
            add(&symbol.children, tests, names);
        }
    }
    let sites = sites(loader, path, text, OffsetEncoding::Utf8)?;
    let mut names = Vec::new();
    add(&sites.definitions, &sites.tests, &mut names);
    names.shrink_to_fit();
    Some(Counts {
        entry: !sites.entries.is_empty(),
        imports: sites.imports.len() as u32,
        symbols: names.len() as u32,
        names,
        tests: crate::scan::lines_in(text, &sites.tests),
        generated: crate::scan::is_generated(text),
    })
}

/// The sites of `text`, the file at `path`; `None` when its language has no tags query.
pub fn sites(loader: &Loader, path: &Path, text: &Rope, encoding: OffsetEncoding) -> Option<Sites> {
    let language = loader.language_for_filename(path)?;
    loader.tag_query(language)?;
    let syntax = Syntax::new(text.slice(..), language, loader).ok()?;
    Some(sites_in(loader, &syntax, text, encoding))
}

/// [`sites`] of a text already parsed.
pub fn sites_in(loader: &Loader, syntax: &Syntax, text: &Rope, encoding: OffsetEncoding) -> Sites {
    let position = |byte: u32| {
        let char = text.byte_to_char(byte as usize);
        let pos = pos_to_lsp_pos(text, char, encoding);
        (pos.line, pos.character)
    };
    let mut sites = Sites::default();
    let mut definitions = Vec::new();
    let (mut functions, mut branches) = (Vec::new(), Vec::new());
    let mut matches = syntax.tags(text.slice(..), loader, ..);
    // the layer of the file itself, before any injection
    let file_layer = matches.current_layer();
    while let Some(event) = matches.next() {
        let QueryMatchIterEvent::Match(found) = event else {
            continue;
        };
        let Some(query) = loader.tag_query(matches.current_language()) else {
            continue;
        };
        let query = &query.query;
        let name_capture = query.get_capture("name");
        if query.get_capture("public").is_some() && sites.public.is_none() {
            sites.public = Some(Default::default());
        }
        let mut test: Option<std::ops::Range<u32>> = None;
        let mut definition = None;
        let mut call = None;
        let mut name = None;
        let mut counted = None;
        for node in found.nodes.iter() {
            let capture = query.capture_name(node.capture);
            let range = node.node.byte_range();
            if let Some(kind) = capture.strip_prefix("definition.") {
                definition = Some((kind.to_string(), range));
            } else if capture == "test" {
                // with its attributes, when the query captures them too
                test = Some(match test {
                    Some(test) => test.start.min(range.start)..test.end.max(range.end),
                    None => range,
                });
            } else if capture == "reference.call" {
                call = Some(range);
            } else if capture == "import" {
                let start = text.byte_to_char(range.start as usize);
                let end = text.byte_to_char(range.end as usize);
                let written = text.slice(start..end).to_string();
                // a quoted path: ask inside the quotes
                let inside = written.starts_with(['"', '\'', '<', '`']) as u32;
                let at = position(range.start + inside);
                sites.imports.push(Site {
                    at,
                    text: written.trim_matches(['"', '\'', '<', '>', '`']).to_string(),
                });
            } else if capture == "public" {
                if let Some(public) = &mut sites.public {
                    public.insert(position(range.start));
                }
            } else if capture == "entry" && matches.current_layer() == file_layer {
                // quoted code (a macro's tokens, a documentation example) starts nothing
                sites.entries.insert(position(range.start));
            } else if capture == "public.package" {
                sites.internal.insert(position(range.start));
            } else if capture == "branch" {
                branches.push(range.start);
            } else if capture == "branches" {
                counted = Some(range);
            } else if Some(node.capture) == name_capture {
                name = Some(range);
            }
        }
        if let (Some(range), Some(name)) = (counted, &name) {
            functions.push((range, position(name.start)));
            continue;
        }
        let slice = |range: &std::ops::Range<u32>| {
            let start = text.byte_to_char(range.start as usize);
            let end = text.byte_to_char(range.end as usize);
            text.slice(start..end).to_string()
        };
        if let Some(range) = test {
            sites.tests.push(Span {
                start: position(range.start),
                end: position(range.end),
            });
            let name = name.map(|name| position(name.start));
            sites.test_names.extend(name);
            continue;
        }
        if let Some(range) = call {
            let at = name.clone().unwrap_or(range);
            sites.calls.push(Site {
                at: position(at.start),
                text: slice(&at),
            });
        } else if let Some((kind, range)) = definition {
            let name_range = name.unwrap_or_else(|| range.clone());
            definitions.push(Definition {
                name: slice(&name_range),
                kind,
                span: Span {
                    start: position(range.start),
                    end: position(range.end),
                },
                name_at: position(name_range.start),
                range,
            });
        }
    }
    // a query that says only the name of a function may say elsewhere where its body is
    let bodies: std::collections::HashMap<_, _> = functions
        .iter()
        .map(|(range, name)| (*name, range))
        .collect();
    for definition in &mut definitions {
        let body = bodies.get(&definition.name_at);
        if let Some(body) = body.filter(|_| is_callable(&definition.kind)) {
            let range = &definition.range;
            if body.start <= range.start && body.end > range.end {
                definition.span = Span {
                    start: position(body.start),
                    end: position(body.end),
                };
                definition.range = (*body).clone();
            }
        }
    }
    definitions.sort_by_key(|definition| {
        (
            definition.range.start,
            std::cmp::Reverse(definition.range.end),
        )
    });
    definitions.dedup_by(|later, earlier| later.range == earlier.range);
    let mut definitions = definitions.into_iter().peekable();
    sites.definitions = nest(&mut definitions, None);
    sites.branches = branches_of(functions, branches);
    let mut definitions = std::mem::take(&mut sites.definitions);
    sites.mark(&mut definitions);
    sites.definitions = definitions;
    sites.imports.dedup();
    sites
}

impl Sites {
    /// Says of `symbols`, a server's or the query's own definitions, what the query says of the
    /// names at their positions.
    pub fn mark(&self, symbols: &mut [Symbol]) {
        // a name that a function was given to is a function, whatever a server calls it
        let mut functions = Vec::new();
        crate::lsp::collect_callables(&self.definitions, &mut functions);
        let functions: std::collections::HashSet<_> =
            functions.iter().map(|function| function.name_at).collect();
        each(symbols, &|symbol| {
            symbol.callable |= functions.contains(&symbol.name_at);
        });
        crate::lsp::settle_functions(symbols);
        each(symbols, &|symbol| {
            symbol.test = self.test_names.contains(&symbol.name_at);
        });
        let public = self.public.as_ref();
        each(symbols, &|symbol| {
            symbol.branches = self.branches.get(&symbol.name_at).copied();
        });
        if let Some(public) = public {
            mark_public(symbols, public);
        }
        each(symbols, &|symbol| {
            symbol.entry = self.entries.contains(&symbol.name_at);
        });
    }
}

/// Sets each symbol's visibility from the positions of the public names: a symbol whose name
/// starts at one is public, any other private (a server's symbols, matched by their names'
/// positions, or the query's own definitions).
pub fn mark_public(symbols: &mut [Symbol], public: &std::collections::HashSet<(u32, u32)>) {
    each(symbols, &|symbol| {
        symbol.public = Some(public.contains(&symbol.name_at));
    });
}

/// Runs `f` on each of `symbols` and everything in them.
fn each(symbols: &mut [Symbol], f: &impl Fn(&mut Symbol)) {
    for symbol in symbols {
        f(symbol);
        each(&mut symbol.children, f);
    }
}

/// How many of `branches` are in each of `functions` and in no function inside it, by the position
/// of its name.
fn branches_of(
    mut functions: Vec<(std::ops::Range<u32>, (u32, u32))>,
    mut branches: Vec<u32>,
) -> std::collections::HashMap<(u32, u32), u32> {
    functions.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    branches.sort_unstable();
    branches.dedup();
    let mut counts: std::collections::HashMap<_, _> =
        functions.iter().map(|&(_, name)| (name, 0)).collect();
    // the functions around the place reached, the innermost last
    let mut around: Vec<&(std::ops::Range<u32>, (u32, u32))> = Vec::new();
    let mut functions = functions.iter().peekable();
    for branch in branches {
        while let Some(function) = functions.next_if(|(range, _)| range.start <= branch) {
            around.retain(|(range, _)| range.end > function.0.start);
            around.push(function);
        }
        around.retain(|(range, _)| range.end > branch);
        if let Some(count) = around.last().and_then(|(_, name)| counts.get_mut(name)) {
            *count += 1;
        }
    }
    counts
}

fn is_callable(kind: &str) -> bool {
    matches!(kind, "function" | "method" | "macro")
}

/// What a tags query's `definition.<kind>` capture says a definition is.
fn what(kind: &str) -> SymbolKind {
    match kind {
        "module" => SymbolKind::Module,
        "class" => SymbolKind::Class,
        "struct" => SymbolKind::Struct,
        "enum" => SymbolKind::Enum,
        "interface" => SymbolKind::Interface,
        "type" => SymbolKind::TypeAlias,
        "constant" => SymbolKind::Constant,
        "variable" => SymbolKind::Variable,
        "field" => SymbolKind::Field,
        "function" => SymbolKind::Function,
        "method" => SymbolKind::Method,
        "macro" => SymbolKind::Macro,
        "section" => SymbolKind::Section,
        _ => SymbolKind::Unknown,
    }
}

fn nest(
    definitions: &mut std::iter::Peekable<impl Iterator<Item = Definition>>,
    parent: Option<&std::ops::Range<u32>>,
) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    while let Some(definition) =
        definitions.next_if(|next| parent.is_none_or(|parent| next.range.end <= parent.end))
    {
        let children = nest(definitions, Some(&definition.range));
        let callable = is_callable(&definition.kind);
        symbols.push(Symbol {
            name: definition.name,
            what: what(&definition.kind),
            container: !callable && !children.is_empty(),
            callable,
            span: definition.span,
            name_at: definition.name_at,
            interface: definition.kind == "interface",
            children,
            ..Symbol::default()
        });
    }
    symbols
}

#[cfg(test)]
mod tests {

    use super::*;

    fn find<'a>(symbols: &'a [Symbol], name: &str) -> Option<&'a Symbol> {
        symbols.iter().find_map(|symbol| {
            if symbol.name == name {
                Some(symbol)
            } else {
                find(&symbol.children, name)
            }
        })
    }

    #[test]
    fn public_names_in_eight_languages() {
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        // (file, source, a public name, a private name); every grammar is built in the
        // runtime directory of this repository.
        let cases = [
            ("x.rs", "pub fn shown() {}\nfn hidden() {}\n", "shown", "hidden"),
            (
                "x.ts",
                "export function shown() {}\nfunction hidden() {}\n",
                "shown",
                "hidden",
            ),
            (
                "x.js",
                "export function shown() {}\nfunction hidden() {}\nexport const kept = () => {};\nconst lost = () => {};\n",
                "shown",
                "hidden",
            ),
            (
                "x.js",
                "export const shown = () => {};\nconst hidden = () => {};\n",
                "shown",
                "hidden",
            ),
            ("x.go", "package x\nfunc Shown() {}\nfunc hidden() {}\n", "Shown", "hidden"),
            ("x.c", "int shown(void) { return 0; }\nstatic int hidden(void) { return 1; }\n", "shown", "hidden"),
            ("x.h", "int shown(void);\nstatic int hidden(void);\n", "shown", "hidden"),
            ("x.cpp", "int shown() { return 0; }\nstatic int hidden() { return 1; }\n", "shown", "hidden"),
            (
                "x.lua",
                "function M.shown() end\nfunction M:method() end\nlocal function hidden() end\n",
                "shown",
                "hidden",
            ),
            (
                "x.lua",
                "function M:shown() end\nlocal function hidden() end\n",
                "shown",
                "hidden",
            ),
            (
                "x.py",
                "def shown():\n    pass\n\ndef _hidden():\n    pass\n\nclass C:\n    def __init__(self):\n        pass\n    def _private(self):\n        pass\n",
                "shown",
                "_hidden",
            ),
            (
                "x.java",
                "public class Shown {\n    public void run() {}\n    void hidden() {}\n}\nclass Other {}\n",
                "Shown",
                "Other",
            ),
        ];
        for (file, text, public, private) in cases {
            let sites = sites(
                &loader,
                Path::new(file),
                &Rope::from(text),
                OffsetEncoding::Utf8,
            )
            .unwrap_or_else(|| panic!("{file}: no tags query"));
            let got = |name: &str| {
                find(&sites.definitions, name)
                    .unwrap_or_else(|| {
                        panic!("{file}: no definition {name}: {:?}", sites.definitions)
                    })
                    .public
            };
            assert_eq!(got(public), Some(true), "{file}: {public}");
            assert_eq!(got(private), Some(false), "{file}: {private}");
        }
        let python = "class C:\n    def __init__(self):\n        pass\n    def _private(self):\n        pass\n";
        let found = sites(
            &loader,
            Path::new("x.py"),
            &Rope::from(python),
            OffsetEncoding::Utf8,
        )
        .unwrap();
        assert_eq!(
            find(&found.definitions, "__init__").unwrap().public,
            Some(true)
        );
        assert_eq!(
            find(&found.definitions, "_private").unwrap().public,
            Some(false)
        );
        let rust = "pub(crate) fn inner() {}\npub(super) struct S;\npub fn outer() {}\n";
        let found = sites(
            &loader,
            Path::new("x.rs"),
            &Rope::from(rust),
            OffsetEncoding::Utf8,
        )
        .unwrap();
        let internal = |name: &str| {
            let at = find(&found.definitions, name).unwrap().name_at;
            found.internal.contains(&at)
        };
        assert!(internal("inner") && internal("S") && !internal("outer"));
        let java = "public class Shown {\n    public void run() {}\n    void hidden() {}\n}\n";
        let found = sites(
            &loader,
            Path::new("x.java"),
            &Rope::from(java),
            OffsetEncoding::Utf8,
        )
        .unwrap();
        assert_eq!(find(&found.definitions, "run").unwrap().public, Some(true));
        assert_eq!(
            find(&found.definitions, "hidden").unwrap().public,
            Some(false)
        );
    }

    #[test]
    fn a_definition_keeps_what_the_query_calls_it() {
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let text = "mod cycles {\n    pub fn run() {}\n}\nconst MAX: usize = 3;\nstruct Point { x: i32 }\nenum Mode { A }\ntrait Shape {}\n";
        let found = sites(
            &loader,
            Path::new("x.rs"),
            &Rope::from(text),
            OffsetEncoding::Utf8,
        )
        .unwrap();
        let what = |name: &str| find(&found.definitions, name).unwrap().what;
        assert_eq!(what("cycles"), SymbolKind::Module);
        assert_eq!(what("run"), SymbolKind::Function);
        assert_eq!(what("MAX"), SymbolKind::Constant);
        assert_eq!(what("Point"), SymbolKind::Struct);
        assert_eq!(what("Mode"), SymbolKind::Enum);
        assert_eq!(what("Shape"), SymbolKind::Interface);
    }

    #[test]
    fn methods_are_definitions_whatever_the_query_calls_them() {
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        // (file, source, the methods, the type they are in as the text has it)
        let cases: [(&str, &str, &[&str], Option<&str>); 6] = [
            (
                "x.go",
                "package x\n\ntype T struct{}\n\n// Doc.\nfunc (t *T) Shown() {}\n\nfunc (t T) hidden() {}\n",
                &["Shown", "hidden"],
                None,
            ),
            (
                "x.rb",
                "class T\n  # Doc.\n  def one\n  end\n\n  def self.two\n  end\nend\n",
                &["one", "two"],
                Some("T"),
            ),
            (
                "x.ts",
                "class T {\n  one() {}\n  two() {}\n}\n",
                &["one", "two"],
                Some("T"),
            ),
            (
                "x.js",
                "class T {\n  one() {}\n  two() {}\n}\n",
                &["one", "two"],
                Some("T"),
            ),
            (
                "x.cs",
                "class T {\n  void One() {}\n  void Two() {}\n}\n",
                &["One", "Two"],
                Some("T"),
            ),
            (
                "x.rs",
                "struct T;\nimpl T {\n    fn one(&self) {}\n    fn two(&self) {}\n}\n",
                &["one", "two"],
                None,
            ),
        ];
        for (file, text, methods, container) in cases {
            let sites = sites(
                &loader,
                Path::new(file),
                &Rope::from(text),
                OffsetEncoding::Utf8,
            )
            .unwrap_or_else(|| panic!("{file}: no tags query"));
            let within = match container {
                Some(name) => &find(&sites.definitions, name).unwrap().children,
                None => &sites.definitions,
            };
            for method in methods {
                let found = within.iter().find(|symbol| symbol.name == *method);
                assert!(
                    found.is_some_and(|symbol| symbol.callable),
                    "{file}: {method}: {:?}",
                    sites.definitions
                );
            }
        }
    }

    /// C's query captures the name of a function alone; its body is part of it all the same.
    #[test]
    fn a_function_reaches_to_the_end_of_its_body() {
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let text = "static int *\none(int a)\n{\n  return two(a);\n}\n\n#define THREE 3\n";
        let found = sites(
            &loader,
            Path::new("a.c"),
            &Rope::from(text),
            OffsetEncoding::Utf8,
        )
        .unwrap();
        let one = find(&found.definitions, "one").unwrap();
        assert_eq!((one.span.start, one.span.end), ((0, 0), (4, 1)));
        assert_eq!(one.name_at, (1, 0));
    }
}
