use crate::{
    file_operations::FileOperationsInterest,
    find_lsp_workspace, jsonrpc,
    settling::Settling,
    transport::{PartialResults, Payload, Transport},
    Call, Error, LanguageServerId, OffsetEncoding, Result,
};
use log::info;

use crate::lsp::{
    self, notification::DidChangeWorkspaceFolders, DidChangeWorkspaceFoldersParams, OneOf, Url,
    WorkspaceFolder, WorkspaceFoldersChangeEvent,
};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf};
use std::{
    ffi::OsStr,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use std::{future::Future, sync::OnceLock};
use std::{path::Path, process::Stdio};
use tokio::{
    io::{BufReader, BufWriter},
    process::{Child, Command},
    sync::{
        mpsc::{channel, UnboundedReceiver, UnboundedSender},
        Notify, OnceCell,
    },
};
use vortex_core::{
    find_workspace,
    syntax::config::{LanguageServerFeature, RootMarkers},
};
use vortex_stdx::path;

mod capabilities;
mod requests;

fn workspace_for_uri(uri: lsp::Url) -> WorkspaceFolder {
    lsp::WorkspaceFolder {
        name: uri
            .path()
            .rsplit('/')
            .find(|segment| !segment.is_empty())
            .map(|basename| basename.to_string())
            .unwrap_or_default(),
        uri,
    }
}

#[derive(Debug)]
pub struct Client {
    id: LanguageServerId,
    name: String,
    _process: Child,
    server_tx: UnboundedSender<Payload>,
    request_counter: AtomicU64,
    pub(crate) capabilities: OnceCell<lsp::ServerCapabilities>,
    pub(crate) file_operation_interest: OnceLock<FileOperationsInterest>,
    config: Option<Value>,
    root_path: std::path::PathBuf,
    root_uri: Option<lsp::Url>,
    workspace_folders: Mutex<Vec<lsp::WorkspaceFolder>>,
    initialize_notify: Arc<Notify>,
    /// Notified by the transport once `exit` has been flushed to the server's stdin.
    shutdown_flushed: Arc<Notify>,
    /// workspace folders added while the server is still initializing
    req_timeout: u64,
    /// The partial results of requests under way, by token (see [`Client::partial_results`]).
    partial: PartialResults,
    settling: Arc<Settling>,
}

/// The partial results of one request: what the server sends in `$/progress` for its partial result
/// token while the request runs. Dropping it forgets the token.
pub struct Partial {
    pub token: lsp::ProgressToken,
    key: String,
    partial: PartialResults,
    pub results: UnboundedReceiver<Value>,
}

impl Drop for Partial {
    fn drop(&mut self) {
        self.partial.lock().remove(&self.key);
    }
}

impl Client {
    pub fn try_add_doc(
        self: &Arc<Self>,
        root_markers: &RootMarkers,
        manual_roots: &[PathBuf],
        doc_path: Option<&std::path::Path>,
        may_support_workspace: bool,
    ) -> bool {
        let (workspace, workspace_is_cwd) = find_workspace();
        let workspace = path::normalize(workspace);
        let root = find_lsp_workspace(
            doc_path
                .and_then(|x| x.parent().and_then(|x| x.to_str()))
                .unwrap_or("."),
            root_markers,
            manual_roots,
            &workspace,
            workspace_is_cwd,
        );
        let root_uri = root
            .as_ref()
            .and_then(|root| lsp::Url::from_file_path(root).ok());

        if self.root_path == root.unwrap_or(workspace)
            || root_uri.as_ref().is_some_and(|root_uri| {
                self.workspace_folders
                    .lock()
                    .iter()
                    .any(|workspace| &workspace.uri == root_uri)
            })
        {
            // workspace URI is already registered so we can use this client
            return true;
        }

        // this server definitely doesn't support multiple workspace, no need to check capabilities
        if !may_support_workspace {
            return false;
        }

        let Some(capabilities) = self.capabilities.get() else {
            let client = Arc::clone(self);
            // initialization hasn't finished yet, deal with this new root later
            // TODO: In the edgecase that a **new root** is added
            // for an LSP that **doesn't support workspace_folders** before initaliation is finished
            // the new roots are ignored.
            // That particular edgecase would require retroactively spawning new LSP
            // clients and therefore also require us to retroactively update the corresponding
            // documents LSP client handle. It's doable but a pretty weird edgecase so let's
            // wait and see if anyone ever runs into it.
            tokio::spawn(async move {
                client.initialize_notify.notified().await;
                if let Some(workspace_folders_caps) = client
                    .capabilities()
                    .workspace
                    .as_ref()
                    .and_then(|cap| cap.workspace_folders.as_ref())
                    .filter(|cap| cap.supported.unwrap_or(false))
                {
                    client.add_workspace_folder(
                        root_uri,
                        workspace_folders_caps.change_notifications.as_ref(),
                    );
                }
            });
            return true;
        };

        if let Some(workspace_folders_caps) = capabilities
            .workspace
            .as_ref()
            .and_then(|cap| cap.workspace_folders.as_ref())
            .filter(|cap| cap.supported.unwrap_or(false))
        {
            self.add_workspace_folder(
                root_uri,
                workspace_folders_caps.change_notifications.as_ref(),
            );
            true
        } else {
            // the server doesn't support multi workspaces, we need a new client
            false
        }
    }

    fn add_workspace_folder(
        &self,
        root_uri: Option<lsp::Url>,
        change_notifications: Option<&OneOf<bool, String>>,
    ) {
        // root_uri is None just means that there isn't really any LSP workspace
        // associated with this file. For servers that support multiple workspaces
        // there is just one server so we can always just use that shared instance.
        // No need to add a new workspace root here as there is no logical root for this file
        // let the server deal with this
        let Some(root_uri) = root_uri else {
            return;
        };

        // server supports workspace folders, let's add the new root to the list
        self.workspace_folders
            .lock()
            .push(workspace_for_uri(root_uri.clone()));
        if Some(&OneOf::Left(false)) == change_notifications {
            // server specifically opted out of DidWorkspaceChange notifications
            // let's assume the server will request the workspace folders itself
            // and that we can therefore reuse the client (but are done now)
            return;
        }
        self.did_change_workspace(vec![workspace_for_uri(root_uri)], Vec::new())
    }

    /// Merge FormattingOptions with 'config.format' and return it
    fn get_merged_formatting_options(
        &self,
        options: lsp::FormattingOptions,
    ) -> lsp::FormattingOptions {
        let config_format = self
            .config
            .as_ref()
            .and_then(|cfg| cfg.get("format"))
            .and_then(|fmt| HashMap::<String, lsp::FormattingProperty>::deserialize(fmt).ok());

        if let Some(mut properties) = config_format {
            // passed in options take precedence over 'config.format'
            properties.extend(options.properties);
            lsp::FormattingOptions {
                properties,
                ..options
            }
        } else {
            options
        }
    }

    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub fn start(
        cmd: &str,
        args: &[String],
        config: Option<Value>,
        server_environment: impl IntoIterator<Item = (impl AsRef<OsStr>, impl AsRef<OsStr>)>,
        root_path: PathBuf,
        root_uri: Option<lsp::Url>,
        id: LanguageServerId,
        name: String,
        req_timeout: u64,
    ) -> Result<(
        Self,
        UnboundedReceiver<(LanguageServerId, Call)>,
        Arc<Notify>,
    )> {
        info!("Starting lsp {name:?} in root {root_path:?}");
        // Resolve path to the binary
        let cmd = vortex_stdx::env::which(cmd)?;

        let process = Command::new(cmd)
            .envs(server_environment)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(&root_path)
            // make sure the process is reaped on drop
            .kill_on_drop(true)
            .spawn();

        let mut process = process?;

        // TODO: do we need bufreader/writer here? or do we use async wrappers on unblock?
        let writer = BufWriter::new(process.stdin.take().expect("Failed to open stdin"));
        let reader = BufReader::new(process.stdout.take().expect("Failed to open stdout"));
        let stderr = BufReader::new(process.stderr.take().expect("Failed to open stderr"));

        let settling = Arc::new(Settling::default());
        let (server_rx, server_tx, initialize_notify, shutdown_flushed, partial) =
            Transport::start(reader, writer, stderr, id, name.clone(), settling.clone());

        let workspace_folders = root_uri
            .clone()
            .map(|root| vec![workspace_for_uri(root)])
            .unwrap_or_default();

        let client = Self {
            id,
            name,
            _process: process,
            server_tx,
            request_counter: AtomicU64::new(0),
            capabilities: OnceCell::new(),
            file_operation_interest: OnceLock::new(),
            config,
            req_timeout,
            partial,
            settling,
            root_path,
            root_uri,
            workspace_folders: Mutex::new(workspace_folders),
            initialize_notify: initialize_notify.clone(),
            shutdown_flushed,
        };

        Ok((client, server_rx, initialize_notify))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn id(&self) -> LanguageServerId {
        self.id
    }

    fn next_request_id(&self) -> jsonrpc::Id {
        let id = self.request_counter.fetch_add(1, Ordering::Relaxed);
        jsonrpc::Id::Num(id)
    }

    fn value_into_params(value: Value) -> jsonrpc::Params {
        use jsonrpc::Params;

        match value {
            Value::Null => Params::None,
            Value::Bool(_) | Value::Number(_) | Value::String(_) => Params::Array(vec![value]),
            Value::Array(vec) => Params::Array(vec),
            Value::Object(map) => Params::Map(map),
        }
    }

    /// How many requests this client has sent, whoever asked: a background asker (Codex) sees
    /// from it whether anyone else asked meanwhile, and waits for them.
    pub fn requests_sent(&self) -> u64 {
        self.request_counter.load(Ordering::Relaxed)
    }

    pub fn is_initialized(&self) -> bool {
        self.capabilities.get().is_some()
    }

    /// Whether the server has loaded the workspace (see [`Settling`]): until then its answers may
    /// be empty for no other reason.
    pub fn settling(&self) -> &Arc<Settling> {
        &self.settling
    }

    pub fn capabilities(&self) -> &lsp::ServerCapabilities {
        self.capabilities
            .get()
            .expect("language server not yet initialized!")
    }

    pub(crate) fn file_operations_intests(&self) -> &FileOperationsInterest {
        self.file_operation_interest
            .get_or_init(|| FileOperationsInterest::new(self.capabilities()))
    }

    /// Client has to be initialized otherwise this function panics
    #[inline]
    pub fn supports_feature(&self, feature: LanguageServerFeature) -> bool {
        let capabilities = self.capabilities();

        use lsp::*;
        match feature {
            LanguageServerFeature::Format => matches!(
                capabilities.document_formatting_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::GotoDeclaration => matches!(
                capabilities.declaration_provider,
                Some(
                    DeclarationCapability::Simple(true)
                        | DeclarationCapability::RegistrationOptions(_)
                        | DeclarationCapability::Options(_),
                )
            ),
            LanguageServerFeature::GotoDefinition => matches!(
                capabilities.definition_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::GotoTypeDefinition => matches!(
                capabilities.type_definition_provider,
                Some(
                    TypeDefinitionProviderCapability::Simple(true)
                        | TypeDefinitionProviderCapability::Options(_),
                )
            ),
            LanguageServerFeature::GotoReference => matches!(
                capabilities.references_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::GotoImplementation => matches!(
                capabilities.implementation_provider,
                Some(
                    ImplementationProviderCapability::Simple(true)
                        | ImplementationProviderCapability::Options(_),
                )
            ),
            LanguageServerFeature::SignatureHelp => capabilities.signature_help_provider.is_some(),
            LanguageServerFeature::Hover => matches!(
                capabilities.hover_provider,
                Some(HoverProviderCapability::Simple(true) | HoverProviderCapability::Options(_),)
            ),
            LanguageServerFeature::DocumentHighlight => matches!(
                capabilities.document_highlight_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::Completion => capabilities.completion_provider.is_some(),
            LanguageServerFeature::CodeAction => matches!(
                capabilities.code_action_provider,
                Some(
                    CodeActionProviderCapability::Simple(true)
                        | CodeActionProviderCapability::Options(_),
                )
            ),
            LanguageServerFeature::DocumentLinks => capabilities.document_link_provider.is_some(),
            LanguageServerFeature::WorkspaceCommand => {
                capabilities.execute_command_provider.is_some()
            }
            LanguageServerFeature::DocumentSymbols => matches!(
                capabilities.document_symbol_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::WorkspaceSymbols => matches!(
                capabilities.workspace_symbol_provider,
                Some(OneOf::Left(true) | OneOf::Right(_))
            ),
            LanguageServerFeature::Diagnostics => true, // there's no extra server capability
            LanguageServerFeature::PullDiagnostics => capabilities.diagnostic_provider.is_some(),
            LanguageServerFeature::RenameSymbol => matches!(
                capabilities.rename_provider,
                Some(OneOf::Left(true)) | Some(OneOf::Right(_))
            ),
            LanguageServerFeature::InlayHints => matches!(
                capabilities.inlay_hint_provider,
                Some(OneOf::Left(true) | OneOf::Right(InlayHintServerCapabilities::Options(_)))
            ),
            LanguageServerFeature::DocumentColors => matches!(
                capabilities.color_provider,
                Some(
                    ColorProviderCapability::Simple(true)
                        | ColorProviderCapability::ColorProvider(_)
                        | ColorProviderCapability::Options(_)
                )
            ),
            LanguageServerFeature::CallHierarchy => matches!(
                capabilities.call_hierarchy_provider,
                Some(
                    CallHierarchyServerCapability::Simple(true)
                        | CallHierarchyServerCapability::Options(_)
                )
            ),
        }
    }

    pub fn offset_encoding(&self) -> OffsetEncoding {
        self.capabilities()
            .position_encoding
            .as_ref()
            .and_then(|encoding| match encoding.as_str() {
                "utf-8" => Some(OffsetEncoding::Utf8),
                "utf-16" => Some(OffsetEncoding::Utf16),
                "utf-32" => Some(OffsetEncoding::Utf32),
                encoding => {
                    log::error!("Server provided invalid position encoding {encoding}, defaulting to utf-16");
                    None
                },
            })
            .unwrap_or_default()
    }

    /// The server's settings: its configuration in `languages.toml`.
    pub fn config(&self) -> Option<Value> {
        self.config.clone()
    }

    pub async fn workspace_folders(
        &self,
    ) -> parking_lot::MutexGuard<'_, Vec<lsp::WorkspaceFolder>> {
        self.workspace_folders.lock()
    }

    /// Execute a RPC request on the language server.
    fn call<R: lsp::request::Request>(
        &self,
        params: R::Params,
    ) -> impl Future<Output = Result<R::Result>>
    where
        R::Params: serde::Serialize,
    {
        self.call_with_ref::<R>(&params)
    }

    fn call_with_ref<R: lsp::request::Request>(
        &self,
        params: &R::Params,
    ) -> impl Future<Output = Result<R::Result>>
    where
        R::Params: serde::Serialize,
    {
        self.call_with_timeout::<R>(params, self.req_timeout)
    }

    fn call_with_timeout<R: lsp::request::Request>(
        &self,
        params: &R::Params,
        timeout_secs: u64,
    ) -> impl Future<Output = Result<R::Result>>
    where
        R::Params: serde::Serialize,
    {
        self.call_with_id::<R>(params, timeout_secs).1
    }

    /// Sends the request at once and returns its id with the future of its answer.
    fn call_with_id<R: lsp::request::Request>(
        &self,
        params: &R::Params,
        timeout_secs: u64,
    ) -> (jsonrpc::Id, impl Future<Output = Result<R::Result>>)
    where
        R::Params: serde::Serialize,
    {
        let server_tx = self.server_tx.clone();
        let id = self.next_request_id();

        // It's important that this is not part of the future so that it gets executed right away
        // and the request order stays consistent.
        let rx = serde_json::to_value(params)
            .map_err(Error::from)
            .and_then(|params| {
                let request = jsonrpc::MethodCall {
                    jsonrpc: Some(jsonrpc::Version::V2),
                    id: id.clone(),
                    method: R::METHOD.to_string(),
                    params: Self::value_into_params(params),
                };
                let (tx, rx) = channel::<Result<Value>>(1);
                server_tx
                    .send(Payload::Request {
                        chan: tx,
                        value: request,
                    })
                    .map_err(|e| Error::Other(e.into()))?;
                Ok(rx)
            });

        let timeout_id = id.clone();
        let future = async move {
            use std::time::Duration;
            use tokio::time::timeout;
            // TODO: delay other calls until initialize success
            timeout(Duration::from_secs(timeout_secs), rx?.recv())
                .await
                .map_err(|_| Error::Timeout(timeout_id))? // return Timeout
                .ok_or(Error::StreamClosed)?
                .and_then(|value| serde_json::from_value(value).map_err(Into::into))
        };
        (id, future)
    }

    /// Sends any request, like the typed methods below, but cancellable: when the future is
    /// dropped before the answer came (its task aborted, say), the server gets a
    /// `$/cancelRequest` for it. The request is sent at once, whether or not the future is
    /// polled.
    pub fn cancellable_call<R: lsp::request::Request>(
        &self,
        params: &R::Params,
    ) -> impl Future<Output = Result<R::Result>> + use<R>
    where
        R::Params: serde::Serialize,
    {
        struct CancelOnDrop {
            id: Option<jsonrpc::Id>,
            server_tx: UnboundedSender<Payload>,
        }
        impl Drop for CancelOnDrop {
            fn drop(&mut self) {
                let Some(id) = self.id.take() else {
                    return;
                };
                let id = match id {
                    jsonrpc::Id::Num(num) => lsp::NumberOrString::Number(num as i32),
                    jsonrpc::Id::Str(text) => lsp::NumberOrString::String(text),
                    jsonrpc::Id::Null => return,
                };
                let Ok(params) = serde_json::to_value(lsp::CancelParams { id }) else {
                    return;
                };
                let _ = self
                    .server_tx
                    .send(Payload::Notification(jsonrpc::Notification {
                        jsonrpc: Some(jsonrpc::Version::V2),
                        method:
                            <lsp::notification::Cancel as lsp::notification::Notification>::METHOD
                                .to_string(),
                        params: Client::value_into_params(params),
                    }));
            }
        }

        let (id, future) = self.call_with_id::<R>(params, self.req_timeout);
        let mut guard = CancelOnDrop {
            id: Some(id),
            server_tx: self.server_tx.clone(),
        };
        async move {
            let result = future.await;
            // disarm: the request finished, so Drop must not send a cancel
            guard.id.take();
            result
        }
    }

    /// A partial result token for a request to send (its `partialResultToken`), and where the
    /// server's partial results for it arrive: a server that streams its answer (references
    /// on a big repository) sends them as it goes, the response then holds the rest.
    pub fn partial_results(&self) -> Partial {
        // Process-wide: only different from each other.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = format!("vortex-partial-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (sender, results) = tokio::sync::mpsc::unbounded_channel();
        self.partial.lock().insert(key.clone(), sender);
        Partial {
            token: lsp::NumberOrString::String(key.clone()),
            key,
            partial: self.partial.clone(),
            results,
        }
    }

    /// Send a RPC notification to the language server.
    pub fn notify<R: lsp::notification::Notification>(&self, params: R::Params)
    where
        R::Params: serde::Serialize,
    {
        let server_tx = self.server_tx.clone();

        let params = match serde_json::to_value(params) {
            Ok(params) => params,
            Err(err) => {
                log::error!(
                    "Failed to serialize params for notification '{}' for server '{}': {err}",
                    R::METHOD,
                    self.name,
                );
                return;
            }
        };

        let notification = jsonrpc::Notification {
            jsonrpc: Some(jsonrpc::Version::V2),
            method: R::METHOD.to_string(),
            params: Self::value_into_params(params),
        };

        if let Err(err) = server_tx.send(Payload::Notification(notification)) {
            log::error!(
                "Failed to send notification '{}' to server '{}': {err}",
                R::METHOD,
                self.name
            );
        }
    }

    /// Reply to a language server RPC call.
    pub fn reply(
        &self,
        id: jsonrpc::Id,
        result: core::result::Result<Value, jsonrpc::Error>,
    ) -> Result<()> {
        use jsonrpc::{Failure, Output, Success, Version};

        let server_tx = self.server_tx.clone();

        let output = match result {
            Ok(result) => Output::Success(Success {
                jsonrpc: Some(Version::V2),
                id,
                result,
            }),
            Err(error) => Output::Failure(Failure {
                jsonrpc: Some(Version::V2),
                id,
                error,
            }),
        };

        server_tx
            .send(Payload::Response(output))
            .map_err(|e| Error::Other(e.into()))?;

        Ok(())
    }

    // -------------------------------------------------------------------------------------------
    // General messages
    // -------------------------------------------------------------------------------------------

    pub async fn shutdown(&self) -> Result<()> {
        self.call::<lsp::request::Shutdown>(()).await
    }

    pub fn exit(&self) {
        self.notify::<lsp::notification::Exit>(())
    }

    /// Sends the LSP shutdown request followed immediately by the exit
    /// notification, without waiting for the shutdown response (fire-and-forget).
    /// The server receives both in order and exits on its own; any late shutdown
    /// response is discarded. Quitting therefore never blocks on a slow server
    /// (e.g. gopls flushing ~1k log messages before it would answer `shutdown`).
    ///
    /// The child process is not waited on here: it is killed by `kill_on_drop`
    /// when this `Client` is dropped. `close_language_servers` first gives a short
    /// grace window so the `exit` reaches stdin and well-behaved servers can begin
    /// exiting before the kill.
    pub fn force_shutdown(&self) {
        let request = jsonrpc::MethodCall {
            jsonrpc: Some(jsonrpc::Version::V2),
            id: self.next_request_id(),
            method: <lsp::request::Shutdown as lsp::request::Request>::METHOD.to_string(),
            params: jsonrpc::Params::None,
        };
        // The response receiver is dropped immediately; we do not wait for a reply.
        let (chan, _) = tokio::sync::mpsc::channel(1);
        let _ = self.server_tx.send(Payload::Request {
            chan,
            value: request,
        });
        self.exit();
    }

    /// Resolves once the `exit` notification has been written to the server's stdin
    /// (i.e. vortex's *outbound* write completed — independent of how slow the server
    /// is, since it doesn't wait for any server response).
    pub async fn wait_shutdown_flushed(&self) {
        self.shutdown_flushed.notified().await;
    }

    // -------------------------------------------------------------------------------------------
    // Workspace
    // -------------------------------------------------------------------------------------------

    pub fn did_change_configuration(&self, settings: Value) {
        self.notify::<lsp::notification::DidChangeConfiguration>(
            lsp::DidChangeConfigurationParams { settings },
        )
    }

    pub fn did_change_workspace(&self, added: Vec<WorkspaceFolder>, removed: Vec<WorkspaceFolder>) {
        self.notify::<DidChangeWorkspaceFolders>(DidChangeWorkspaceFoldersParams {
            event: WorkspaceFoldersChangeEvent { added, removed },
        })
    }

    fn file_operation_uri(path: &Path, is_dir: bool) -> Option<String> {
        let url = if is_dir {
            Url::from_directory_path(path)
        } else {
            Url::from_file_path(path)
        };
        Some(url.ok()?.to_string())
    }

    pub fn will_create(
        &self,
        path: &Path,
        is_dir: bool,
    ) -> Option<impl Future<Output = Result<Option<lsp::WorkspaceEdit>>>> {
        let capabilities = self.file_operations_intests();
        if !capabilities.will_create.has_interest(path, is_dir) {
            return None;
        }

        let files = vec![lsp::FileCreate {
            uri: Self::file_operation_uri(path, is_dir)?,
        }];
        Some(self.call_with_timeout::<lsp::request::WillCreateFiles>(
            &lsp::CreateFilesParams { files },
            5,
        ))
    }

    pub fn did_create(&self, path: &Path, is_dir: bool) -> Option<()> {
        let capabilities = self.file_operations_intests();
        if !capabilities.did_create.has_interest(path, is_dir) {
            return None;
        }

        let files = vec![lsp::FileCreate {
            uri: Self::file_operation_uri(path, is_dir)?,
        }];
        self.notify::<lsp::notification::DidCreateFiles>(lsp::CreateFilesParams { files });
        Some(())
    }

    pub fn will_rename(
        &self,
        old_path: &Path,
        new_path: &Path,
        is_dir: bool,
    ) -> Option<impl Future<Output = Result<Option<lsp::WorkspaceEdit>>>> {
        let capabilities = self.file_operations_intests();
        if !capabilities.will_rename.has_interest(old_path, is_dir) {
            return None;
        }
        let files = vec![lsp::FileRename {
            old_uri: Self::file_operation_uri(old_path, is_dir)?,
            new_uri: Self::file_operation_uri(new_path, is_dir)?,
        }];
        Some(self.call_with_timeout::<lsp::request::WillRenameFiles>(
            &lsp::RenameFilesParams { files },
            5,
        ))
    }

    pub fn did_rename(&self, old_path: &Path, new_path: &Path, is_dir: bool) -> Option<()> {
        let capabilities = self.file_operations_intests();
        if !capabilities.did_rename.has_interest(new_path, is_dir) {
            return None;
        }

        let files = vec![lsp::FileRename {
            old_uri: Self::file_operation_uri(old_path, is_dir)?,
            new_uri: Self::file_operation_uri(new_path, is_dir)?,
        }];
        self.notify::<lsp::notification::DidRenameFiles>(lsp::RenameFilesParams { files });
        Some(())
    }

    pub fn will_delete(
        &self,
        path: &Path,
        is_dir: bool,
    ) -> Option<impl Future<Output = Result<Option<lsp::WorkspaceEdit>>>> {
        let capabilities = self.file_operations_intests();
        if !capabilities.will_delete.has_interest(path, is_dir) {
            return None;
        }

        let files = vec![lsp::FileDelete {
            uri: Self::file_operation_uri(path, is_dir)?,
        }];
        Some(self.call_with_timeout::<lsp::request::WillDeleteFiles>(
            &lsp::DeleteFilesParams { files },
            5,
        ))
    }

    pub fn did_delete(&self, path: &Path, is_dir: bool) -> Option<()> {
        let capabilities = self.file_operations_intests();
        if !capabilities.did_delete.has_interest(path, is_dir) {
            return None;
        }

        let files = vec![lsp::FileDelete {
            uri: Self::file_operation_uri(path, is_dir)?,
        }];
        self.notify::<lsp::notification::DidDeleteFiles>(lsp::DeleteFilesParams { files });
        Some(())
    }
}
