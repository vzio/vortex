use std::collections::HashMap;

use anyhow::anyhow;
use futures_util::{
    stream::{self, select_all::SelectAll, Flatten, Once},
    StreamExt,
};
use tokio::sync::mpsc::UnboundedSender;
use tokio_stream::wrappers::UnboundedReceiverStream;

use crate::{
    document::{DocumentSavedEventFuture, DocumentSavedEventResult},
    DocumentId,
};

type Save = Once<DocumentSavedEventFuture>;

/// The writes of the documents in flight: the channel each document sends its save through, the
/// queue the saves come out of, and what is said when a save completes.
pub struct Saving {
    // We Flatten<> to resolve the inner DocumentSavedEventFuture. For that we need a stream of streams, hence the Once<>.
    // https://stackoverflow.com/a/66875668
    senders: HashMap<DocumentId, UnboundedSender<Save>>,
    queue: SelectAll<Flatten<UnboundedReceiverStream<Save>>>,
    write_count: usize,
    /// Messages shown instead of `'file' written` when the save of these documents completes
    /// (fork feature: a hunk revert says how to undo it).
    messages: HashMap<DocumentId, String>,
    /// Errors shown instead of `'file' written` when the save of these documents completes: why
    /// others, written with them, could not be.
    errors: HashMap<DocumentId, String>,
    /// A note said after the message of a document's next save, in parentheses (the Markdown
    /// formatter's fallback, `prettier not found: tables aligned`).
    notes: HashMap<DocumentId, String>,
}

impl Saving {
    pub fn new() -> Self {
        Self {
            senders: HashMap::new(),
            queue: SelectAll::new(),
            write_count: 0,
            messages: HashMap::new(),
            errors: HashMap::new(),
            notes: HashMap::new(),
        }
    }

    /// Opens the channel the saves of a new document go through.
    pub(super) fn open(&mut self, doc: DocumentId) {
        let (save_sender, save_receiver) = tokio::sync::mpsc::unbounded_channel();
        self.senders.insert(doc, save_sender);

        let stream = UnboundedReceiverStream::new(save_receiver).flatten();
        self.queue.push(stream);
    }

    /// Closes the channel of a document: this disallows any follow-up writes.
    pub(super) fn close(&mut self, doc: DocumentId) {
        self.senders.remove(&doc);
    }

    /// Queues the write of a document.
    pub(super) fn send(
        &mut self,
        doc: DocumentId,
        future: DocumentSavedEventFuture,
    ) -> anyhow::Result<()> {
        self.senders
            .get(&doc)
            .ok_or_else(|| anyhow::format_err!("saves are closed for this document!"))?
            .send(stream::once(future))
            .map_err(|err| anyhow!("failed to send save event: {}", err))?;

        self.write_count += 1;

        Ok(())
    }

    /// Waits for the next write to complete.
    pub(super) async fn next(&mut self) -> Option<DocumentSavedEventResult> {
        let event = self.queue.next().await?;
        self.write_count -= 1;
        Some(event)
    }

    /// Whether a write is still in flight.
    pub fn pending(&self) -> bool {
        self.write_count > 0
    }

    /// Says `message` instead of `'file' written` when the next save of `doc` completes.
    pub fn say(&mut self, doc: DocumentId, message: String) {
        self.messages.insert(doc, message);
    }

    /// Takes back what `say` set for `doc`.
    pub fn forget_message(&mut self, doc: DocumentId) {
        self.messages.remove(&doc);
    }

    /// Takes the message of the save that just completed.
    pub fn take_message(&mut self, doc: DocumentId) -> Option<String> {
        self.messages.remove(&doc)
    }

    /// Shows `error` instead of `'file' written` when the next save of `doc` completes.
    pub fn say_error(&mut self, doc: DocumentId, error: String) {
        self.errors.insert(doc, error);
    }

    /// Takes the error to show for the save that just completed.
    pub fn take_error(&mut self, doc: DocumentId) -> Option<String> {
        self.errors.remove(&doc)
    }

    /// Adds `note` in parentheses to the message of the next save of `doc`.
    pub fn note(&mut self, doc: DocumentId, note: String) {
        self.notes.insert(doc, note);
    }

    /// Takes back what `note` set for `doc`.
    pub fn forget_note(&mut self, doc: DocumentId) {
        self.notes.remove(&doc);
    }

    /// Takes the note of the save that just completed.
    pub fn take_note(&mut self, doc: DocumentId) -> Option<String> {
        self.notes.remove(&doc)
    }
}

impl Default for Saving {
    fn default() -> Self {
        Self::new()
    }
}
