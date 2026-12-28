//! What the function whose page is open does ([`vortex_codex::steps`]): its file read, then where
//! each of its calls leads, asked of its server; and what a call that was opened leads to.
//!
//! Only the calls whose name the repository defines are asked about: the others lead out of it, or
//! to a value. What a server doesn't answer is told by its name, and says so.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::{stream, StreamExt};
use vortex_codex::documents::TempDocument;
use vortex_codex::lsp as asks;
use vortex_codex::named::renames;
use vortex_codex::steps::way::{brief, way};
use vortex_codex::steps::{Does, File, Step};
use vortex_core::Rope;
use vortex_lsp::{lsp, Client, OffsetEncoding};

use super::{Attempt, Gather, Job, Message, Plan};

/// How many questions a server has at once.
const AT_ONCE: usize = 8;
/// The most calls of a function asked about.
const ASKED: usize = 300;
/// What a call can lead to, at the most: a name that more functions have says nothing.
pub const SEVERAL: usize = 6;

/// The functions of the repository: the files that define each name.
pub type Defined = HashMap<Box<str>, Vec<PathBuf>>;

/// Where a call leads in the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lead {
    /// Its server says so: the file, and the place of the name in it.
    Here(PathBuf, (u32, u32)),
    /// Only its name says that it leads to something of the repository.
    ByName,
}

/// By the place of the name of a call.
pub type Leads = HashMap<usize, Lead>;

/// What a function does, as far as it is known.
#[derive(Debug, Clone)]
pub struct Told {
    /// `None` when the file can't be read.
    pub file: Option<Arc<File>>,
    pub function: Option<usize>,
    /// `None` while its server is asked.
    pub leads: Option<Arc<Leads>>,
}

/// A function that a call leads to.
#[derive(Debug, Clone)]
pub struct Opened {
    pub file: Arc<File>,
    pub function: usize,
    pub by_name: bool,
    pub leads: Arc<Leads>,
}

/// A function that calls the one of the page: its file, its lines, the lines of its calls.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Site {
    pub path: PathBuf,
    pub lines: (u32, u32),
    pub calls: Vec<u32>,
}

/// A file, and a line and a column in it, as a server counts them.
type Spot = (PathBuf, (u32, u32));

/// The places of the names of the calls in `steps`.
fn calls(file: &File, steps: &[Step], out: &mut Vec<usize>) {
    for step in steps {
        if step.does == Does::Call {
            out.push(step.name_at(file));
        }
        calls(file, &step.inner, out);
        for part in &step.parts {
            calls(file, &part.steps, out);
        }
    }
}

/// A server that is asked about files, open on it until the end.
struct Asker<'a> {
    gather: &'a Gather,
    plan: &'a Plan,
    client: &'a Arc<Client>,
}

impl Asker<'_> {
    fn open(&self, file: &File) -> Option<(lsp::Url, Option<TempDocument>)> {
        let text = Rope::from(file.text.as_str());
        let texts = &self.plan.texts;
        self.gather.document(self.client, &file.path, &text, texts)
    }

    fn encoding(&self) -> OffsetEncoding {
        self.client.offset_encoding()
    }

    /// The places of an answer that are in the repository, and whether there was one at all.
    fn here(&self, found: anyhow::Result<Vec<lsp::Location>>) -> (Vec<Spot>, bool) {
        let found = found.unwrap_or_default();
        let is_told = !found.is_empty();
        let here = found.into_iter().filter_map(|location| {
            let path = location.uri.to_file_path().ok()?;
            let at = location.range.start;
            path.starts_with(&self.gather.root)
                .then_some((path, (at.line, at.character)))
        });
        (here.collect(), is_told)
    }
}

impl Gather {
    pub(super) async fn steps_of(&self, path: &Path, plan: &Plan) -> Option<Arc<File>> {
        let loader = self.loader.clone();
        let read = self.steps.read(path, &plan.texts, move |path, text| {
            File::read(&loader, path, text)
        });
        read.await
    }

    /// Runs a [`Job::Does`].
    pub(super) async fn does(&self, job: &Job, plan: &Plan, attempt: &Attempt<'_>) -> Option<()> {
        let Job::Does {
            file: path,
            generation,
            at,
            name,
            server,
            ..
        } = job
        else {
            return None;
        };
        let send = |told| {
            self.send(Message::Does {
                file: path.clone(),
                generation: *generation,
                at: *at,
                told,
            });
        };
        let file = self.steps_of(path, plan).await;
        // (one that the grammar can't read has its callees, as without a query)
        let function = file.as_ref().and_then(|file| {
            let function = file.function_on(at.0, name);
            function.filter(|&at| !file.functions[at].is_broken)
        });
        let mut told = Told {
            file: file.clone(),
            function,
            leads: None,
        };
        let (Some(file), Some(function)) = (file, function) else {
            told.leads = Some(Arc::default());
            send(told);
            return Some(());
        };
        send(told.clone());
        let client = server.and_then(|server| plan.servers.get(server));
        let leads = self.calls_lead(&file, function, client, plan).await;
        if attempt.postpone() {
            return Some(());
        }
        told.leads = Some(Arc::new(leads));
        send(told);
        Some(())
    }

    /// Where the calls of a function lead.
    async fn calls_lead(
        &self,
        file: &Arc<File>,
        function: usize,
        client: Option<&Arc<Client>>,
        plan: &Plan,
    ) -> Leads {
        let mut places = Vec::new();
        calls(file, &file.functions[function].steps, &mut places);
        places.sort_unstable();
        places.dedup();
        // (a name that the file gave to it is of the one that it has where it is)
        let others: HashMap<&str, &str> = renames(&file.text)
            .map(|(name, other)| (other, name))
            .collect();
        let files_of = |at: usize| {
            let name = file.name_from(at);
            let known = plan.functions.get(name);
            known.or_else(|| plan.functions.get(*others.get(name)?))
        };
        places.retain(|&at| files_of(at).is_some());
        let by_name = |at: usize| {
            let files = files_of(at);
            files.is_some_and(|files| files.len() <= SEVERAL)
        };
        let of_names = |places: &[usize]| {
            let known = places.iter().filter(|&&at| by_name(at));
            known.map(|&at| (at, Lead::ByName)).collect::<Leads>()
        };
        let Some(client) = client else {
            return of_names(&places);
        };
        let asker = Asker {
            gather: self,
            plan,
            client,
        };
        let Some((uri, _open)) = asker.open(file) else {
            return of_names(&places);
        };
        let unasked = places.split_off(places.len().min(ASKED));
        let mut leads = of_names(&unasked);
        let (asker, uri) = (&asker, &uri);
        let mut answers = stream::iter(places)
            .map(|at| async move {
                let place = file.place_in(at, asker.encoding());
                (at, asks::definition(asker.client, uri, place).await)
            })
            .buffer_unordered(AT_ONCE);
        while let Some((at, answer)) = answers.next().await {
            let (here, is_told) = asker.here(answer);
            match here.into_iter().next() {
                Some((path, place)) => {
                    leads.insert(at, Lead::Here(path, place));
                }
                None if !is_told && by_name(at) => {
                    leads.insert(at, Lead::ByName);
                }
                None => {}
            }
        }
        leads
    }

    /// Runs a [`Job::Opens`].
    pub(super) async fn opens(&self, job: &Job, plan: &Plan) -> Option<()> {
        let Job::Opens {
            file: path,
            generation,
            at,
            server,
        } = job
        else {
            return None;
        };
        let send = |to, more| {
            self.send(Message::Opened {
                file: path.clone(),
                generation: *generation,
                at: *at,
                to,
                more,
            });
            Some(())
        };
        let Some(file) = self.steps_of(path, plan).await else {
            return send(Vec::new(), 0);
        };
        let name = file.name_from(*at).to_string();
        let client = server.and_then(|server| plan.servers.get(server));
        let mut found: Vec<(Arc<File>, usize)> = Vec::new();
        let (mut by_name, mut more) = (false, 0);
        let mut told = false;
        if let Some(client) = client {
            let asker = Asker {
                gather: self,
                plan,
                client,
            };
            if let Some((uri, _open)) = asker.open(&file) {
                let place = file.place_in(*at, asker.encoding());
                let answer = asks::definition(client, &uri, place).await;
                let (here, is_told) = asker.here(answer);
                told = is_told;
                found = self.with_bodies(&here, plan).await;
                if found.is_empty() && !here.is_empty() {
                    // (only declared there: what is it, where it has a body)
                    let answer = asks::implementations(client, &uri, place).await;
                    let (here, _) = asker.here(answer);
                    found = self.with_bodies(&here, plan).await;
                }
            }
        }
        if !told {
            by_name = true;
            let others = renames(&file.text).find(|(_, other)| *other == name);
            let name = match others {
                Some((of, _)) if !plan.functions.contains_key(name.as_str()) => of,
                _ => &name,
            };
            for path in plan.functions.get(name).into_iter().flatten() {
                let Some(file) = self.steps_of(path, plan).await else {
                    continue;
                };
                let functions = file.functions.iter().enumerate();
                let same = functions.filter(|(_, function)| function.name == name);
                found.extend(same.map(|(at, _)| (file.clone(), at)));
            }
        }
        if found.len() > SEVERAL {
            more = found.len() - SEVERAL;
            found.truncate(SEVERAL);
        }
        let mut to = Vec::new();
        for (file, function) in found {
            let leads = self.calls_lead(&file, function, client, plan).await;
            to.push(Opened {
                file,
                function,
                by_name,
                leads: Arc::new(leads),
            });
        }
        send(to, more)
    }

    /// The functions at `places` that have a body.
    async fn with_bodies(
        &self,
        places: &[(PathBuf, (u32, u32))],
        plan: &Plan,
    ) -> Vec<(Arc<File>, usize)> {
        let mut found: Vec<(Arc<File>, usize)> = Vec::new();
        for (path, (line, _)) in places {
            let Some(file) = self.steps_of(path, plan).await else {
                continue;
            };
            let functions = file.functions.iter();
            let on = functions
                .enumerate()
                .filter(|(_, it)| file.line(it.name_at) == *line as usize);
            if let Some(at) = on.map(|(at, _)| at).next() {
                let is_new = |(known, one): &(Arc<File>, usize)| known.path != *path || *one != at;
                if found.iter().all(is_new) {
                    found.push((file, at));
                }
            }
        }
        found
    }

    /// Runs a [`Job::Ways`].
    pub(super) async fn ways(&self, job: &Job, plan: &Plan) -> Option<()> {
        let Job::Ways {
            file,
            at,
            name,
            sites,
            ..
        } = job
        else {
            return None;
        };
        let mut ways = Vec::new();
        for site in sites {
            let read = self.steps_of(&site.path, plan).await;
            ways.push(read.map_or(String::new(), |file| way_to(&file, site, name)));
        }
        self.send(Message::Ways {
            file: file.clone(),
            at: *at,
            sites: sites.clone(),
            ways,
        });
        Some(())
    }
}

/// When the function at `site` calls `name`, in a few words.
fn way_to(file: &File, site: &Site, name: &str) -> String {
    let functions = file.functions.iter();
    let (first, last) = (site.lines.0 as usize, site.lines.1 as usize);
    let within = functions.filter(|it| {
        let line = file.line(it.name_at);
        (first..=last).contains(&line)
    });
    // (the outermost: what is in it is on the way)
    let Some(function) = within.max_by_key(|it| it.span.len()) else {
        return String::new();
    };
    let mut places = Vec::new();
    calls(file, &function.steps, &mut places);
    let mut ways = Vec::new();
    let mut seen = HashSet::new();
    for &line in &site.calls {
        let mut on = places.iter().filter(|&&at| file.line(at) == line as usize);
        let Some(&at) = on.find(|&&at| file.name_from(at) == name) else {
            continue;
        };
        let way = brief(&way(file, &function.steps, at));
        if seen.insert(way.clone()) {
            ways.push(way);
        }
    }
    of_all(&ways)
}

/// The different ways of the calls in one function, as one. How many there are comes first: the
/// row can be cut after it.
fn of_all(ways: &[String]) -> String {
    match ways {
        [one] => one.clone(),
        // (one that depends on nothing is enough)
        [first, ..] if ways.iter().all(|way| !way.is_empty()) => {
            format!("{} ways: {first}; …", ways.len())
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::of_all;

    #[test]
    fn several_ways_say_first_how_many_they_are() {
        let of = |ways: &[&str]| {
            let ways: Vec<String> = ways.iter().map(|way| way.to_string()).collect();
            of_all(&ways)
        };
        assert_eq!(of(&[]), "");
        assert_eq!(of(&["if a"]), "if a");
        assert_eq!(of(&["if a", "unless a"]), "2 ways: if a; …");
        assert_eq!(of(&["if a", ""]), "");
    }
}
