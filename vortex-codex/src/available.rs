//! What a package offers from outside, asked level by level: what the Index's **Available** lists.
//!
//! Nothing here knows a language or a server. What a server can do decides how a level is asked:
//!
//! - **A package or a module** is completed (`textDocument/completion`) at a place where the
//!   repository names something in it already (`written`): the server answers with what can be
//!   named from there, re-exports included and private things left out. Nothing is written to
//!   ask. Where the repository names nothing in a module, its path is a query for
//!   `workspace/symbol`, for the servers that answer one; else the symbols of its file, the public
//!   ones.
//! - **A type**: the symbols of the file that defines it, its members among them.
//! - **What an entry says**: what the completion says of it, resolved; else a hover where it is
//!   defined (`said`).
//! - **Where an entry is defined**: the same path query, followed to the definition from a
//!   re-export; else the definitions that tree-sitter finds in the package's folder.
//!
//! An answer is sent as it is found: the names first, then what they say and where they are.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use vortex_codex_layout::SymbolKind;
use vortex_core::syntax::Loader;
use vortex_core::{Rope, RopeSlice};
use vortex_lsp::util::{lsp_pos_to_pos, pos_to_lsp_pos};
use vortex_lsp::{lsp, Client, HiddenDocuments};

use crate::documents::{self, TempDocument};
use crate::lsp::{self as asks, supports, Ask};
use crate::model::{Holder, NodeId, Offer, Offering, Offers, Place, Spot, Symbol};
use crate::syntax::Sites;

mod said;
mod written;

use written::Written;

/// The most places of the repository tried to complete a package at.
const TRIES: usize = 24;
/// The most files of a package read for its definitions.
const FILES: usize = 400;
/// The most entries of a level hovered one by one.
const HOVERS: usize = 200;
/// An answer is sent again after so many entries said more.
const BATCH: usize = 32;
/// An answer of so many symbols may have been cut: servers send only so many.
const CUT: usize = 100;
/// How many more times a level is completed, where a name that the answer lacks is written.
const AGAIN: usize = 3;
/// How long a server may take to parse a file opened for a request, before it is asked again.
const PARSE: Duration = Duration::from_secs(2);

/// Asks what a level of a package offers.
pub struct Asking<S> {
    pub client: Arc<Client>,
    pub hidden: HiddenDocuments,
    pub loader: Arc<Loader>,
    /// The texts of the buffers open in the editor, by path.
    pub texts: HashMap<PathBuf, Rope>,
    pub holder: Holder,
    /// Takes each answer: the whole level so far.
    pub send: S,
}

/// A way in: a name the repository gives the package, or a part of it that is imported on its
/// own.
struct Unit {
    name: String,
    spot: Spot,
    /// The names the repository uses in it.
    used: Vec<String>,
    part: Option<NodeId>,
    /// The folder of the package it was found in.
    folder: PathBuf,
}

/// A name of the repository's code to complete at, before a server confirms it leads into the
/// package.
struct Try {
    unit: String,
    /// Where the level completes, and the name whose definition must be in the package.
    at: usize,
    check: usize,
    separator: Option<String>,
}

impl<S: Fn(Offers)> Asking<S> {
    /// Asks, and sends what comes of it: the last answer isn't loading any more.
    pub async fn run(self) {
        let mut asked = self.ask().await;
        let server = self.client.settling();
        if server.is_loading_more() {
            // it answered with what it had of the project; the file stays open, for it to keep it
            let site = self.holder.sites.first();
            let path = site.map(|(site, _)| site.path.clone()).unwrap_or_default();
            let _open = self.open(&path).await;
            server.loaded_more().await;
            asked = self.ask().await;
        }
        let (offers, state) = match asked {
            Ok(offers) => (offers, Offering::Ready),
            Err(error) => (Vec::new(), Offering::Failed(error.to_string())),
        };
        self.send(offers, state);
    }

    async fn ask(&self) -> anyhow::Result<Vec<Offer>> {
        match &self.holder.offer {
            None => self.package().await,
            Some(offer) if offer.what.has_members() => self.members(offer).await,
            Some(offer) => {
                let unit = offer.path.clone();
                self.module(&unit, offer.spot.clone(), offer.place.clone(), Vec::new())
                    .await
            }
        }
    }

    fn send(&self, offers: Vec<Offer>, state: Offering) {
        (self.send)(Offers {
            holder: self.holder.id,
            offers,
            state,
        });
    }

    async fn text(&self, path: &Path) -> Option<Rope> {
        if let Some(text) = self.texts.get(path) {
            return Some(text.clone());
        }
        let text = tokio::fs::read_to_string(path).await.ok()?;
        Some(Rope::from(text.as_str()))
    }

    async fn open(&self, path: &Path) -> anyhow::Result<(lsp::Url, Option<TempDocument>)> {
        let open = self.texts.contains_key(path);
        documents::open_file(&self.client, &self.hidden, &self.loader, path, open, "").await
    }

    fn at(&self, text: &Rope, char: usize) -> (u32, u32) {
        let at = pos_to_lsp_pos(text, char, self.client.offset_encoding());
        (at.line, at.character)
    }

    fn char(&self, text: &Rope, at: (u32, u32)) -> Option<usize> {
        let at = lsp::Position::new(at.0, at.1);
        lsp_pos_to_pos(text, at, self.client.offset_encoding())
    }

    /// Where what is at `at` is defined, if that is in the package.
    async fn defined(&self, uri: &lsp::Url, at: (u32, u32)) -> Option<Place> {
        let found = asks::definition(&self.client, uri, at).await.ok()?;
        found.iter().find_map(|location| self.inside(location))
    }

    /// The place of `location`, if it is in the package's folder.
    fn inside(&self, location: &lsp::Location) -> Option<Place> {
        let path = location.uri.to_file_path().ok()?;
        path.starts_with(&self.holder.folder).then_some(Place {
            path,
            at: (location.range.start.line, location.range.start.character),
        })
    }

    /// The paths of the package's names as the repository writes them where it imports them, with
    /// the part each leads to.
    async fn imported(&self) -> Vec<(Vec<String>, NodeId)> {
        let mut texts: HashMap<PathBuf, Option<Rope>> = HashMap::new();
        let mut out = Vec::new();
        for (site, part) in &self.holder.sites {
            if !texts.contains_key(&site.path) {
                texts.insert(site.path.clone(), self.text(&site.path).await);
            }
            let Some(text) = &texts[&site.path] else {
                continue;
            };
            let Some(at) = self.char(text, site.at) else {
                continue;
            };
            if !written::is_quoted(text.slice(..), at) {
                let path = written::written(text.slice(..), at);
                out.push((
                    path.names.into_iter().map(|(name, _)| name).collect(),
                    *part,
                ));
            }
        }
        out
    }

    /// The names that complete at the site of a part, most likely first.
    fn tries(&self, text: &Rope, at: usize) -> Vec<Try> {
        let slice = text.slice(..);
        let inside = |unit: &str, path: Written| Try {
            unit: unit.to_string(),
            at: path.names[1].1,
            check: path.names[1].1,
            separator: path.separator,
        };
        if !written::is_quoted(slice, at) {
            let Written { names, separator } = written::written(slice, at);
            let Some((unit, start)) = names.first().cloned() else {
                return Vec::new();
            };
            // `tokio::sync::Mutex`: right after `tokio::`
            if let Some((_, second)) = names.get(1) {
                return vec![Try {
                    unit,
                    at: *second,
                    check: start,
                    separator,
                }];
            }
            // the package alone: where its name leads to another
            let paths = written::paths_from(slice, &unit).into_iter().take(3);
            return paths.map(|path| inside(&unit, path)).collect();
        }
        // a package named by a string: the names imported from it, or what they lead to
        let unit = asks::part_name(&quoted(slice, at));
        let (braced, beside) = written::beside(slice, at);
        let mut tries: Vec<Try> = braced
            .first()
            .map(|(_, at)| Try {
                unit: unit.clone(),
                at: *at,
                check: *at,
                separator: None,
            })
            .into_iter()
            .collect();
        let names = std::iter::once(unit.clone()).chain(beside.into_iter().map(|(name, _)| name));
        for name in names {
            let paths = written::paths_from(slice, &name).into_iter().take(2);
            tries.extend(paths.map(|path| inside(&unit, path)));
        }
        tries
    }

    /// The names under which the repository reaches the package, each with a place to complete
    /// it at.
    async fn units(&self) -> Vec<Unit> {
        let mut units: Vec<Unit> = Vec::new();
        let mut tried = 0;
        for (site, part) in &self.holder.sites {
            let Some(text) = self.text(&site.path).await else {
                continue;
            };
            let Some(at) = self.char(&text, site.at) else {
                continue;
            };
            let quoted = written::is_quoted(text.slice(..), at);
            for attempt in self.tries(&text, at) {
                if tried >= TRIES || units.iter().any(|unit| unit.name == attempt.unit) {
                    break;
                }
                tried += 1;
                let Ok((uri, _document)) = self.open(&site.path).await else {
                    break;
                };
                let Some(found) = self.defined(&uri, self.at(&text, attempt.check)).await else {
                    continue;
                };
                let used = if quoted {
                    let (braced, _) = written::beside(text.slice(..), at);
                    braced.into_iter().map(|(name, _)| name).collect()
                } else {
                    Vec::new()
                };
                units.push(Unit {
                    name: attempt.unit,
                    spot: Spot {
                        place: Place {
                            path: site.path.clone(),
                            at: self.at(&text, attempt.at),
                        },
                        separator: attempt.separator,
                    },
                    used,
                    part: quoted.then_some(*part),
                    folder: found.path.parent().unwrap_or(&found.path).to_path_buf(),
                });
                // a name that leads into the package leads to all of it
                if !quoted {
                    return units;
                }
                break;
            }
        }
        units
    }

    /// What the package offers: what is under the name the repository gives it; when it imports
    /// several of its modules on their own, those.
    async fn package(&self) -> anyhow::Result<Vec<Offer>> {
        let mut units = self.units().await;
        let folder = self.holder.folder.file_name().unwrap_or_default();
        let folder = folder.to_string_lossy().into_owned();
        let whole = |unit: &Unit| unit.part.is_none() || folder.starts_with(&unit.name);
        if units.is_empty() {
            anyhow::bail!("no place in the repository\nto ask at");
        }
        if units.len() > 1 || !whole(&units[0]) {
            units.sort_by(|a, b| a.name.cmp(&b.name));
            let offers = units.into_iter().map(|unit| Offer {
                path: vec![unit.name.clone()],
                name: unit.name,
                what: SymbolKind::Module,
                spot: Some(unit.spot),
                used: true,
                place: Some(Place {
                    path: unit.folder,
                    at: (0, 0),
                }),
                part: unit.part,
                ..Offer::default()
            });
            return Ok(offers.collect());
        }
        let unit = units.remove(0);
        let place = Some(Place {
            path: unit.folder,
            at: (0, 0),
        });
        self.module(&[unit.name], Some(unit.spot), place, unit.used)
            .await
    }

    /// What the module at `path` holds.
    async fn module(
        &self,
        path: &[String],
        spot: Option<Spot>,
        place: Option<Place>,
        used: Vec<String>,
    ) -> anyhow::Result<Vec<Offer>> {
        let (name, client) = (self.client.name(), &self.client);
        let separator = match spot.as_ref().and_then(|spot| spot.separator.clone()) {
            Some(separator) => Some(separator),
            None => self.separator(&path[0]).await,
        };
        let mut items: Vec<lsp::CompletionItem> = Vec::new();
        let mut offers: Vec<Offer> = Vec::new();
        let completes = supports(client, Ask::Completion);
        if let (true, Some(spot)) = (completes, &spot) {
            let (uri, _document) = self.open(&spot.place.path).await?;
            let mut found = asks::completion(client, &uri, spot.place.at).await?;
            if found.is_empty() {
                // the file may have been opened just now
                documents::parsed(&self.hidden, &uri, PARSE).await;
                found = asks::completion(client, &uri, spot.place.at).await?;
            }
            let text = self.text(&spot.place.path).await.unwrap_or_default();
            // the names it was asked at again, whether they helped or not
            let mut asked: Vec<String> = Vec::new();
            loop {
                for item in std::mem::take(&mut found) {
                    let Some((name, what)) = said::named(&item) else {
                        continue;
                    };
                    if offers
                        .iter()
                        .any(|old| old.name == name && old.what == what)
                    {
                        continue;
                    }
                    let (signature, doc) = said::of_item(&item);
                    let signature = signature.filter(|said| !only_names(said, &name, what));
                    offers.push(Offer {
                        name,
                        what,
                        signature,
                        doc,
                        ..Offer::default()
                    });
                    items.push(item);
                }
                // a server may complete only what fits the place (types, where one is written):
                // it is asked again at a name of the package that it left out
                let known = |name: &str| {
                    asked.iter().any(|asked| asked == name)
                        || offers.iter().any(|offer| offer.name == name)
                };
                if offers.is_empty() || asked.len() == AGAIN {
                    break;
                }
                let Some((name, at)) = left_out(&text, path, known) else {
                    break;
                };
                asked.push(name);
                let at = self.at(&text, at);
                if self.defined(&uri, at).await.is_none() {
                    continue;
                }
                found = asks::completion(client, &uri, at).await.unwrap_or_default();
            }
        }
        let mut places = None;
        if offers.is_empty() {
            let found = self.query(path, separator.as_deref()).await;
            offers = self.public(&found).await;
            if found.len() >= CUT {
                for offer in self.symbols_of(place.as_ref()).await {
                    if !offers.iter().any(|old| old.name == offer.name) {
                        offers.push(offer);
                    }
                }
            }
            places = Some(found);
        }
        if offers.is_empty() {
            offers = self.symbols_of(place.as_ref()).await;
        }
        if offers.is_empty() && !completes {
            anyhow::bail!("{name} doesn't answer completions");
        }
        self.mark(path, separator.as_deref(), &mut offers, used)
            .await;
        order(&mut offers, &mut items);
        self.send(offers.clone(), Offering::Loading);

        // what the completions say, resolved
        let resolves = client.capabilities().completion_provider.as_ref();
        if resolves.and_then(|options| options.resolve_provider) == Some(true) {
            for (at, item) in items.into_iter().enumerate() {
                let offer = &mut offers[at];
                if offer.doc.is_some() && offer.signature.is_some() {
                    continue;
                }
                let Ok(item) = client.resolve_completion_item(&item).await else {
                    break;
                };
                let (signature, doc) = said::of_item(&item);
                let signature = signature.filter(|said| !only_names(said, &offer.name, offer.what));
                offer.signature = offer.signature.take().or(signature);
                offer.doc = offer.doc.take().or(doc);
                if (at + 1) % BATCH == 0 {
                    self.send(offers.clone(), Offering::Loading);
                }
            }
        }
        self.add_imported(path, &mut offers).await;
        // where they are
        if offers.iter().any(|offer| offer.place.is_none()) {
            let found = match places {
                Some(found) => found,
                None => self.query(path, separator.as_deref()).await,
            };
            for offer in &mut offers {
                let known = found.iter().filter(|(name, _, _)| *name == offer.name);
                let same = |what: SymbolKind| {
                    what == offer.what || what.has_members() && offer.what.has_members()
                };
                let place = known.clone().find(|(_, what, _)| same(*what));
                let place = place.or_else(|| known.clone().next());
                offer.place = offer
                    .place
                    .take()
                    .or(place.map(|(_, _, place)| place.clone()));
            }
            if offers.iter().any(|offer| offer.place.is_none()) {
                self.scan(place.as_ref(), &mut offers).await;
            }
        }
        self.say(&mut offers).await;
        Ok(offers)
    }

    /// What the repository writes between two names of a path from `unit`.
    async fn separator(&self, unit: &str) -> Option<String> {
        for file in self.holder.importers.iter().take(FILES) {
            let Some(text) = self.text(file).await else {
                continue;
            };
            let mut paths = written::paths_from(text.slice(..), unit).into_iter();
            if let Some(separator) = paths.find_map(|path| path.separator) {
                return Some(separator);
            }
        }
        None
    }

    /// The symbols of the package whose path starts with `path`, for a server that answers such a
    /// query, each with its place.
    async fn query(
        &self,
        path: &[String],
        separator: Option<&str>,
    ) -> Vec<(String, SymbolKind, Place)> {
        let (Some(separator), true) = (separator, supports(&self.client, Ask::WorkspaceSymbols))
        else {
            return Vec::new();
        };
        let query = format!("{}{separator}", path.join(separator));
        let found = asks::workspace_symbols(&self.client, &query).await;
        let module = path.last().map(String::as_str);
        found
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, what, container, location)| {
                // some name the whole path; else what is in a type is not in the module, and a
                // name with more to it is another name of something (`cp (alias for copy)`)
                let name = match name.rsplit_once(separator) {
                    Some((before, name)) if before == path.join(separator) => name.to_string(),
                    Some(_) => return None,
                    None if container.is_some() && container.as_deref() != module => return None,
                    None => name,
                };
                if !name.chars().all(written::is_word) {
                    return None;
                }
                Some((name, what, self.inside(&location)?))
            })
            .collect()
    }

    /// The names a query found that are public, as far as the tags queries say.
    async fn public(&self, found: &[(String, SymbolKind, Place)]) -> Vec<Offer> {
        let mut files: HashMap<&Path, Vec<Symbol>> = HashMap::new();
        let mut offers: Vec<Offer> = Vec::new();
        for (name, what, place) in found {
            if !files.contains_key(place.path.as_path()) {
                let symbols = self.definitions(&place.path).await;
                files.insert(&place.path, symbols);
            }
            let defined = at_name(&files[place.path.as_path()], place.at);
            let private = defined.is_some_and(|symbol| symbol.public == Some(false));
            let known = |old: &Offer| old.name == *name && old.what == *what;
            if private || offers.iter().any(known) {
                continue;
            }
            offers.push(Offer {
                name: name.clone(),
                // tree-sitter may know better what a definition is
                what: match defined.map(|symbol| symbol.what) {
                    Some(what) if what != SymbolKind::Unknown => what,
                    _ => *what,
                },
                place: Some(place.clone()),
                ..Offer::default()
            });
        }
        offers
    }

    /// The definitions that the tags query finds in the file at `path`, with their visibility.
    async fn definitions(&self, path: &Path) -> Vec<Symbol> {
        let Some(text) = self.text(path).await else {
            return Vec::new();
        };
        let encoding = self.client.offset_encoding();
        let sites = crate::syntax::sites(&self.loader, path, &text, encoding);
        sites.map(outside).unwrap_or_default()
    }

    /// The symbols of the file at `path` as the server gives them, else as the tags query does,
    /// with their visibility.
    async fn symbols(&self, path: &Path) -> Vec<Symbol> {
        let Some(text) = self.text(path).await else {
            return Vec::new();
        };
        let encoding = self.client.offset_encoding();
        let sites = crate::syntax::sites(&self.loader, path, &text, encoding).unwrap_or_default();
        if supports(&self.client, Ask::DocumentSymbols) {
            if let Ok((uri, _document)) = self.open(path).await {
                let answer = asks::document_symbols(&self.client, &uri).await;
                if let Some(mut symbols) = answer.ok().filter(|symbols| !symbols.is_empty()) {
                    if let Some(public) = &public_outside(&sites) {
                        crate::syntax::mark_public(&mut symbols, public);
                    }
                    return symbols;
                }
            }
        }
        outside(sites)
    }

    /// The public symbols of the module defined at `place`: a file, or a part of one.
    async fn symbols_of(&self, place: Option<&Place>) -> Vec<Offer> {
        let Some(place) = place.filter(|place| place.path.is_file()) else {
            return Vec::new();
        };
        let mut place = place.clone();
        // a module declared elsewhere: its own file
        if place.at != (0, 0) {
            if let Ok((uri, _document)) = self.open(&place.path).await {
                place = self.defined(&uri, place.at).await.unwrap_or(place);
            }
        }
        let symbols = self.symbols(&place.path).await;
        let symbols = match at_name(&symbols, place.at) {
            Some(module) if place.at != (0, 0) => module.children.clone(),
            _ => symbols,
        };
        offers_of(&symbols, &place.path, false)
    }

    /// The members of the type `offer`: those of its definition, and those that its file gives it
    /// apart (`impl Type`, a method with a receiver).
    async fn members(&self, offer: &Offer) -> anyhow::Result<Vec<Offer>> {
        let place = match (&offer.place, offer.part) {
            (Some(place), _) => place.clone(),
            _ => anyhow::bail!("its place in the package\nisn't known"),
        };
        let symbols = self.symbols(&place.path).await;
        let every = matches!(offer.what, SymbolKind::Enum | SymbolKind::Interface);
        let mut offers = offers_of(&members_of(&symbols, &offer.name), &place.path, every);
        self.send(offers.clone(), Offering::Loading);
        self.say(&mut offers).await;
        Ok(offers)
    }

    /// Marks what the repository uses under `path`: the parts it imports are offered as
    /// themselves.
    async fn mark(
        &self,
        path: &[String],
        separator: Option<&str>,
        offers: &mut [Offer],
        used: Vec<String>,
    ) {
        let mut uses: Vec<Vec<String>> = used
            .into_iter()
            .map(|name| [path, &[name]].concat())
            .collect();
        // the package as the imports that name it by a string do
        let mut packages: Vec<String> = Vec::new();
        for (site, _) in self.holder.sites.iter().filter(|_| path.len() == 1) {
            let Some(text) = self.text(&site.path).await else {
                continue;
            };
            let at = self.char(&text, site.at);
            if let Some(at) = at.filter(|&at| written::is_quoted(text.slice(..), at)) {
                let package = quoted(text.slice(..), at);
                if asks::part_name(&package) == path[0] && !packages.contains(&package) {
                    packages.push(package);
                }
            }
        }
        for file in self.holder.importers.iter().take(FILES) {
            let Some(text) = self.text(file).await else {
                continue;
            };
            for package in &packages {
                let names = written::imported_from(text.slice(..), package);
                uses.extend(names.into_iter().map(|name| [path, &[name]].concat()));
            }
            for unit in written::paths_from(text.slice(..), &path[0]) {
                uses.push(unit.names.into_iter().map(|(name, _)| name).collect());
            }
        }
        let imported = self.imported().await;
        uses.extend(imported.iter().map(|(names, _)| names.clone()));
        let next = |names: &[String]| {
            names
                .starts_with(path)
                .then(|| names.get(path.len()).cloned())
                .flatten()
        };
        for offer in offers.iter_mut() {
            offer.path = [path, std::slice::from_ref(&offer.name)].concat();
            offer.used = uses
                .iter()
                .any(|names| next(names).as_ref() == Some(&offer.name));
            let part = imported.iter().find(|(names, _)| *names == offer.path);
            offer.part = part.map(|(_, part)| *part);
        }
        // one part is one entry, though a module and a macro share a name
        let mut seen: Vec<NodeId> = Vec::new();
        for offer in offers.iter_mut() {
            match offer.part {
                Some(part) if seen.contains(&part) => offer.part = None,
                Some(part) => seen.push(part),
                None => {}
            }
        }
        // the modules the repository names something in complete there
        for (site, _) in &self.holder.sites {
            let Some(text) = self.text(&site.path).await else {
                continue;
            };
            let Some(at) = self.char(&text, site.at) else {
                continue;
            };
            let names = written::written(text.slice(..), at).names;
            let Some((_, start)) = names.get(path.len() + 1) else {
                continue;
            };
            let written: Vec<&String> = names.iter().map(|(name, _)| name).collect();
            let module = offers.iter_mut().find(|offer| {
                offer.what == SymbolKind::Module
                    && offer.spot.is_none()
                    && offer.path.iter().eq(written[..=path.len()].iter().copied())
            });
            if let Some(module) = module {
                module.spot = Some(Spot {
                    place: Place {
                        path: site.path.clone(),
                        at: self.at(&text, *start),
                    },
                    separator: separator.map(str::to_string),
                });
            }
        }
    }

    /// Adds what the repository imports from the package at `path`, named by a string, and the server
    /// left out: one completes in the braces of an import only what they don't name yet.
    async fn add_imported(&self, path: &[String], offers: &mut Vec<Offer>) {
        let before = offers.len();
        for (site, _) in self.holder.sites.iter().filter(|_| path.len() == 1) {
            let Some(text) = self.text(&site.path).await else {
                continue;
            };
            let at = self.char(&text, site.at);
            let Some(at) = at.filter(|&at| written::is_quoted(text.slice(..), at)) else {
                continue;
            };
            if asks::part_name(&quoted(text.slice(..), at)) != path[0] {
                continue;
            }
            let (mut braced, _) = written::beside(text.slice(..), at);
            braced.retain(|(name, _)| offers.iter().all(|offer| offer.name != *name));
            if braced.is_empty() {
                continue;
            }
            let Ok((uri, _document)) = self.open(&site.path).await else {
                continue;
            };
            for (name, at) in braced {
                let Some(place) = self.defined(&uri, self.at(&text, at)).await else {
                    continue;
                };
                let symbols = self.symbols(&place.path).await;
                // the name that the import gives it (`Job as Task`) isn't the package's
                let symbol = at_name(&symbols, place.at).filter(|symbol| symbol.name == name);
                let Some(symbol) = symbol else {
                    continue;
                };
                offers.push(Offer {
                    path: [path, std::slice::from_ref(&name)].concat(),
                    name,
                    what: symbol.what,
                    place: Some(place),
                    used: true,
                    ..Offer::default()
                });
            }
        }
        if offers.len() > before {
            order(offers, &mut Vec::new());
        }
    }

    /// Finds the places still missing in the package's files, by what the tags queries define:
    /// beside `place` first, then in the package's whole folder.
    async fn scan(&self, place: Option<&Place>, offers: &mut [Offer]) {
        let near = place.map(|place| match place.path.is_dir() {
            true => place.path.clone(),
            false => place.path.parent().unwrap_or(&place.path).to_path_buf(),
        });
        let language = self.holder.sites.first().and_then(|(site, _)| {
            let language = self.loader.language_for_filename(&site.path)?;
            Some((language, site.path.extension()?.to_owned()))
        });
        let Some((_, extension)) = language else {
            return;
        };
        let folder = self.holder.folder.clone();
        let files = tokio::task::spawn_blocking(move || {
            let mut files: Vec<PathBuf> = Vec::new();
            for (dir, depth) in [(near.as_ref(), Some(1)), (Some(&folder), Some(6))] {
                let Some(dir) = dir else {
                    continue;
                };
                let walk = ignore::WalkBuilder::new(dir)
                    .standard_filters(false)
                    .max_depth(depth)
                    .sort_by_file_path(|a, b| a.cmp(b))
                    .build();
                let found = walk
                    .flatten()
                    .map(|entry| entry.into_path())
                    .filter(|path| path.extension() == Some(&extension));
                for path in found {
                    if files.len() >= FILES {
                        break;
                    }
                    if !files.contains(&path) {
                        files.push(path);
                    }
                }
            }
            files
        });
        for path in files.await.unwrap_or_default() {
            if offers.iter().all(|offer| offer.place.is_some()) {
                return;
            }
            let symbols = self.definitions(&path).await;
            for offer in offers.iter_mut().filter(|offer| offer.place.is_none()) {
                let mut named = symbols.iter().filter(|symbol| symbol.name == offer.name);
                if let Some(symbol) = named.find(|symbol| symbol.public != Some(false)) {
                    offer.place = Some(Place {
                        path: path.clone(),
                        at: symbol.name_at,
                    });
                }
            }
            // the runtime's other tasks, between two files
            tokio::task::yield_now().await;
        }
    }

    /// Follows the places of `offers` to their definitions (a re-export leads elsewhere), and
    /// hovers there for what is still unsaid.
    async fn say(&self, offers: &mut [Offer]) {
        let client = &self.client;
        let hovers = supports(client, Ask::Hover);
        let defines = supports(client, Ask::Definition);
        let mut files: HashMap<PathBuf, Vec<Symbol>> = HashMap::new();
        let mut documents: HashMap<PathBuf, Option<(lsp::Url, Option<TempDocument>)>> =
            HashMap::new();
        for at in 0..offers.len() {
            if (at + 1) % BATCH == 0 {
                self.send(offers.to_vec(), Offering::Loading);
            }
            let offer = &mut offers[at];
            let Some(place) = offer.place.clone().filter(|place| place.path.is_file()) else {
                continue;
            };
            if !files.contains_key(&place.path) {
                let symbols = self.definitions(&place.path).await;
                files.insert(place.path.clone(), symbols);
            }
            let defined = at_name(&files[&place.path], place.at).is_some();
            let unsaid = offer.signature.is_none() || offer.doc.is_none();
            let hover = hovers && unsaid && at < HOVERS;
            if !hover && (defined || !defines) {
                continue;
            }
            if !documents.contains_key(&place.path) {
                let document = self.open(&place.path).await.ok();
                documents.insert(place.path.clone(), document);
            }
            let Some((uri, _)) = &documents[&place.path] else {
                continue;
            };
            if hover {
                if let Ok(Some(hover)) = asks::hover(client, uri, place.at).await {
                    let (signature, doc) = said::of_hover(&hover);
                    // of a module it is only its name again
                    let signature = signature.filter(|_| offer.what != SymbolKind::Module);
                    offer.signature = offer.signature.take().or(signature);
                    offer.doc = offer.doc.take().or(doc);
                }
            }
            if !defined && defines {
                if let Some(place) = self.defined(uri, place.at).await {
                    offer.place = Some(place);
                }
            }
        }
    }
}

/// The positions of the names that are public outside the package, when the query knows.
fn public_outside(sites: &Sites) -> Option<HashSet<(u32, u32)>> {
    let public = sites.public.as_ref()?;
    Some(public.difference(&sites.internal).copied().collect())
}

/// The definitions of `sites`, public if they are outside the package.
fn outside(sites: Sites) -> Vec<Symbol> {
    let public = public_outside(&sites);
    let mut definitions = sites.definitions;
    if let Some(public) = &public {
        crate::syntax::mark_public(&mut definitions, public);
    }
    definitions
}

/// Whether a server says no more of the type `name` than its name (`Mutex<T>`).
fn only_names(said: &str, name: &str, what: SymbolKind) -> bool {
    let rest = said.strip_prefix(name);
    what.has_members() && rest.is_some_and(|rest| !rest.starts_with(written::is_word))
}

/// The first name of the module at `path` that `text` writes and isn't `known`, and where.
fn left_out(text: &Rope, path: &[String], known: impl Fn(&str) -> bool) -> Option<(String, usize)> {
    let written = written::paths_from(text.slice(..), path.first()?);
    written.into_iter().find_map(|written| {
        let mut names = written.names.into_iter();
        let within = path
            .iter()
            .all(|part| names.next().is_some_and(|(name, _)| name == *part));
        names.next().filter(|(name, _)| within && !known(name))
    })
}

/// Modules, then types, then the rest, each by name; `items`, one for each if any, the same.
fn order(offers: &mut Vec<Offer>, items: &mut Vec<lsp::CompletionItem>) {
    let key = |offer: &Offer| {
        let rank = match offer.what {
            SymbolKind::Module => 0,
            what if what.has_members() => 1,
            _ => 2,
        };
        (rank, offer.name.to_lowercase(), offer.name.clone())
    };
    let mut at: Vec<usize> = (0..offers.len()).collect();
    at.sort_by_cached_key(|&at| key(&offers[at]));
    if items.len() == offers.len() {
        *items = at.iter().map(|&at| items[at].clone()).collect();
    }
    *offers = at.iter().map(|&at| offers[at].clone()).collect();
}

/// What the string that starts at `at` says.
fn quoted(text: RopeSlice, at: usize) -> String {
    let end = text
        .chars_at(at)
        .position(|c| matches!(c, '"' | '\'' | '`'));
    text.slice(at..at + end.unwrap_or(0)).to_string()
}

/// Whether `text` names `name`, as a whole word.
fn names(text: &str, name: &str) -> bool {
    let mut words = text.split(|c: char| !written::is_word(c));
    words.any(|word| word == name)
}

/// The members of the type `name` among the symbols of its file: its own, those of what is named
/// after it (`impl Type`, `impl Trait for Type`: the last name), and what is written with it as
/// its receiver (`(*Type).method`), under its own name.
fn members_of(symbols: &[Symbol], name: &str) -> Vec<Symbol> {
    let mut members: Vec<Symbol> = Vec::new();
    for symbol in symbols {
        // what the name says without its parameters: `impl Future for Join<T>`
        let mut depth = 0;
        let plain: String = symbol
            .name
            .chars()
            .filter(|&c| {
                depth += i32::from(c == '<');
                let outside = depth == 0;
                depth -= i32::from(c == '>' && depth > 0);
                outside
            })
            .collect();
        let last = plain
            .split(|c: char| !written::is_word(c))
            .rfind(|word| !word.is_empty());
        if symbol.name == name || (symbol.container && last == Some(name)) {
            members.extend(symbol.children.iter().cloned());
        } else if let (Some((receiver, member)), true) =
            (symbol.name.rsplit_once('.'), symbol.callable)
        {
            if names(receiver, name) {
                members.push(Symbol {
                    name: member.to_string(),
                    ..symbol.clone()
                });
            }
        } else if symbol.container {
            members.extend(members_of(&symbol.children, name));
        }
    }
    members
}

/// The public ones of `symbols`, of the file at `path`, once each; all of them for `every`, or
/// when the language's query knows none as public.
fn offers_of(symbols: &[Symbol], path: &Path, every: bool) -> Vec<Offer> {
    let every = every || symbols.iter().all(|symbol| symbol.public != Some(true));
    let mut offers: Vec<Offer> = Vec::new();
    for symbol in symbols {
        let known = |old: &Offer| old.name == symbol.name && old.what == symbol.what;
        if (!every && symbol.public == Some(false)) || offers.iter().any(known) {
            continue;
        }
        offers.push(Offer {
            name: symbol.name.clone(),
            what: symbol.what,
            signature: symbol.detail.clone(),
            place: Some(Place {
                path: path.to_path_buf(),
                at: symbol.name_at,
            }),
            ..Offer::default()
        });
    }
    offers
}

/// The symbol whose name is at `at`.
fn at_name(symbols: &[Symbol], at: (u32, u32)) -> Option<&Symbol> {
    symbols
        .iter()
        .find_map(|symbol| match symbol.name_at == at {
            true => Some(symbol),
            false => at_name(&symbol.children, at),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Span;

    fn symbol(name: &str, what: SymbolKind, public: bool, children: Vec<Symbol>) -> Symbol {
        Symbol {
            name: name.to_string(),
            what,
            container: !children.is_empty(),
            callable: matches!(what, SymbolKind::Method | SymbolKind::Function),
            span: Span::default(),
            name_at: (0, 0),
            detail: None,
            public: Some(public),
            interface: false,
            children,
        }
    }

    #[test]
    fn a_types_members_are_its_own_and_those_its_file_gives_it_apart() {
        use SymbolKind::{Field, Method, Object, Struct};
        let method = |name, public| symbol(name, Method, public, Vec::new());
        let field = symbol("closed", Field, false, Vec::new());
        let symbols = [
            symbol("Join", Struct, true, vec![field]),
            symbol(
                "impl Join<T>",
                Object,
                false,
                vec![method("abort", true), method("new", false)],
            ),
            symbol(
                "impl From<Join<T>> for Other",
                Object,
                false,
                vec![method("from", false)],
            ),
            symbol("Joined", Struct, true, vec![method("other", true)]),
            method("(*Join).Wait", true),
        ];
        let members = members_of(&symbols, "Join");
        let names = |symbols: &[Offer]| -> Vec<String> {
            symbols.iter().map(|offer| offer.name.clone()).collect()
        };
        let path = Path::new("/x");
        assert_eq!(names(&offers_of(&members, path, false)), ["abort", "Wait"]);
        assert_eq!(
            names(&offers_of(&members, path, true)),
            ["closed", "abort", "new", "Wait"]
        );
        // a language that doesn't say what is public: all of them
        let unsaid = [symbol("a", Method, false, Vec::new())];
        assert_eq!(names(&offers_of(&unsaid, path, false)), ["a"]);
    }

    #[test]
    fn modules_come_first_then_types_then_the_rest() {
        let offer = |name: &str, what| Offer {
            name: name.to_string(),
            what,
            ..Offer::default()
        };
        let mut offers = vec![
            offer("spawn", SymbolKind::Function),
            offer("sync", SymbolKind::Module),
            offer("Error", SymbolKind::Enum),
            offer("fs", SymbolKind::Module),
            offer("join", SymbolKind::Macro),
        ];
        order(&mut offers, &mut Vec::new());
        let names: Vec<&str> = offers.iter().map(|offer| offer.name.as_str()).collect();
        assert_eq!(names, ["fs", "sync", "Error", "join", "spawn"]);
    }
}
