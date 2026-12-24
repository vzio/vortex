//! A document and the disk: opening, saving, formatting, reloading, its path and encoding, and
//! whether the file changed or is read-only.

use anyhow::{anyhow, bail, ensure, Error};
use arc_swap::access::DynAccess;
use arc_swap::ArcSwap;
use futures_util::future::BoxFuture;
use futures_util::FutureExt;
use vortex_core::command_line::Token;
use vortex_core::encoding::Encoding;
use vortex_core::syntax::config::LanguageServerFeature;
use vortex_stdx::faccess::{copy_metadata, readonly, same_file};
use vortex_vcs::DiffProviderRegistry;

use std::fmt::Display;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{self, Poll};
use std::time::SystemTime;

use tokio::io::{AsyncWrite, BufWriter};

use vortex_core::{
    editor_config::EditorConfig,
    encoding,
    indent::IndentStyle,
    line_ending::LineEnding,
    syntax::{self},
    Rope, Transaction,
};

use crate::{editor::Config, expansion, DocumentId, Editor, View};

use vortex_lsp::lsp;

use super::{
    disk::Known,
    encoding::{first_lost, to_bytes},
    from_reader, to_writer, ContentHash, DiskChange, DiskState, Document,
};

/// How much of a file is written at a time.
const WRITE: usize = 256 * 1024;

/// Hashes what is written through it.
struct Hashed<W> {
    file: W,
    hash: ContentHash,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Hashed<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut task::Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = std::task::ready!(Pin::new(&mut self.file).poll_write(cx, bytes))?;
        self.hash.add(&bytes[..written]);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.file).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.file).poll_shutdown(cx)
    }
}

/// A snapshot of the text of a document that we want to write out to disk
#[derive(Debug, Clone)]
pub struct DocumentSavedEvent {
    pub revision: usize,
    pub save_time: SystemTime,
    pub doc_id: DocumentId,
    pub path: PathBuf,
    pub text: Rope,
    /// The file as it was written.
    pub disk: Option<DiskState>,
}

pub type DocumentSavedEventResult = Result<DocumentSavedEvent, anyhow::Error>;

pub type DocumentSavedEventFuture = BoxFuture<'static, DocumentSavedEventResult>;

#[derive(Debug, thiserror::Error)]
pub enum DocumentOpenError {
    #[error("path must be a regular file, symlink, or directory")]
    IrregularFile,
    #[error(transparent)]
    IoError(#[from] io::Error),
}

fn created_by_another(name: &dyn Display) -> String {
    format!("{name} was created by another program: :reload to load it, or :write! to overwrite it")
}

/// How to read a file: what of the settings matters to it.
#[derive(Clone, Copy)]
pub struct FileReader {
    editor_config: bool,
    default_line_ending: LineEnding,
}

/// A file read from the disk, to make a document of: [`FileReader::read`] is what opening a file
/// waits for the disk for, and can run on another thread.
pub struct FileRead {
    text: Rope,
    encoding: &'static Encoding,
    has_bom: bool,
    editor_config: EditorConfig,
    /// The file as it was read.
    disk: Known,
}

impl FileReader {
    pub fn new(config: &Config) -> Self {
        Self {
            editor_config: config.editor_config,
            default_line_ending: config.default_line_ending.into(),
        }
    }

    /// Reads the file at `path`. Encoding is auto-detected, but it can be manually overwritten with
    /// the `encoding` parameter.
    pub fn read(
        self,
        path: &Path,
        mut encoding: Option<&'static Encoding>,
    ) -> Result<FileRead, DocumentOpenError> {
        // If the path is not a regular file (e.g.: /dev/random) it should not be opened.
        if path.metadata().is_ok_and(|metadata| !metadata.is_file()) {
            return Err(DocumentOpenError::IrregularFile);
        }

        let editor_config = if self.editor_config {
            EditorConfig::find(path)
        } else {
            EditorConfig::default()
        };
        encoding = encoding.or(editor_config.encoding);

        // Open the file if it exists, otherwise assume it is a new file (and thus empty).
        let mut disk = Known::NoFile;
        let (text, encoding, has_bom) = if path.exists() {
            let mut file = std::fs::File::open(path)?;
            let mtime_len = DiskState::stat(path);
            let mut bytes = Vec::new();
            io::Read::read_to_end(&mut file, &mut bytes)?;
            disk = mtime_len
                .map(|mtime_len| DiskState::of(mtime_len, &bytes))
                .into();
            from_reader(&mut &bytes[..], encoding)?
        } else {
            let line_ending = editor_config
                .line_ending
                .unwrap_or(self.default_line_ending);
            let encoding = encoding.unwrap_or(encoding::UTF_8);
            (Rope::from(line_ending.as_str()), encoding, false)
        };
        Ok(FileRead {
            text,
            encoding,
            has_bom,
            editor_config,
            disk,
        })
    }
}

impl Document {
    /// Create a new document from `path`. Encoding is auto-detected, but it can be manually
    /// overwritten with the `encoding` parameter.
    pub fn open(
        path: &Path,
        encoding: Option<&'static Encoding>,
        detect_language: bool,
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Result<Self, DocumentOpenError> {
        let read = FileReader::new(&config.load()).read(path, encoding)?;
        Ok(Self::from_read(
            path,
            read,
            detect_language,
            config,
            syn_loader,
        ))
    }

    /// The document of the file at `path`, which was read already.
    pub fn from_read(
        path: &Path,
        read: FileRead,
        detect_language: bool,
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Self {
        let loader = syn_loader.load();
        let encoding = Some((read.encoding, read.has_bom));
        let mut doc = Self::from(read.text, encoding, config, syn_loader);

        // set the path and try detecting the language
        doc.set_path_impl(Some(path), false);
        doc.disk.loaded(read.disk);
        if detect_language {
            doc.detect_language(&loader);
        }

        doc.editor_config = read.editor_config;
        doc.detect_indent_and_line_ending();

        doc
    }

    /// The same as [`format`], but only returns formatting changes if auto-formatting
    /// is configured.
    pub fn auto_format(
        &self,
        editor: &Editor,
    ) -> Option<BoxFuture<'static, Result<Transaction, FormatterError>>> {
        if self.language_config()?.auto_format {
            self.format(editor)
        } else {
            None
        }
    }

    /// If supported, returns the changes that should be applied to this document in order
    /// to format it nicely.
    // We can't use anyhow::Result here since the output of the future has to be
    // clonable to be used as shared future. So use a custom error type.
    pub fn format(
        &self,
        editor: &Editor,
    ) -> Option<BoxFuture<'static, Result<Transaction, FormatterError>>> {
        if let Some((fmt_cmd, fmt_args)) = self
            .language_config()
            .and_then(|c| c.formatter.as_ref())
            .and_then(|formatter| {
                Some((
                    vortex_stdx::env::which(&formatter.command).ok()?,
                    &formatter.args,
                ))
            })
        {
            log::debug!(
                "formatting '{}' with command '{}', args {fmt_args:?}",
                self.display_name(),
                fmt_cmd.display(),
            );
            use std::process::Stdio;
            let text = self.text().clone();

            let mut process = tokio::process::Command::new(&fmt_cmd);

            if let Some(doc_dir) = self.path.as_ref().and_then(|path| path.parent()) {
                process.current_dir(doc_dir);
            }

            let args = match fmt_args
                .iter()
                .map(|content| expansion::expand(editor, Token::expand(content)))
                .collect::<Result<Vec<_>, _>>()
            {
                Ok(args) => args,
                Err(err) => {
                    log::error!("Failed to expand formatter arguments: {err}");
                    let err = FormatterError::Arguments(err.to_string());
                    return Some(std::future::ready(Err(err)).boxed());
                }
            };

            process
                .args(args.iter().map(AsRef::as_ref))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let formatting_future = async move {
                let mut process = process
                    .spawn()
                    .map_err(|e| FormatterError::SpawningFailed {
                        command: fmt_cmd.to_string_lossy().into(),
                        error: e.kind(),
                    })?;

                let mut stdin = process.stdin.take().ok_or(FormatterError::BrokenStdin)?;
                let input_text = text.clone();
                let input_task = tokio::spawn(async move {
                    to_writer(&mut stdin, (encoding::UTF_8, false), &input_text).await
                    // Note that `stdin` is dropped here, causing the pipe to close. This can
                    // avoid a deadlock with `wait_with_output` below if the process is waiting on
                    // stdin to close before exiting.
                });
                let (input_result, output_result) = tokio::join! {
                    input_task,
                    process.wait_with_output(),
                };
                let _ = input_result.map_err(|_| FormatterError::BrokenStdin)?;
                let output = output_result.map_err(|_| FormatterError::WaitForOutputFailed)?;

                if !output.status.success() {
                    if !output.stderr.is_empty() {
                        let err = String::from_utf8_lossy(&output.stderr).to_string();
                        log::error!("Formatter error: {}", err);
                        return Err(FormatterError::NonZeroExitStatus(Some(err)));
                    }

                    return Err(FormatterError::NonZeroExitStatus(None));
                } else if !output.stderr.is_empty() {
                    log::debug!(
                        "Formatter printed to stderr: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                }

                let str = std::str::from_utf8(&output.stdout)
                    .map_err(|_| FormatterError::InvalidUtf8Output)?;

                Ok(vortex_core::diff::compare_ropes(&text, &Rope::from(str)))
            };
            return Some(formatting_future.boxed());
        };

        let text = self.text.clone();
        // finds first language server that supports formatting and then formats
        let language_server = self
            .language_servers_with_feature(LanguageServerFeature::Format)
            .next()?;
        let offset_encoding = language_server.offset_encoding();
        let request = language_server.text_document_formatting(
            self.identifier(),
            lsp::FormattingOptions {
                tab_size: self.tab_width() as u32,
                insert_spaces: matches!(self.indent_style, IndentStyle::Spaces(_)),
                ..Default::default()
            },
            None,
        )?;

        let fut = async move {
            let edits = request
                .await
                .unwrap_or_else(|e| {
                    log::warn!("LSP formatting failed: {}", e);
                    Default::default()
                })
                .unwrap_or_default();
            Ok(vortex_lsp::util::generate_transaction_from_edits(
                &text,
                edits,
                offset_encoding,
            ))
        };
        Some(fut.boxed())
    }

    pub fn save<P: Into<PathBuf>>(
        &mut self,
        path: Option<P>,
        force: bool,
    ) -> Result<
        impl Future<Output = Result<DocumentSavedEvent, anyhow::Error>> + 'static + Send,
        anyhow::Error,
    > {
        let path = path.map(|path| path.into());
        self.save_impl(path, force)

        // futures_util::future::Ready<_>,
    }

    /// The file a save to `path` (the document's own file without one) writes, when nothing
    /// refuses it. Without `force`, a save replaces no other file and no change that something else
    /// made to the document's own, and it loses no character that the encoding lacks.
    pub fn check_save(&mut self, path: Option<&Path>, force: bool) -> Result<PathBuf, Error> {
        let path = match (path, &self.path) {
            (Some(path), _) => vortex_stdx::path::canonicalize(path),
            (None, Some(path)) => path.clone(),
            (None, None) => bail!("Can't save with no path set!"),
        };
        let shown = || {
            vortex_stdx::path::get_relative_path(&path)
                .display()
                .to_string()
        };
        if path.is_dir() {
            bail!("can't write to {}: it is a directory", shown());
        }
        if force {
            return Ok(path);
        }
        let own = self
            .path
            .as_ref()
            .is_some_and(|own| *own == path || same_file(own, &path));
        if !own && path.exists() {
            bail!("{} already exists: ! overwrites it", shown());
        }
        // Only a real change of the content counts, not a new modification time.
        match own.then(|| self.disk_change()) {
            Some(DiskChange::Changed) => bail!(
                "{} changed on disk: :reload to load it, or :write! to overwrite it",
                self.display_name()
            ),
            Some(DiskChange::Created) => bail!(created_by_another(&self.display_name())),
            _ => (),
        }
        if let Some(lost) = first_lost(self.encoding, self.text()) {
            bail!(
                "can't save {}: {} has no '{}' (line {}), ! saves it as {}",
                shown(),
                self.encoding.name(),
                // a control character as its code
                lost.char.escape_debug(),
                lost.line + 1,
                lost.saved_as
            );
        }
        Ok(path)
    }

    /// The `Document`'s text is encoded according to its encoding and written to the file located
    /// at its `path()`.
    fn save_impl(
        &mut self,
        path: Option<PathBuf>,
        force: bool,
    ) -> Result<
        impl Future<Output = Result<DocumentSavedEvent, anyhow::Error>> + 'static + Send,
        anyhow::Error,
    > {
        log::debug!(
            "submitting save of doc '{:?}'",
            self.path().map(|path| path.to_string_lossy())
        );

        // we clone and move text + path into the future so that we asynchronously save the current
        // state without blocking any further edits.
        let text = self.text().clone();

        let path = self.check_save(path.as_deref(), force)?;
        // not in `check_save`, which comes before the features' part of a save: a Folio document
        // makes its folder there
        if !force && path.parent().is_some_and(|parent| !parent.exists()) {
            bail!("can't save file, parent directory does not exist (use :w! to create it)");
        }

        // A file that isn't there yet is only ever created: one that another program puts there
        // before the write is refused as it is by `check_save`.
        let only_new = !force && !path.exists();
        let refusal = created_by_another(&vortex_stdx::path::get_relative_path(&path).display());
        let own_write = self.disk.own_write();

        let identifier = self.path().map(|_| self.identifier());
        let language_servers: Vec<_> = self.language_servers.values().cloned().collect();

        // mark changes up to now as saved
        let current_rev = self.get_current_revision();
        let doc_id = self.id();
        let atomic_save = self.config.load().atomic_save;

        let encoding_with_bom_info = (self.encoding, self.has_bom);

        // We encode the file according to the `Document`'s encoding.
        let future = async move {
            use tokio::fs;
            if let Some(parent) = path.parent() {
                // TODO: display a prompt asking the user if the directories should be created
                if !parent.exists() {
                    if force {
                        std::fs::DirBuilder::new().recursive(true).create(parent)?;
                    } else {
                        bail!("can't save file, parent directory does not exist (use :w! to create it)");
                    }
                }
            }

            let write_path = tokio::fs::read_link(&path)
                .await
                .ok()
                .and_then(|p| {
                    if p.is_relative() {
                        path.parent().map(|parent| parent.join(p))
                    } else {
                        Some(p)
                    }
                })
                .unwrap_or_else(|| path.clone());

            if readonly(&write_path) {
                bail!(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Path is read only"
                ));
            }

            // an earlier save of this document may have created it since
            let only_new = only_new && !own_write.is_at(&path);
            ensure!(!only_new || !path.exists(), refusal);

            // Assume it is a hardlink to prevent data loss if the metadata cant be read
            let is_hardlink = vortex_stdx::faccess::hardlink_count(&write_path).unwrap_or(2) > 1;
            let is_symlink = match tokio::fs::symlink_metadata(&write_path).await {
                Ok(meta) => meta.is_symlink(),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
                Err(err) => return Err(err.into()),
            };
            let must_copy = is_hardlink || is_symlink;
            let backup = if path.exists() && atomic_save {
                let path_ = write_path.clone();
                // hacks: we use tempfile to handle the complex task of creating
                // non clobbered temporary path for us we don't want
                // the whole automatically delete path on drop thing
                // since the path doesn't exist yet, we just want
                // the path
                tokio::task::spawn_blocking(move || -> Option<PathBuf> {
                    let mut builder = tempfile::Builder::new();
                    builder.prefix(path_.file_name()?).suffix(".bck");

                    let backup_path = if must_copy {
                        builder
                            .make_in(path_.parent()?, |backup| std::fs::copy(&path_, backup))
                            .ok()?
                            .into_temp_path()
                    } else {
                        builder
                            .make_in(path_.parent()?, |backup| std::fs::rename(&path_, backup))
                            .ok()?
                            .into_temp_path()
                    };

                    backup_path.keep().ok()
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            own_write.begin(&path);
            let created: anyhow::Result<_> = if only_new {
                match fs::File::create_new(&write_path).await {
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                        if path.exists() {
                            Err(anyhow!(refusal))
                        } else {
                            // a link to a file that isn't there
                            fs::File::create(&write_path).await.map_err(Error::from)
                        }
                    }
                    created => created.map_err(Error::from),
                }
            } else {
                fs::File::create(&write_path).await.map_err(Error::from)
            };
            let is_created = created.is_ok();
            let write_result: anyhow::Result<ContentHash> = async {
                let mut dst = BufWriter::with_capacity(
                    WRITE,
                    Hashed {
                        file: created?,
                        hash: ContentHash::default(),
                    },
                );
                to_writer(&mut dst, encoding_with_bom_info, &text).await?;
                let Hashed { file: dst, hash } = dst.into_inner();
                // Ignore ENOTSUP/EOPNOTSUPP (Operation not supported) errors from sync_all()
                // This is known to occur on SMB filesystems on macOS where fsync is not supported
                match dst.sync_all().await {
                    Ok(_) => (),
                    Err(err) if err.kind() == io::ErrorKind::Unsupported => (),
                    // Some extra OS errors are thrown on macOS for example if fsync is not
                    // available for this filesystem. NOTE: on macOS, ENOTSUP and EOPNOTSUPP are
                    // not the same code, so we need to suppress the unreachable_patterns lint on
                    // Unix generally.
                    #[allow(unreachable_patterns)]
                    Err(err)
                        if matches!(err.raw_os_error(), Some(libc::ENOTSUP | libc::EOPNOTSUPP)) => {
                    }
                    Err(err) => return Err(err.into()),
                }
                Ok(hash)
            }
            .await;

            let save_time = match fs::metadata(&write_path).await {
                Ok(metadata) => metadata.modified().unwrap_or(SystemTime::now()),
                Err(_) => SystemTime::now(),
            };

            if let Some(backup) = backup {
                if must_copy {
                    let mut delete = true;
                    if write_result.is_err() {
                        // Restore backup
                        let _ = tokio::fs::copy(&backup, &write_path).await.map_err(|e| {
                            delete = false;
                            log::error!("Failed to restore backup on write failure: {e}")
                        });
                    }

                    if delete {
                        // Delete backup
                        let _ = tokio::fs::remove_file(backup)
                            .await
                            .map_err(|e| log::error!("Failed to remove backup file on write: {e}"));
                    }
                } else if write_result.is_err() {
                    // restore backup
                    let _ = tokio::fs::rename(&backup, &write_path)
                        .await
                        .map_err(|e| log::error!("Failed to restore backup on write failure: {e}"));
                } else {
                    // copy metadata and delete backup
                    let write_path = write_path.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = copy_metadata(&backup, &write_path)
                            .map_err(|e| log::error!("Failed to copy metadata on write: {e}"));
                        let _ = std::fs::remove_file(backup)
                            .map_err(|e| log::error!("Failed to remove backup file on write: {e}"));
                    })
                    .await;
                }
            }

            // half a file isn't there to be found by the next save
            if only_new && is_created && write_result.is_err() {
                let _ = fs::remove_file(&write_path).await;
            }
            own_write.end(&path, write_result.is_ok());
            let hash = write_result?;

            let event = DocumentSavedEvent {
                disk: DiskState::stat(&path).map(|mtime_len| hash.state(mtime_len)),
                revision: current_rev,
                save_time,
                doc_id,
                path,
                text: text.clone(),
            };

            for language_server in language_servers {
                if !language_server.is_initialized() {
                    continue;
                }
                if let Some(id) = identifier.clone() {
                    language_server.text_document_did_save(id, &text);
                }
            }

            Ok(event)
        };

        // (on a thread of its own once it is its turn: a large file is encoded for a while)
        Ok(async move { tokio::spawn(future).await? })
    }

    pub fn pickup_last_saved_time(&mut self) {
        let last_saved_time = match self.path() {
            Some(path) => match path.metadata() {
                Ok(metadata) => match metadata.modified() {
                    Ok(mtime) => mtime,
                    Err(err) => {
                        log::debug!("Could not fetch file system's mtime, falling back to current system time: {}", err);
                        SystemTime::now()
                    }
                },
                Err(err) => {
                    log::debug!("Could not fetch file system's mtime, falling back to current system time: {}", err);
                    SystemTime::now()
                }
            },
            None => SystemTime::now(),
        };
        self.disk.set_last_saved_time(last_saved_time);
    }

    /// Compares the file on disk with what this document loaded or last wrote. A file that another
    /// program created since is compared with the text.
    ///
    /// Costs a `stat` when the modification time and size are the same. Otherwise the file is
    /// read and hashed: the same content only updates the stored state (and
    /// `last_saved_time`), so touching a file is not a change.
    pub fn disk_change(&mut self) -> DiskChange {
        let (encoding, text) = ((self.encoding, self.has_bom), &self.text);
        self.disk.change(self.path.as_deref(), |bytes| {
            to_bytes(encoding, text) == bytes
        })
    }

    /// Whether the user was not yet told that the disk content found by the last
    /// [`Self::disk_change`] is different. Asking counts as telling.
    pub fn take_disk_change_warning(&mut self) -> bool {
        self.disk.take_warning()
    }

    /// Takes the file as it is now for the state of the disk.
    pub(super) fn refresh_disk_state(&mut self) {
        self.disk.refresh(self.path.as_deref());
    }

    // Detect if the file is readonly and change the readonly field if necessary
    pub fn detect_readonly(&mut self) {
        // Allows setting the flag for files the user cannot modify, like root files
        self.readonly = match &self.path {
            None => false,
            Some(p) => readonly(p),
        };
    }

    /// Reload the document from its path.
    pub fn reload(
        &mut self,
        view: &mut View,
        provider_registry: &DiffProviderRegistry,
        trust_full: bool,
    ) -> Result<(), Error> {
        // A file that another program created is read as when it is opened, unless the encoding was
        // chosen for it.
        let chosen = !self.disk.is_new_file()
            || self.encoding != encoding::UTF_8
            || self.editor_config.encoding.is_some();
        let path = match self.path() {
            None => return Ok(()),
            Some(path) => match path.exists() {
                true => path.to_owned(),
                false => bail!("can't find file to reload from {:?}", self.display_name()),
            },
        };

        // Once we have a valid path we check if its readonly status has changed
        self.detect_readonly();

        let mtime_len = DiskState::stat(&path);
        let bytes = std::fs::read(&path)?;
        let (rope, encoding, has_bom) =
            from_reader(&mut &bytes[..], chosen.then_some(self.encoding))?;
        if !chosen {
            (self.encoding, self.has_bom) = (encoding, has_bom);
        }
        self.disk
            .loaded(mtime_len.map(|mtime_len| DiskState::of(mtime_len, &bytes)));

        // Calculate the difference between the buffer and source text, and apply it.
        // This is not considered a modification of the contents of the file regardless
        // of the encoding.
        let transaction = vortex_core::diff::compare_ropes(self.text(), &rope);
        self.apply(&transaction, view.id);
        self.append_changes_to_history(view);
        self.reset_modified();
        self.pickup_last_saved_time();
        self.detect_indent_and_line_ending();

        match provider_registry.get_diff_base(&path, trust_full) {
            Some(diff_base) => self.set_diff_base(diff_base),
            None => self.diffs.clear_base(),
        }

        self.diffs
            .set_head(provider_registry.get_current_head_name(&path, trust_full));

        Ok(())
    }

    /// Sets the [`Document`]'s encoding with the encoding correspondent to `label`.
    pub fn set_encoding(&mut self, label: &str) -> Result<(), Error> {
        let encoding =
            Encoding::for_label(label.as_bytes()).ok_or_else(|| anyhow!("unknown encoding"))?;

        self.encoding = encoding;

        Ok(())
    }

    /// Whether the file starts with a byte order mark, which its text is without.
    pub fn has_bom(&self) -> bool {
        self.has_bom
    }

    /// Returns the [`Document`]'s current encoding.
    pub fn encoding(&self) -> &'static Encoding {
        self.encoding
    }

    /// sets the document path without sending events to various
    /// observers (like LSP), in most cases `Editor::set_doc_path`
    /// should be used instead
    pub fn set_path(&mut self, path: Option<&Path>) {
        self.set_path_impl(path, true);
    }

    fn set_path_impl(&mut self, path: Option<&Path>, read_disk: bool) {
        let path = path.map(vortex_stdx::path::canonicalize);

        // `take` to remove any prior relative path that may have existed.
        // This will get set in `relative_path()`.
        self.relative_path.take();
        // Same story: invalidate so the next workspace_root() recomputes against the new path.
        self.workspace_root.take();

        // if parent doesn't exist we still want to open the document
        // and error out when document is saved
        self.path = path;

        self.detect_readonly();
        self.pickup_last_saved_time();
        if read_disk {
            self.refresh_disk_state();
        }
    }
}

#[derive(Clone, Debug)]
pub enum FormatterError {
    Arguments(String),
    SpawningFailed {
        command: String,
        error: std::io::ErrorKind,
    },
    BrokenStdin,
    WaitForOutputFailed,
    InvalidUtf8Output,
    NonZeroExitStatus(Option<String>),
}

impl std::error::Error for FormatterError {}

impl Display for FormatterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Arguments(error) => write!(f, "Formatter arguments: {error}"),
            Self::SpawningFailed { command, error } => {
                write!(f, "Failed to spawn formatter {}: {:?}", command, error)
            }
            Self::BrokenStdin => write!(f, "Could not write to formatter stdin"),
            Self::WaitForOutputFailed => write!(f, "Waiting for formatter output failed"),
            Self::InvalidUtf8Output => write!(f, "Invalid UTF-8 formatter output"),
            Self::NonZeroExitStatus(Some(output)) => write!(f, "Formatter error: {}", output),
            Self::NonZeroExitStatus(None) => {
                write!(f, "Formatter exited with non zero exit status")
            }
        }
    }
}

#[cfg(test)]
mod test {
    use arc_swap::ArcSwap;

    use super::*;

    fn open_doc(path: &Path) -> Document {
        let config = Arc::new(ArcSwap::new(Arc::new(crate::editor::Config::default())));
        let loader = Arc::new(ArcSwap::from_pointee(syntax::Loader::default()));
        Document::open(path, None, false, config, loader).unwrap()
    }

    fn set_mtime(path: &Path, secs: u64) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn disk_change_detects_real_changes_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        std::fs::write(&path, "one\n").unwrap();
        set_mtime(&path, 1_000_000);
        let mut doc = open_doc(&path);
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);

        // touched, same content: unchanged, and the state follows
        set_mtime(&path, 1_000_100);
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);
        assert_eq!(
            doc.disk.last_saved_time(),
            path.metadata().unwrap().modified().unwrap()
        );
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);

        // other content, even of the same size
        std::fs::write(&path, "two\n").unwrap();
        set_mtime(&path, 1_000_200);
        assert_eq!(doc.disk_change(), DiskChange::Changed);
        assert!(doc.take_disk_change_warning());
        assert_eq!(doc.disk_change(), DiskChange::Changed);
        assert!(!doc.take_disk_change_warning());

        // and it can't be saved over without force
        assert!(doc.save_impl(None, false).is_err());

        std::fs::remove_file(&path).unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Missing);
    }

    #[test]
    fn disk_change_is_unchanged_after_reload_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        std::fs::write(&path, "one\n").unwrap();
        let mut doc = open_doc(&path);

        std::fs::write(&path, "other\n").unwrap();
        set_mtime(&path, 2_000_000);
        assert_eq!(doc.disk_change(), DiskChange::Changed);
        let mut view = View::new(doc.id(), Default::default());
        doc.ensure_view_init(view.id);
        doc.reload(&mut view, &DiffProviderRegistry::default(), false)
            .unwrap();
        assert_eq!(doc.text().to_string(), "other\n");
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);

        // a save refreshes the state
        std::fs::write(&path, "written\n").unwrap();
        set_mtime(&path, 2_000_100);
        doc.set_last_saved_revision(0, SystemTime::now(), DiskState::read(&path));
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);
    }

    /// What a save wrote is known without reading the file again: here it is gone by then.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_save_tells_what_it_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        std::fs::write(&path, "one\n".repeat(200_000)).unwrap();
        let mut doc = open_doc(&path);
        let saved = doc.save_impl(None, true).unwrap().await.unwrap();
        let read = DiskState::read(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(read.is_some());
        assert_eq!(saved.disk, read);
    }

    /// A new buffer with `text` typed in it.
    fn new_doc(path: &Path, text: &str) -> Document {
        let mut doc = open_doc(path);
        let view = View::new(doc.id(), Default::default());
        doc.ensure_view_init(view.id);
        let typed = Transaction::insert(doc.text(), &vortex_core::Selection::point(0), text.into());
        doc.apply(&typed, view.id);
        doc
    }

    #[test]
    fn a_new_file_that_another_program_created_is_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let mut doc = new_doc(&path, "mine");
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);

        std::fs::write(&path, "theirs\n").unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Created);
        assert!(doc.take_disk_change_warning());
        assert_eq!(doc.disk_change(), DiskChange::Created);
        assert!(!doc.take_disk_change_warning());
        let refused = doc.check_save(None, false).unwrap_err().to_string();
        assert!(refused.contains("created by another program"), "{refused}");
        assert!(doc.check_save(None, true).is_ok());

        // gone again: as before
        std::fs::remove_file(&path).unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);

        // the same content as the buffer's is no conflict, and is what is on disk from then on
        std::fs::write(&path, "mine\n").unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);
        std::fs::write(&path, "theirs\n").unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Changed);
    }

    #[tokio::test]
    async fn a_file_created_between_the_check_and_the_write_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let mut doc = new_doc(&path, "mine");
        let save = doc.save_impl(None, false).unwrap();
        std::fs::write(&path, "theirs\n").unwrap();
        let refused = save.await.unwrap_err().to_string();
        assert!(refused.contains("created by another program"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs\n");
        // nothing but the file is left, no backup either
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // to another path too
        let other = dir.path().join("other.txt");
        let save = doc.save_impl(Some(other.clone()), false).unwrap();
        std::fs::write(&other, "theirs\n").unwrap();
        assert!(save.await.is_err());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "theirs\n");
    }

    /// A file that is read on another thread has its document only later.
    #[test]
    fn a_file_created_after_it_was_looked_for_is_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let config = Config::default();
        let read = FileReader::new(&config).read(&path, None).unwrap();
        std::fs::write(&path, "theirs\n").unwrap();
        let mut doc = Document::from_read(
            &path,
            read,
            false,
            Arc::new(ArcSwap::from_pointee(config)),
            Arc::new(ArcSwap::from_pointee(syntax::Loader::default())),
        );
        assert_eq!(doc.disk_change(), DiskChange::Created);
        let refused = doc.check_save(None, false).unwrap_err().to_string();
        assert!(refused.contains("created by another program"), "{refused}");
    }

    #[tokio::test]
    async fn a_large_new_file_is_written_whole_and_known() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        // not a multiple of what is written at a time
        let text = "one\n".repeat(200_001);
        let mut doc = new_doc(&path, &text);
        let mut saved = doc.save_impl(None, false).unwrap().await.unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written, doc.text().to_string());
        assert_eq!(saved.disk, DiskState::read(&path));
        doc.saved(&saved);
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);
        std::fs::write(&path, "theirs\n").unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Changed);

        // it was gone before the save could say what it wrote
        std::fs::remove_file(&path).unwrap();
        saved.disk = None;
        doc.saved(&saved);
        assert_eq!(doc.disk_change(), DiskChange::Unchanged);
        std::fs::write(&path, "theirs\n").unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Created);
    }

    #[tokio::test]
    async fn a_new_file_is_written_twice_before_the_first_save_is_heard_of() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let mut doc = new_doc(&path, "one");
        let first = doc.save_impl(None, false).unwrap();
        // both queued before either is written
        let second = doc.save_impl(None, false).unwrap();
        first.await.unwrap();
        second.await.unwrap();
        // and one more, of another text, while the file isn't known to exist
        let view = View::new(doc.id(), Default::default());
        doc.ensure_view_init(view.id);
        let typed = Transaction::insert(doc.text(), doc.selection(view.id), "two ".into());
        doc.apply(&typed, view.id);
        doc.save_impl(None, false).unwrap().await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            doc.text().to_string()
        );
    }

    #[tokio::test]
    async fn a_new_file_is_written_through_a_link_to_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("first"), dir.path().join("second"));
        std::os::unix::fs::symlink(&second, &first).unwrap();
        std::os::unix::fs::symlink(dir.path().join("file"), &second).unwrap();
        let mut doc = new_doc(&first, "mine");
        doc.save_impl(None, false).unwrap().await.unwrap();
        let written = std::fs::read_to_string(dir.path().join("file")).unwrap();
        assert_eq!(written, "mine\n");
    }

    #[test]
    fn a_created_file_is_read_in_its_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.txt");
        let mut doc = open_doc(&path);
        let bytes = [0xff, 0xfe, b'h', 0, 0xe9, 0, b'\n', 0];
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(doc.disk_change(), DiskChange::Created);
        let mut view = View::new(doc.id(), Default::default());
        doc.ensure_view_init(view.id);
        doc.reload(&mut view, &DiffProviderRegistry::default(), false)
            .unwrap();
        assert_eq!(doc.text().to_string(), "h\u{e9}\n");
        assert_eq!(to_bytes((doc.encoding, doc.has_bom), doc.text()), bytes);
    }
}
