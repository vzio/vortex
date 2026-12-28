//! The life of the type, the field or the variable whose page is open ([`vortex_codex::life`]): its
//! questions asked, of its server and of the repository's text, round after round, and what is known
//! sent after each.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

use futures_util::{stream, StreamExt};
use parking_lot::Mutex;
use vortex_codex::documents::TempDocument;
use vortex_codex::life::{self, Answer, Ask, File, Known, Life, Spot};
use vortex_codex::lsp as asks;
use vortex_codex::model::{Relation, Update};
use vortex_core::Rope;
use vortex_lsp::{lsp, Client, OffsetEncoding};

use super::{Attempt, Gather, Job, Message, Plan};

/// How many questions a server has at once.
const AT_ONCE: usize = 8;
/// The text of the files kept read, at the most.
const KEPT: usize = 8 * 1024 * 1024;

/// A life, as far as it is told.
#[derive(Debug, Clone)]
pub struct Told {
    pub life: Arc<Life>,
    /// The questions answered, of those asked; `None` when it is all told.
    pub asking: Option<(usize, usize)>,
    /// Nothing is missing in it: it may be told again meanwhile.
    pub is_whole: bool,
    /// Its declaration isn't read by the grammar: there is no life to tell of it.
    pub is_unread: bool,
    /// The questions that the server didn't answer.
    pub failed: usize,
    /// The server asked.
    pub server: Option<String>,
}

/// The files read lately, as they were on the disk.
#[derive(Default)]
pub struct Files(Mutex<HashMap<PathBuf, Read>>);

/// When a file was written, and what is read of it, if its language has a query.
type Read = (SystemTime, Option<Arc<File>>);

impl Files {
    fn get(&self, path: &Path, changed: SystemTime) -> Option<Option<Arc<File>>> {
        let files = self.0.lock();
        let (at, file) = files.get(path)?;
        (*at == changed).then(|| file.clone())
    }

    fn keep(&self, path: PathBuf, changed: SystemTime, file: Option<Arc<File>>) {
        let mut files = self.0.lock();
        let size = |file: &Option<Arc<File>>| file.as_ref().map_or(0, |file| file.text.len());
        let all: usize = files.values().map(|(_, file)| size(file)).sum();
        if all + size(&file) > KEPT {
            files.clear();
        }
        files.insert(path, (changed, file));
    }
}

/// Stops the search when the task that waits for it is dropped.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// One telling: what it has read and opened.
struct Asker<'a> {
    gather: &'a Gather,
    plan: &'a Plan,
    client: Option<&'a Arc<Client>>,
    /// The files as they are in this telling, whatever changes meanwhile.
    read: Mutex<HashMap<PathBuf, Option<Arc<File>>>>,
    /// Open on the server until the end.
    open: Mutex<HashMap<PathBuf, Option<TempDocument>>>,
}

impl Gather {
    /// Runs a [`Job::Life`].
    pub(super) async fn life(&self, job: &Job, plan: &Plan, attempt: &Attempt<'_>) -> Option<()> {
        let Job::Life {
            file: path,
            generation,
            at,
            is_type,
            server,
            ..
        } = job
        else {
            return None;
        };
        let client = server.and_then(|server| plan.servers.get(server));
        let asker = Asker {
            gather: self,
            plan,
            client,
            read: Mutex::default(),
            open: Mutex::default(),
        };
        let file = asker.file(path).await?;
        let start = file.byte_in(*at, asker.encoding());
        let mut known = Known::default();
        known.twins = plan.twins.clone();
        let is_unread = !file.declares(start);
        let mut failed = 0;
        loop {
            // (some servers call a type that is another's name a variable)
            let life = match *is_type || file.is_type_at(start) {
                true => life::of_type(&file, start, &mut known),
                false => life::of_value(&file, start, &mut known),
            };
            let missing = match is_unread {
                true => Vec::new(),
                false => known.missing(),
            };
            let asking = (!missing.is_empty()).then(|| known.progress());
            if asking.is_none() && attempt.postpone() {
                return Some(());
            }
            let told = Told {
                life: Arc::new(life),
                asking,
                is_whole: asking.is_none(),
                is_unread,
                failed,
                server: client.map(|client| client.name().to_string()),
            };
            self.send(Message::Life {
                file: path.clone(),
                generation: *generation,
                at: *at,
                told,
            });
            if missing.is_empty() {
                break;
            }
            let mut answers = stream::iter(missing)
                .map(|ask| asker.answer(ask))
                .buffer_unordered(AT_ONCE);
            while let Some((ask, answer)) = answers.next().await {
                // (that a server fails to answer one isn't that there is no server)
                let answer = answer.unwrap_or_else(|_| {
                    failed += 1;
                    Some(Vec::new())
                });
                known.tell(ask, answer);
            }
        }
        self.send(Message::Update(Update::Related {
            file: path.clone(),
            generation: *generation,
            symbol: *at,
            relation: Relation::Life,
            places: Vec::new(),
            outside: Vec::new(),
            first: true,
            done: true,
            error: None,
        }));
        Some(())
    }
}

impl Asker<'_> {
    fn encoding(&self) -> OffsetEncoding {
        let client = self.client;
        client.map_or(OffsetEncoding::Utf8, |client| client.offset_encoding())
    }

    /// The file at `path`, read for what it does; `None` when it can't be.
    async fn file(&self, path: &Path) -> Option<Arc<File>> {
        if let Some(file) = self.read.lock().get(path) {
            return file.clone();
        }
        let open = self.plan.texts.get(path).cloned();
        let changed = match open {
            Some(_) => None,
            None => {
                let data = tokio::fs::metadata(path).await.ok();
                data.and_then(|data| data.modified().ok())
            }
        };
        let kept = changed.and_then(|changed| self.gather.files.get(path, changed));
        let file = match kept {
            Some(file) => file,
            None => {
                let loader = self.gather.loader.clone();
                let (path, aside) = (path.to_path_buf(), self.plan.aside.clone());
                let read = tokio::task::spawn_blocking(move || {
                    let text = match open {
                        Some(text) => text,
                        None => Rope::from(std::fs::read_to_string(&path).ok()?.as_str()),
                    };
                    let aside = aside.contains(&path);
                    let file = File::read(&loader, &path, &text, aside).map(Arc::new);
                    if let Some(changed) = changed {
                        return Some((path, Some(changed), file));
                    }
                    Some((path, None, file))
                });
                let (path, changed, file) = read.await.ok()??;
                if let Some(changed) = changed {
                    self.gather.files.keep(path, changed, file.clone());
                }
                file
            }
        };
        let mut read = self.read.lock();
        read.insert(path.to_path_buf(), file.clone());
        file
    }

    async fn answer(&self, ask: Ask) -> (Ask, anyhow::Result<Answer>) {
        let answer = match &ask {
            Ask::Written(name) => Ok(Some(self.written(vec![name.clone()], false).await)),
            Ask::Calls(names) => Ok(Some(self.written(names.clone(), true).await)),
            Ask::References(path, at) | Ask::Kinds(path, at) | Ask::Definition(path, at) => {
                match self.client {
                    Some(client) => self.asked(client, &ask, path, *at).await.map(Some),
                    None => Ok(None),
                }
            }
        };
        (ask, answer)
    }

    /// Asks the server about what is at `at` of the file at `path`.
    async fn asked(
        &self,
        client: &Arc<Client>,
        ask: &Ask,
        path: &Path,
        at: usize,
    ) -> anyhow::Result<Vec<Spot>> {
        let unreadable = || anyhow::anyhow!("unreadable");
        let file = self.file(path).await.ok_or_else(unreadable)?;
        let uri = lsp::Url::from_file_path(path).map_err(|_| unreadable())?;
        if !self.plan.texts.contains_key(path) && !self.open.lock().contains_key(path) {
            let text = Rope::from(file.text.as_str());
            let document = self
                .gather
                .document(client, path, &text, &self.plan.texts)
                .and_then(|(_, document)| document);
            // (another question of the same round may have opened it meanwhile)
            self.open
                .lock()
                .entry(path.to_path_buf())
                .or_insert(document);
        }
        let place = file.place_in(at, self.encoding());
        let found = match ask {
            Ask::References(..) => {
                let mut found = Vec::new();
                asks::references_streamed(client, &uri, place, |batch| found.extend(batch)).await?;
                found
            }
            Ask::Kinds(..) => asks::implementations(client, &uri, place).await?,
            _ => {
                let mut found = asks::definition(client, &uri, place).await?;
                // one outside of the repository is known, too: it leads there
                let root = &self.gather.root;
                let here = |one: &lsp::Location| {
                    let path = one.uri.to_file_path();
                    path.is_ok_and(|path| path.starts_with(root))
                };
                if !found.is_empty() && !found.iter().any(here) {
                    return Ok(vec![Spot::outside()]);
                }
                found.retain(here);
                found
            }
        };
        let mut spots: Vec<Spot> = Vec::new();
        for location in found {
            let Ok(path) = location.uri.to_file_path() else {
                continue;
            };
            if !path.starts_with(&self.gather.root) {
                continue;
            }
            let Some(file) = self.file(&path).await else {
                continue;
            };
            let start = location.range.start;
            let at = file.byte_in((start.line, start.character), self.encoding());
            let spot = Spot::new(&file, at);
            if !spots.contains(&spot) {
                spots.push(spot);
            }
        }
        spots.sort_by(|a, b| (&a.file.path, a.at).cmp(&(&b.file.path, b.at)));
        Ok(spots)
    }

    /// Where `names` are written in the code; `calls`: only where they are called, or defined.
    async fn written(&self, names: Vec<String>, calls: bool) -> Vec<Spot> {
        let stop = Stop(Arc::default());
        let stopped = stop.0.clone();
        let (files, texts) = (self.plan.files.clone(), self.plan.texts.clone());
        let wanted = names.clone();
        let search = tokio::task::spawn_blocking(move || {
            let open = |path: &Path| texts.get(path).map(|text| text.to_string());
            life::files_with(&files, &wanted, open, &stopped)
        });
        let mut spots = Vec::new();
        for path in search.await.unwrap_or_default() {
            let Some(file) = self.file(&path).await else {
                continue;
            };
            for name in &names {
                for at in file.written(name) {
                    if !calls || file.is_called(at) {
                        spots.push(Spot::new(&file, at));
                    }
                }
            }
        }
        spots
    }
}
