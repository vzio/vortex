//! Which language server answers what for a file, and why none does.

use std::path::Path;
use std::sync::Arc;

use vortex_codex::lsp::{self as asks, Ask};
use vortex_codex::model::Relation;
use vortex_lsp::Client;
use vortex_view::Editor;

/// The server request that answers `relation`.
pub fn ask_of(relation: Relation) -> Ask {
    match relation {
        Relation::Implementations => Ask::Implementation,
        Relation::Definition => Ask::Definition,
        Relation::TypeDefinition => Ask::TypeDefinition,
        Relation::References | Relation::Life => Ask::References,
        Relation::Named => Ask::CallHierarchy,
    }
}

/// Whether a running server answers `ask` for the file at `path` (its language's servers).
pub fn answers(editor: &Editor, path: &Path, ask: Ask) -> bool {
    server_for(editor, path, ask, &mut Vec::new()).is_some()
}

/// Why no running server answers what was asked for the file at `path` (`what`: `imports`,
/// `calls`), on the first line, and what to do about it on the next ones: a note of the Index,
/// or one line ([`vortex_codex_layout::index::one_line`]) for an error. `started` says Codex
/// already started the language's servers: opening a file wouldn't help.
pub fn no_server(editor: &Editor, started: bool, path: &Path, what: &str) -> String {
    if !editor.config().lsp.enable {
        return "no server\nlanguage servers are off\n(lsp.enable)".to_string();
    }
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return "no server\nno language for this file".to_string();
    };
    let config = loader.language(language).config().clone();
    let lang = &config.language_id;
    let health = format!("see vx --health {lang}");
    if config.language_servers.is_empty() {
        return format!("no {lang} server configured\n{health}");
    }
    let running: Vec<Arc<Client>> = config
        .language_servers
        .iter()
        .flat_map(|features| {
            editor
                .language_servers
                .iter_clients()
                .filter(|client| client.name() == features.name)
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect();
    if let Some(client) = running.iter().find(|client| is_ready(client)) {
        return format!("not supported\n{} doesn't answer {what}", client.name());
    }
    if let Some(client) = running.iter().find(|client| is_coming(client)) {
        return format!("starting {}...", client.name());
    }
    let workspace = path
        .parent()
        .map(|dir| vortex_loader::find_workspace_in(dir).0)
        .unwrap_or_default();
    let trusted = editor
        .workspace_trust
        .query(&workspace, vortex_loader::workspace_trust::TrustQuery::Lsp)
        .is_trusted();
    if !trusted {
        return format!("no {lang} server\nthe workspace isn't trusted\nsee :workspace-trust");
    }
    if started {
        return format!("no {lang} server running\n{health}");
    }
    let open = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => format!("a .{ext} file"),
        None => path.file_name().map_or("a file".to_string(), |name| {
            name.to_string_lossy().into_owned()
        }),
    };
    format!("no {lang} server running\nopen {open}, or\n{health}")
}

/// Whether a server for the file at `path` may still answer: one is starting, or is to be started
/// (`started` says Codex did that already).
pub fn is_starting(editor: &Editor, started: bool, path: &Path) -> bool {
    let config = editor.config();
    if !config.lsp.enable {
        return false;
    }
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return false;
    };
    let servers = &loader.language(language).config().language_servers;
    if !started && config.codex.start_servers && !servers.is_empty() {
        return true;
    }
    servers.iter().any(|features| {
        let mut clients = editor.language_servers.iter_clients();
        clients
            .any(|client| client.name() == features.name && !is_ready(client) && is_coming(client))
    })
}

/// Whether the language of the file at `path` has servers, and none of them is ready.
pub fn is_down(editor: &Editor, path: &Path) -> bool {
    let loader = editor.syn_loader.load();
    let Some(language) = loader.language_for_filename(path) else {
        return false;
    };
    let servers = &loader.language(language).config().language_servers;
    let ready = |name: &str| {
        let mut clients = editor.language_servers.iter_clients();
        clients.any(|client| client.name() == name && is_ready(client))
    };
    !servers.is_empty() && !servers.iter().any(|features| ready(&features.name))
}

/// The first server that hasn't loaded the workspace yet, of those of the file at `path` when
/// there is one: what it says may leave something out.
pub fn loading_server(editor: &Editor, path: Option<&Path>) -> Option<String> {
    let loader = editor.syn_loader.load();
    let its_own = path.map(|path| {
        let language = loader.language_for_filename(path);
        language.map_or(&[][..], |language| {
            &loader.language(language).config().language_servers
        })
    });
    let mut clients = editor.language_servers.iter_clients();
    let loading = clients.find(|client| {
        let asked =
            its_own.is_none_or(|servers| servers.iter().any(|server| server.name == client.name()));
        asked && is_coming(client) && !client.settling().has_loaded()
    })?;
    Some(loading.name().to_string())
}

/// Whether `client` answers now or later: one that couldn't be initialized never does.
fn is_coming(client: &Client) -> bool {
    !client.settling().has_failed()
}

/// Whether `client` can be asked: before it has loaded the workspace it answers with nothing,
/// which would be taken for a fact.
pub(super) fn is_ready(client: &Client) -> bool {
    client.is_initialized() && client.settling().is_settled()
}

/// The first running server that answers `ask` for files of `path`'s language.
pub fn client_for(editor: &Editor, path: &Path, ask: Ask) -> Option<Arc<Client>> {
    let mut servers = Vec::new();
    let index = server_for(editor, path, ask, &mut servers)?;
    servers.into_iter().nth(index)
}

/// The servers running that answer `ask` for files of `path`'s language, the first one.
pub(super) fn server_for(
    editor: &Editor,
    path: &Path,
    ask: Ask,
    servers: &mut Vec<Arc<Client>>,
) -> Option<usize> {
    let loader = editor.syn_loader.load();
    let language = loader.language_for_filename(path)?;
    let config = loader.language(language).config().clone();
    let client = config.language_servers.iter().find_map(|features| {
        editor
            .language_servers
            .iter_clients()
            .find(|client| {
                client.name() == features.name && is_ready(client) && asks::supports(client, ask)
            })
            .cloned()
    })?;
    match servers.iter().position(|known| known.id() == client.id()) {
        Some(index) => Some(index),
        None => {
            servers.push(client);
            Some(servers.len() - 1)
        }
    }
}
