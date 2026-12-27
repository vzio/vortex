//! What Codex asks a language server, by what the server advertises (never by its name), and
//! how answers become the model's [`Symbol`]s and [`Found`] edges. Shared by the map and the
//! measurement harness, so the harness measures the map's own requests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use vortex_codex_layout::SymbolKind;
use vortex_core::syntax::config::RootMarkers;
use vortex_lsp::{lsp, Client};

use crate::model::{Found, Incomplete, Part, Span, Symbol, Target};
use crate::syntax::Site;

/// The requests Codex uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    DocumentSymbols,
    Definition,
    CallHierarchy,
    References,
    TypeHierarchy,
    /// `textDocument/implementation`: the implementations of a trait, an interface, or a method
    /// of one (the Bibliography's Implementations).
    Implementation,
    /// `textDocument/typeDefinition` (the Bibliography's Type definition).
    TypeDefinition,
    /// `textDocument/hover`: a used part's documentation.
    Hover,
    /// `textDocument/completion`: what a package offers ([`crate::available`]).
    Completion,
    /// `workspace/symbol`: where it is.
    WorkspaceSymbols,
}

/// Whether the server advertises `ask`.
pub fn supports(client: &Client, ask: Ask) -> bool {
    let capabilities = client.capabilities();
    fn advertised<T>(provider: Option<&lsp::OneOf<bool, T>>) -> bool {
        matches!(
            provider,
            Some(lsp::OneOf::Left(true) | lsp::OneOf::Right(_))
        )
    }
    match ask {
        Ask::DocumentSymbols => advertised(capabilities.document_symbol_provider.as_ref()),
        Ask::Definition => advertised(capabilities.definition_provider.as_ref()),
        Ask::References => advertised(capabilities.references_provider.as_ref()),
        Ask::CallHierarchy => matches!(
            capabilities.call_hierarchy_provider,
            Some(
                lsp::CallHierarchyServerCapability::Simple(true)
                    | lsp::CallHierarchyServerCapability::Options(_)
            )
        ),
        Ask::Implementation => matches!(
            capabilities.implementation_provider,
            Some(
                lsp::ImplementationProviderCapability::Simple(true)
                    | lsp::ImplementationProviderCapability::Options(_)
            )
        ),
        Ask::TypeDefinition => matches!(
            capabilities.type_definition_provider,
            Some(
                lsp::TypeDefinitionProviderCapability::Simple(true)
                    | lsp::TypeDefinitionProviderCapability::Options(_)
            )
        ),
        Ask::Hover => matches!(
            capabilities.hover_provider,
            Some(
                lsp::HoverProviderCapability::Simple(true)
                    | lsp::HoverProviderCapability::Options(_)
            )
        ),
        Ask::Completion => capabilities.completion_provider.is_some(),
        Ask::WorkspaceSymbols => advertised(capabilities.workspace_symbol_provider.as_ref()),
        Ask::TypeHierarchy => !matches!(
            capabilities.type_hierarchy_provider,
            None | Some(lsp::TypeHierarchyServerCapability::Simple(false))
        ),
    }
}

fn document(uri: &lsp::Url) -> lsp::TextDocumentIdentifier {
    lsp::TextDocumentIdentifier { uri: uri.clone() }
}

fn position(at: (u32, u32)) -> lsp::Position {
    lsp::Position {
        line: at.0,
        character: at.1,
    }
}

fn span(range: lsp::Range) -> Span {
    Span {
        start: (range.start.line, range.start.character),
        end: (range.end.line, range.end.character),
    }
}

fn container(kind: lsp::SymbolKind) -> bool {
    matches!(
        kind,
        lsp::SymbolKind::CLASS
            | lsp::SymbolKind::STRUCT
            | lsp::SymbolKind::INTERFACE
            | lsp::SymbolKind::ENUM
            | lsp::SymbolKind::MODULE
            | lsp::SymbolKind::NAMESPACE
            | lsp::SymbolKind::OBJECT
    )
}

/// What a server's symbol kind says a symbol is.
fn what(kind: lsp::SymbolKind) -> SymbolKind {
    match kind {
        lsp::SymbolKind::MODULE | lsp::SymbolKind::NAMESPACE | lsp::SymbolKind::PACKAGE => {
            SymbolKind::Module
        }
        lsp::SymbolKind::CLASS => SymbolKind::Class,
        lsp::SymbolKind::STRUCT => SymbolKind::Struct,
        lsp::SymbolKind::ENUM => SymbolKind::Enum,
        lsp::SymbolKind::INTERFACE => SymbolKind::Interface,
        lsp::SymbolKind::OBJECT => SymbolKind::Object,
        lsp::SymbolKind::CONSTANT | lsp::SymbolKind::ENUM_MEMBER => SymbolKind::Constant,
        lsp::SymbolKind::VARIABLE
        | lsp::SymbolKind::STRING
        | lsp::SymbolKind::NUMBER
        | lsp::SymbolKind::BOOLEAN
        | lsp::SymbolKind::ARRAY
        | lsp::SymbolKind::KEY
        | lsp::SymbolKind::NULL => SymbolKind::Variable,
        lsp::SymbolKind::FIELD | lsp::SymbolKind::PROPERTY | lsp::SymbolKind::EVENT => {
            SymbolKind::Field
        }
        lsp::SymbolKind::FUNCTION | lsp::SymbolKind::OPERATOR => SymbolKind::Function,
        lsp::SymbolKind::METHOD | lsp::SymbolKind::CONSTRUCTOR => SymbolKind::Method,
        lsp::SymbolKind::TYPE_PARAMETER => SymbolKind::TypeAlias,
        _ => SymbolKind::Unknown,
    }
}

fn callable(kind: lsp::SymbolKind) -> bool {
    matches!(
        kind,
        lsp::SymbolKind::FUNCTION | lsp::SymbolKind::METHOD | lsp::SymbolKind::CONSTRUCTOR
    )
}

/// A file's symbols, nested. Servers that answer flat lists get them nested by ranges.
pub async fn document_symbols(client: &Client, uri: &lsp::Url) -> Result<Vec<Symbol>> {
    let answer = client
        .cancellable_call::<lsp::request::DocumentSymbolRequest>(&lsp::DocumentSymbolParams {
            text_document: document(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    fn nested(symbol: lsp::DocumentSymbol) -> Symbol {
        let children: Vec<Symbol> = symbol
            .children
            .unwrap_or_default()
            .into_iter()
            .map(nested)
            .collect();
        Symbol {
            name: symbol.name,
            what: what(symbol.kind),
            // an impl block is an OBJECT or a NAMESPACE in some servers: anything with members
            container: container(symbol.kind) || !children.is_empty(),
            callable: callable(symbol.kind),
            span: span(symbol.range),
            name_at: (
                symbol.selection_range.start.line,
                symbol.selection_range.start.character,
            ),
            detail: symbol.detail.filter(|detail| !detail.is_empty()),
            interface: symbol.kind == lsp::SymbolKind::INTERFACE,
            children,
            ..Symbol::default()
        }
    }
    let mut symbols = match answer {
        None => Vec::new(),
        Some(lsp::DocumentSymbolResponse::Nested(symbols)) => {
            symbols.into_iter().map(nested).collect()
        }
        Some(lsp::DocumentSymbolResponse::Flat(symbols)) => {
            let mut flat: Vec<Symbol> = symbols
                .into_iter()
                .filter(|symbol| symbol.location.uri == *uri)
                .map(|symbol| Symbol {
                    interface: symbol.kind == lsp::SymbolKind::INTERFACE,
                    what: what(symbol.kind),
                    container: container(symbol.kind),
                    callable: callable(symbol.kind),
                    span: span(symbol.location.range),
                    name_at: (
                        symbol.location.range.start.line,
                        symbol.location.range.start.character,
                    ),
                    name: symbol.name,
                    ..Symbol::default()
                })
                .collect();
            flat.sort_by_key(|symbol| (symbol.span.start, std::cmp::Reverse(symbol.span.end)));
            nest_flat(flat)
        }
    };
    settle_functions(&mut symbols);
    Ok(symbols)
}

/// A function is one whatever is in it: some servers tell of its parameters and variables as of
/// the members of a type. Of what is in it only the functions and the types stay, and what holds
/// some.
pub(crate) fn settle_functions(symbols: &mut [Symbol]) {
    fn stays(symbol: &Symbol) -> bool {
        // (a variable with something in it is a container only for what is in it)
        symbol.callable || symbol.what.has_members() || symbol.children.iter().any(stays)
    }
    for symbol in symbols {
        if symbol.callable {
            symbol.container = false;
            symbol.children.retain(stays);
        }
        settle_functions(&mut symbol.children);
    }
}

/// Nests symbols sorted by start (outer first) by their spans.
fn nest_flat(flat: Vec<Symbol>) -> Vec<Symbol> {
    fn take(
        iter: &mut std::iter::Peekable<std::vec::IntoIter<Symbol>>,
        end: Option<(u32, u32)>,
    ) -> Vec<Symbol> {
        let mut out = Vec::new();
        while let Some(mut symbol) = iter.next_if(|next| end.is_none_or(|end| next.span.end <= end))
        {
            symbol.children = take(iter, Some(symbol.span.end));
            symbol.container |= !symbol.children.is_empty();
            out.push(symbol);
        }
        out
    }
    take(&mut flat.into_iter().peekable(), None)
}

fn locations(answer: Option<lsp::GotoDefinitionResponse>) -> Vec<lsp::Location> {
    match answer {
        None => Vec::new(),
        Some(lsp::GotoDefinitionResponse::Scalar(location)) => vec![location],
        Some(lsp::GotoDefinitionResponse::Array(locations)) => locations,
        Some(lsp::GotoDefinitionResponse::Link(links)) => links
            .into_iter()
            .map(|link| lsp::Location {
                uri: link.target_uri,
                range: link.target_selection_range,
            })
            .collect(),
    }
}

/// The implementations of what is at `at` (a trait, an interface, a method of one).
pub async fn implementations(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<lsp::Location>> {
    let answer = client
        .cancellable_call::<lsp::request::GotoImplementation>(&lsp::GotoDefinitionParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    Ok(locations(answer))
}

/// Where the type of what is at `at` is defined.
pub async fn type_definition(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<lsp::Location>> {
    let answer = client
        .cancellable_call::<lsp::request::GotoTypeDefinition>(&lsp::GotoDefinitionParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    Ok(locations(answer))
}

/// The places that refer to what is at `at` (its declaration left out), streamed: `batch` gets
/// each part of the answer as it arrives, the server's partial results (`$/progress` for the
/// request's partial result token) and then the rest with the response. A server that doesn't
/// stream gives it all at the end.
pub async fn references_streamed(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
    mut batch: impl FnMut(Vec<lsp::Location>),
) -> Result<()> {
    let mut partial = client.partial_results();
    let request = client.cancellable_call::<lsp::request::References>(&lsp::ReferenceParams {
        text_document_position: lsp::TextDocumentPositionParams {
            text_document: document(uri),
            position: position(at),
        },
        context: lsp::ReferenceContext {
            include_declaration: false,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: lsp::PartialResultParams {
            partial_result_token: Some(partial.token.clone()),
        },
    });
    tokio::pin!(request);
    loop {
        tokio::select! {
            biased;
            Some(value) = partial.results.recv() => {
                if let Ok(locations) = serde_json::from_value::<Vec<lsp::Location>>(value) {
                    batch(locations);
                }
            }
            answer = &mut request => {
                // partial results sent before the response arrive before it
                while let Ok(value) = partial.results.try_recv() {
                    if let Ok(locations) = serde_json::from_value::<Vec<lsp::Location>>(value) {
                        batch(locations);
                    }
                }
                batch(answer?.unwrap_or_default());
                return Ok(());
            }
        }
    }
}

/// The documentation of what is at `at`, as Markdown.
pub async fn hover(client: &Client, uri: &lsp::Url, at: (u32, u32)) -> Result<Option<lsp::Hover>> {
    Ok(client
        .cancellable_call::<lsp::request::HoverRequest>(&lsp::HoverParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
        })
        .await?)
}

/// What the server completes at `at`.
pub async fn completion(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<lsp::CompletionItem>> {
    let answer = client
        .cancellable_call::<lsp::request::Completion>(&lsp::CompletionParams {
            text_document_position: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            context: Some(lsp::CompletionContext {
                trigger_kind: lsp::CompletionTriggerKind::INVOKED,
                trigger_character: None,
            }),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    Ok(match answer {
        None => Vec::new(),
        Some(lsp::CompletionResponse::Array(items)) => items,
        Some(lsp::CompletionResponse::List(list)) => list.items,
    })
}

/// The symbols of the workspace and its packages that match `query`: their names, what they are,
/// what they are in and where.
pub async fn workspace_symbols(
    client: &Client,
    query: &str,
) -> Result<Vec<(String, SymbolKind, Option<String>, lsp::Location)>> {
    let answer = client
        .cancellable_call::<lsp::request::WorkspaceSymbolRequest>(&lsp::WorkspaceSymbolParams {
            query: query.to_string(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    Ok(match answer {
        None => Vec::new(),
        Some(lsp::WorkspaceSymbolResponse::Flat(symbols)) => symbols
            .into_iter()
            .map(|symbol| {
                let what = what(symbol.kind);
                (symbol.name, what, symbol.container_name, symbol.location)
            })
            .collect(),
        Some(lsp::WorkspaceSymbolResponse::Nested(symbols)) => symbols
            .into_iter()
            .filter_map(|symbol| match symbol.location {
                lsp::OneOf::Left(location) => {
                    let what = what(symbol.kind);
                    Some((symbol.name, what, symbol.container_name, location))
                }
                lsp::OneOf::Right(_) => None,
            })
            .collect(),
    })
}

/// Where the definition of what is at `at` is.
pub async fn definition(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<lsp::Location>> {
    let answer = client
        .cancellable_call::<lsp::request::GotoDefinition>(&lsp::GotoDefinitionParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?;
    Ok(locations(answer))
}

/// Where a call hierarchy's call sites begin.
fn begins(ranges: &[lsp::Range]) -> Vec<(u32, u32)> {
    let start = |range: &lsp::Range| (range.start.line, range.start.character);
    ranges.iter().map(start).collect()
}

/// The calls made by the function at `at`: each callee's place, and where it is called.
pub async fn outgoing_calls(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<(lsp::Location, Vec<(u32, u32)>)>> {
    let items = client
        .cancellable_call::<lsp::request::CallHierarchyPrepare>(&lsp::CallHierarchyPrepareParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
        })
        .await?
        .unwrap_or_default();
    let mut calls = Vec::new();
    for item in items {
        let outgoing = client
            .cancellable_call::<lsp::request::CallHierarchyOutgoingCalls>(
                &lsp::CallHierarchyOutgoingCallsParams {
                    item,
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                },
            )
            .await?
            .unwrap_or_default();
        for call in outgoing {
            calls.push((
                lsp::Location {
                    uri: call.to.uri,
                    range: call.to.selection_range,
                },
                begins(&call.from_ranges),
            ));
        }
    }
    Ok(calls)
}

/// The functions calling the one at `at`: where each caller's name is, and where in it the calls
/// are.
pub async fn incoming_calls(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<(lsp::Location, Vec<(u32, u32)>)>> {
    let items = client
        .cancellable_call::<lsp::request::CallHierarchyPrepare>(&lsp::CallHierarchyPrepareParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
        })
        .await?
        .unwrap_or_default();
    let mut calls = Vec::new();
    for item in items {
        let incoming = client
            .cancellable_call::<lsp::request::CallHierarchyIncomingCalls>(
                &lsp::CallHierarchyIncomingCallsParams {
                    item,
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                },
            )
            .await?
            .unwrap_or_default();
        for call in incoming {
            calls.push((
                lsp::Location {
                    uri: call.from.uri,
                    range: call.from.selection_range,
                },
                begins(&call.from_ranges),
            ));
        }
    }
    Ok(calls)
}

/// The places that refer to what is at `at` (its declaration left out).
pub async fn references(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Vec<lsp::Location>> {
    Ok(client
        .cancellable_call::<lsp::request::References>(&lsp::ReferenceParams {
            text_document_position: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            context: lsp::ReferenceContext {
                include_declaration: false,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await?
        .unwrap_or_default())
}

/// The supertypes and subtypes of the type at `at`, `None` when the server has no item there.
pub async fn type_hierarchy(
    client: &Client,
    uri: &lsp::Url,
    at: (u32, u32),
) -> Result<Option<(Vec<lsp::Location>, Vec<lsp::Location>)>> {
    let items = client
        .cancellable_call::<lsp::request::TypeHierarchyPrepare>(&lsp::TypeHierarchyPrepareParams {
            text_document_position_params: lsp::TextDocumentPositionParams {
                text_document: document(uri),
                position: position(at),
            },
            work_done_progress_params: Default::default(),
        })
        .await?
        .unwrap_or_default();
    let Some(item) = items.into_iter().next() else {
        return Ok(None);
    };
    let place = |item: lsp::TypeHierarchyItem| lsp::Location {
        uri: item.uri,
        range: item.selection_range,
    };
    let supertypes = client
        .cancellable_call::<lsp::request::TypeHierarchySupertypes>(
            &lsp::TypeHierarchySupertypesParams {
                item: item.clone(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
        )
        .await?
        .unwrap_or_default();
    let subtypes = client
        .cancellable_call::<lsp::request::TypeHierarchySubtypes>(
            &lsp::TypeHierarchySubtypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
        )
        .await?
        .unwrap_or_default();
    Ok(Some((
        supertypes.into_iter().map(place).collect(),
        subtypes.into_iter().map(place).collect(),
    )))
}

/// Where a location is for the map: a file of the repository at `root`, or a package outside
/// it, named after the nearest folder holding one of `roots` (the language's root markers,
/// `Cargo.toml`, `package.json`, from `languages.toml`), else its folder. A package installed in
/// a folder of the repository that the scan leaves out (`node_modules`, `.venv`) is outside it
/// too. A package's part is named `name` when given (what the import site says), else after the
/// word at the location.
pub fn target(
    root: &Path,
    location: &lsp::Location,
    roots: Roots<'_>,
    name: Option<&str>,
) -> Option<Target> {
    let path = location.uri.to_file_path().ok()?;
    let at = (location.range.start.line, location.range.start.character);
    if path.starts_with(root) && !roots.folders.left_out(root, path.parent()?) {
        return Some(Target::File { path, at: Some(at) });
    }
    let (package, folder) = dependency_name(root, &path, roots);
    let name = match name {
        Some(name) => Some(name.to_string()),
        None => word_at(&path, at),
    };
    let part = name.filter(|name| !name.is_empty()).map(|name| Part {
        name,
        file: folder
            .as_deref()
            .and_then(|folder| path.strip_prefix(folder).ok())
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/"),
        path: path.clone(),
        at,
        site: None,
    });
    Some(Target::Dependency {
        name: package,
        part,
    })
}

/// The word (an identifier) at `at` in the file at `path`, read from disk; `at`'s column in
/// characters (close enough for a name's start in every encoding on an ASCII line).
fn word_at(path: &Path, at: (u32, u32)) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().nth(at.0 as usize)?;
    let word: String = line
        .chars()
        .skip(at.1 as usize)
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!word.is_empty()).then_some(word)
}

/// What an import site names, as a used part of a package: its last segment
/// (`serde::Deserialize` is `Deserialize`, `"lodash/debounce"` is `debounce`).
pub fn part_name(site: &str) -> String {
    let site = site.trim_matches(['"', '\'', '`']);
    site.rsplit([':', '/', '.'])
        .find(|segment| !segment.is_empty())
        .unwrap_or(site)
        .to_string()
}

/// What was found of the folders looked at: a package's files share them. Kept by who asks, as
/// long as what it asks about.
#[derive(Debug, Default)]
pub struct Folders {
    /// Whether a folder holds one of a language's root markers (by the markers' address).
    roots: Mutex<HashMap<(usize, PathBuf), bool>>,
    /// Whether the scan leaves a folder of the repository out.
    left_out: Mutex<HashMap<PathBuf, bool>>,
}

impl Folders {
    /// Whether the scan of the repository at `root` leaves `folder`, below it, out: hidden, or
    /// ignored by the ignore files, itself or a folder it is in.
    fn left_out(&self, root: &Path, folder: &Path) -> bool {
        if folder == root || !folder.starts_with(root) {
            return false;
        }
        if let Some(&known) = self.left_out.lock().unwrap().get(folder) {
            return known;
        }
        let in_one = folder
            .parent()
            .is_some_and(|parent| self.left_out(root, parent));
        let out = in_one || crate::scan::leaves_out(root, folder);
        self.left_out
            .lock()
            .unwrap()
            .insert(folder.to_path_buf(), out);
        out
    }
}

/// The root markers of a language, with the folders already looked at.
#[derive(Debug, Clone, Copy)]
pub struct Roots<'a> {
    pub markers: &'a RootMarkers,
    pub folders: &'a Folders,
}

impl Roots<'_> {
    fn is_root(&self, dir: &Path) -> bool {
        // per set of markers (a language's), by its address
        let key = (
            self.markers as *const RootMarkers as usize,
            dir.to_path_buf(),
        );
        let mut folders = self.folders.roots.lock().unwrap();
        *folders.entry(key).or_insert_with(|| {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| self.markers.is_match(entry.file_name()))
        })
    }
}

/// A package's name (its folder's name) and its folder, for a file of it. The folder of the
/// repository at `root` is no package, even for a file below it.
fn dependency_name(root: &Path, path: &Path, roots: Roots) -> (String, Option<PathBuf>) {
    let package = path
        .ancestors()
        .skip(1)
        .take_while(|&dir| dir != root)
        .find(|dir| roots.is_root(dir))
        .or_else(|| path.parent());
    let named = |dir: &Path| Some(dir.file_name()?.to_string_lossy().into_owned());
    let name = package
        .and_then(|dir| {
            let name = named(dir)?;
            // `golang-lru/v2@v2.0.7`: the folder's name alone says no package
            match is_version(&name).then(|| named(dir.parent()?)).flatten() {
                Some(of) => Some(format!("{of}/{name}")),
                None => Some(name),
            }
        })
        .unwrap_or_else(|| path.display().to_string());
    (name, package.map(Path::to_path_buf))
}

/// Whether a folder's name is a version and nothing else: `v2`, `v2@v2.0.7`, `1.4.0`.
fn is_version(name: &str) -> bool {
    let number = name.strip_prefix('v').unwrap_or(name);
    number.starts_with(|c: char| c.is_ascii_digit())
        && number
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '@' | 'v'))
}

/// A file's imports resolved, one request per import site: the files (or packages) they lead
/// to, counted. Sites the server resolves to nothing make the result possibly incomplete.
pub async fn imports(
    client: &Client,
    root: &Path,
    uri: &lsp::Url,
    sites: &[Site],
    roots: Roots<'_>,
) -> Result<Vec<Found>> {
    let mut found: Vec<Found> = Vec::new();
    let mut unresolved = 0;
    for site in sites {
        let locations = definition(client, uri, site.at).await?;
        let own = uri.to_file_path().ok();
        let name = part_name(&site.text);
        let Some(to) = locations
            .iter()
            .filter(|location| location.uri.to_file_path().ok() != own)
            .find_map(|location| target(root, location, roots, Some(&name)))
        else {
            unresolved += 1;
            continue;
        };
        // an import of a file counts once per name, whatever the symbol; an import of a
        // package's part says where the file uses it (to ask for its docs there)
        let to = match to {
            Target::File { path, .. } => Target::File { path, at: None },
            Target::Dependency { name, part } => Target::Dependency {
                name,
                part: part.map(|part| Part {
                    site: Some(site.at),
                    ..part
                }),
            },
        };
        match found.iter_mut().find(|edge| edge.to == to) {
            Some(edge) => {
                edge.count += 1;
                edge.lines.push(site.at.0);
            }
            None => found.push(Found {
                from: None,
                to,
                count: 1,
                lines: vec![site.at.0],
                incomplete: None,
            }),
        }
    }
    if unresolved > 0 {
        for edge in &mut found {
            edge.incomplete = Some(Incomplete::Unresolved { sites: unresolved });
        }
        if let (true, Ok(path)) = (found.is_empty(), uri.to_file_path()) {
            found.push(Found::unresolved(None, path, unresolved));
        }
    }
    Ok(found)
}

/// The calls of every function of a file (by its symbols), with the call sites tree-sitter saw
/// in each function that the server resolved to nothing marking its calls possibly incomplete.
pub async fn calls(
    client: &Client,
    root: &Path,
    uri: &lsp::Url,
    symbols: &[Symbol],
    call_sites: &[Site],
    roots: Roots<'_>,
) -> Result<Vec<Found>> {
    let mut functions = Vec::new();
    collect_callables(symbols, &mut functions);
    let mut found = Vec::new();
    for function in functions {
        let calls = outgoing_calls(client, uri, function.name_at).await?;
        let resolved: u32 = calls
            .iter()
            .map(|(_, sites)| sites.len().max(1) as u32)
            .sum();
        let sites = call_sites
            .iter()
            .filter(|site| function.span.contains(site.at.0, site.at.1))
            .count() as u32;
        let incomplete = (sites > resolved).then(|| Incomplete::Unresolved {
            sites: sites - resolved,
        });
        let before = found.len();
        for (location, sites) in calls {
            let Some(to) = target(root, &location, roots, None) else {
                continue;
            };
            found.push(Found {
                from: Some(function.name_at),
                to,
                count: sites.len().max(1) as u32,
                lines: sites.iter().map(|&(line, _)| line).collect(),
                incomplete,
            });
        }
        if let (Some(Incomplete::Unresolved { sites }), true, Ok(path)) =
            (incomplete, found.len() == before, uri.to_file_path())
        {
            found.push(Found::unresolved(Some(function.name_at), path, sites));
        }
    }
    Ok(found)
}

pub(crate) fn collect_callables<'a>(symbols: &'a [Symbol], out: &mut Vec<&'a Symbol>) {
    for symbol in symbols {
        if symbol.callable {
            out.push(symbol);
        }
        collect_callables(&symbol.children, out);
    }
}

/// The path of a `file://` uri, or the uri as text.
pub fn path_of(uri: &lsp::Url) -> PathBuf {
    uri.to_file_path()
        .unwrap_or_else(|_| PathBuf::from(uri.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(name: &str, start: u32, end: u32) -> Symbol {
        Symbol {
            name: name.to_string(),
            what: SymbolKind::Function,
            container: false,
            callable: true,
            span: Span {
                start: (start, 0),
                end: (end, 0),
            },
            name_at: (start, 0),
            ..Symbol::default()
        }
    }

    #[test]
    fn flat_symbols_nest_by_their_spans() {
        let nested = nest_flat(vec![
            symbol("Type", 0, 20),
            symbol("a", 1, 5),
            symbol("b", 6, 10),
            symbol("free", 21, 30),
        ]);
        assert_eq!(nested.len(), 2);
        assert_eq!(nested[0].children.len(), 2);
        assert!(nested[0].container);
        assert!(!nested[1].container);
    }

    #[test]
    fn a_function_with_variables_in_it_is_no_type() {
        let mut outer = symbol("outer", 0, 20);
        let mut variable = symbol("variable", 1, 2);
        (variable.callable, variable.what) = (false, SymbolKind::Unknown);
        let mut holder = variable.clone();
        holder.children = vec![symbol("inner", 3, 4)];
        outer.children = vec![variable.clone(), holder, symbol("nested", 5, 6)];
        outer.container = true;
        let mut kept = variable;
        kept.children = vec![symbol("free", 21, 22)];
        let mut symbols = vec![outer, kept];
        settle_functions(&mut symbols);
        assert!(!symbols[0].container);
        let names: Vec<_> = symbols[0].children.iter().map(|s| &s.children).collect();
        assert_eq!(names.len(), 2);
        assert_eq!(names[0][0].name, "inner");
        assert_eq!(symbols[1].children.len(), 1);
    }

    #[test]
    fn a_used_part_is_named_after_the_last_segment_of_its_site() {
        assert_eq!(part_name("Deserialize"), "Deserialize");
        assert_eq!(part_name("serde::de::Error"), "Error");
        assert_eq!(part_name("\"net/http\""), "http");
        assert_eq!(part_name("lodash/debounce"), "debounce");
        assert_eq!(part_name("react"), "react");
    }

    #[test]
    fn a_dependency_is_named_after_its_package_folder() {
        let dir = std::env::temp_dir().join(format!("codex-dep-{}", std::process::id()));
        let file = dir.join("serde-1.0.0/src/de/mod.rs");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(dir.join("serde-1.0.0/Cargo.toml"), "").unwrap();
        let markers = |globs: &[&str]| -> RootMarkers {
            serde_json::from_value(serde_json::json!(globs)).unwrap()
        };
        let folders = Folders::default();
        let name = |path: &Path, markers: &RootMarkers| {
            let folders = &folders;
            dependency_name(&dir.join("repo"), path, Roots { markers, folders }).0
        };
        assert_eq!(name(&file, &markers(&["Cargo.toml"])), "serde-1.0.0");
        assert_eq!(name(&file.with_file_name("x.rs"), &markers(&[])), "de");
        // a folder that only says the version: the one it is in says which package
        let versioned = dir.join("golang-lru/v2@v2.0.7/simplelru/lru.go");
        std::fs::create_dir_all(versioned.parent().unwrap()).unwrap();
        std::fs::write(dir.join("golang-lru/v2@v2.0.7/go.mod"), "").unwrap();
        assert_eq!(
            name(&versioned, &markers(&["go.mod"])),
            "golang-lru/v2@v2.0.7"
        );
        assert!(!is_version("v8-compile"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_package_installed_inside_the_repository_is_outside_it() {
        let dir = std::env::temp_dir().join(format!("codex-inside-{}", std::process::id()));
        let root = dir.as_path();
        for (path, text) in [
            (".gitignore", "node_modules\n/out/\n"),
            ("package.json", ""),
            ("node_modules/bullmq/package.json", ""),
            ("node_modules/bullmq/dist/index.d.ts", ""),
            ("packages/core/src/index.ts", ""),
            (".venv/lib/requests/api.py", ""),
            ("out/made.ts", ""),
        ] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        }
        let markers: RootMarkers =
            serde_json::from_value(serde_json::json!(["package.json"])).unwrap();
        let folders = Folders::default();
        let package = |path: &str| {
            let location = lsp::Location {
                uri: lsp::Url::from_file_path(root.join(path)).unwrap(),
                range: Default::default(),
            };
            let roots = Roots {
                markers: &markers,
                folders: &folders,
            };
            match target(root, &location, roots, Some("Queue")).unwrap() {
                Target::Dependency { name, .. } => Some(name),
                Target::File { .. } => None,
            }
        };
        assert_eq!(
            package("node_modules/bullmq/dist/index.d.ts").as_deref(),
            Some("bullmq")
        );
        assert_eq!(
            package(".venv/lib/requests/api.py").as_deref(),
            Some("requests")
        );
        // no package's folder: the repository's own is none
        assert_eq!(package("out/made.ts").as_deref(), Some("out"));
        assert_eq!(package("packages/core/src/index.ts"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_servers_symbol_kind_says_what_a_symbol_is() {
        assert_eq!(what(lsp::SymbolKind::MODULE), SymbolKind::Module);
        assert_eq!(what(lsp::SymbolKind::NAMESPACE), SymbolKind::Module);
        assert_eq!(what(lsp::SymbolKind::STRUCT), SymbolKind::Struct);
        assert_eq!(what(lsp::SymbolKind::CONSTANT), SymbolKind::Constant);
        assert_eq!(what(lsp::SymbolKind::VARIABLE), SymbolKind::Variable);
        assert_eq!(what(lsp::SymbolKind::FIELD), SymbolKind::Field);
        assert_eq!(what(lsp::SymbolKind::INTERFACE), SymbolKind::Interface);
        assert_eq!(what(lsp::SymbolKind::METHOD), SymbolKind::Method);
        assert_eq!(what(lsp::SymbolKind::FILE), SymbolKind::Unknown);
    }
}
