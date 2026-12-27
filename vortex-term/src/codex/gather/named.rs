//! What a server left out of a function's callers: its answer compared with the calls that have
//! the function's name ([`vortex_codex::named`]).
//!
//! A server doesn't say which calls it couldn't resolve. Of the places with the name that it didn't
//! tell of, each is asked by itself (its definition): one that leads here is one more caller, one
//! that leads elsewhere is of something else, and one without an answer is what the page says it
//! doesn't know. A name that so many places have that asking them all would take long says nothing
//! of this function, and nothing is said.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use vortex_codex::lsp as asks;
use vortex_codex::model::{Caller, Place, Relation, Update};
use vortex_core::Rope;
use vortex_lsp::{Client, OffsetEncoding};

use super::{Attempt, Gather, Job, Message, Plan};

/// The most places asked one by one: more have a common name.
const ASKED: usize = 40;
/// The most places by name shown where no server can tell anything of them.
const SHOWN: usize = 200;

/// Stops the search when the task that waits for it is dropped.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What a server says of one place with the name.
enum Said {
    Here,
    Elsewhere,
    Nothing,
}

impl Gather {
    /// Runs a [`Job::Named`].
    pub(super) async fn named(&self, job: &Job, plan: &Plan, attempt: &Attempt<'_>) -> Option<()> {
        let Job::Named {
            file,
            generation,
            at,
            lines,
            name,
            server,
        } = job
        else {
            return None;
        };
        let client = server.and_then(|server| plan.servers.get(server));
        let encoding = client.map_or(OffsetEncoding::Utf8, |client| client.offset_encoding());
        let mut places = self.places(plan, name, encoding).await;
        // its own name, where the query takes a definition for a call, and what it calls itself
        places.retain(|(path, place)| path != file || !(lines.0..=lines.1).contains(&place.0));
        let mut callers = Vec::new();
        if let Some(client) = client {
            let text = self.text(file, &plan.texts).await?;
            let (uri, _document) = self.document(client, file, &text, &plan.texts)?;
            let known: HashSet<(PathBuf, u32)> = asks::incoming_calls(client, &uri, *at)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(location, sites)| {
                    let path = location.uri.to_file_path().ok()?;
                    Some(sites.into_iter().map(move |(line, _)| (path.clone(), line)))
                })
                .flatten()
                .collect();
            places.retain(|(path, place)| !known.contains(&(path.clone(), place.0)));
            if places.len() > ASKED {
                places.clear();
            }
            let mut open = Vec::new();
            for (path, place) in std::mem::take(&mut places) {
                match self.leads(client, &path, place, (file, *lines), plan).await {
                    Said::Here => callers.push(Caller {
                        path,
                        at: place,
                        sites: vec![place],
                    }),
                    Said::Elsewhere => {}
                    Said::Nothing => open.push((path, place)),
                }
            }
            places = open;
        }
        places.truncate(SHOWN);
        if !callers.is_empty() {
            self.send(Message::Update(Update::Callers {
                file: file.clone(),
                generation: *generation,
                function: *at,
                callers,
                more: true,
                error: None,
                took: Default::default(),
            }));
        }
        if attempt.postpone() {
            return Some(());
        }
        let place = |(path, at)| Place { path, at };
        self.send(Message::Update(Update::Related {
            file: file.clone(),
            generation: *generation,
            symbol: *at,
            relation: Relation::Named,
            places: places.into_iter().map(place).collect(),
            outside: Vec::new(),
            first: true,
            done: true,
            error: None,
        }));
        Some(())
    }

    /// Every place in the plan's files where something called `name` is called.
    async fn places(
        &self,
        plan: &Plan,
        name: &str,
        encoding: OffsetEncoding,
    ) -> Vec<(PathBuf, (u32, u32))> {
        let stop = Stop(Arc::default());
        let (stopped, loader) = (stop.0.clone(), self.loader.clone());
        let (files, texts, name) = (plan.files.clone(), plan.texts.clone(), name.to_string());
        let search = tokio::task::spawn_blocking(move || {
            let open = |path: &Path| -> Option<Rope> { texts.get(path).cloned() };
            vortex_codex::named::calls(&loader, &files, &open, &name, encoding, &stopped)
        });
        search.await.unwrap_or_default()
    }

    /// Whether `client` says that the name at `place` of `path` is what is on `target`.
    async fn leads(
        &self,
        client: &Arc<Client>,
        path: &Path,
        place: (u32, u32),
        target: (&Path, (u32, u32)),
        plan: &Plan,
    ) -> Said {
        let Some(text) = self.text(path, &plan.texts).await else {
            return Said::Nothing;
        };
        let Some((uri, _document)) = self.document(client, path, &text, &plan.texts) else {
            return Said::Nothing;
        };
        let answer = asks::definition(client, &uri, place).await;
        let locations = answer.unwrap_or_default();
        let (file, (first, last)) = target;
        let here = locations.iter().any(|location| {
            let line = location.range.start.line;
            let same = location.uri.to_file_path().is_ok_and(|path| path == file);
            same && (first..=last).contains(&line)
        });
        match (here, locations.is_empty()) {
            (true, _) => Said::Here,
            (false, false) => Said::Elsewhere,
            (false, true) => Said::Nothing,
        }
    }
}
