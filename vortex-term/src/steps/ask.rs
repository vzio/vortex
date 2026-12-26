//! ROUGH: what the Flow asks the language server, and what it looks for in the files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use vortex_codex::lsp as asks;
use vortex_core::syntax::Loader;
use vortex_lsp::{lsp, Client, OffsetEncoding};

use super::read::kinds::{self, Kinds, Known};
use super::read::{squeeze, Does, File, Func, Step, Use};

pub type Target = (Arc<File>, Arc<Func>);

#[derive(Clone)]
pub enum Answer {
    Body(Target),
    /// No body where it is declared: the ones that implement it.
    Several(Vec<Target>),
    /// Another package's, by its folder.
    Outside(String),
    /// In the repository, and not a function with a body.
    Bodiless,
    Nobody,
    /// Without a server: the only function with this name in its folder.
    Named(Target),
}

/// A place a function is named at: called, or handed on.
#[derive(Clone)]
pub struct User {
    pub file: Arc<File>,
    pub func: Option<Arc<Func>>,
    pub at: usize,
    pub line: usize,
    pub called: bool,
}

pub enum Said {
    Call(usize, usize, Answer),
    Ready(usize),
    /// and whether a server said it
    Users(usize, Vec<User>, bool),
    /// (file, line, what is written there)
    Message(Vec<(Arc<File>, usize, String)>, usize),
    /// A field's places.
    Life(usize, Vec<Place>, bool),
    /// A type's: whether all is known, whether a server told it.
    Kind(usize, kinds::Life, bool, bool),
}

/// A place that names a field or a variable.
#[derive(Clone)]
pub struct Place {
    pub file: Arc<File>,
    pub func: Option<Arc<Func>>,
    pub at: usize,
    pub line: usize,
    pub used: Use,
}

pub type Post = Arc<Mutex<Vec<Said>>>;

pub fn post(to: &Post, said: Said) {
    if let Ok(mut to) = to.lock() {
        to.push(said);
    }
    vortex_event::request_redraw();
}

/// The calls of `steps`: where the name of each is, and the name.
pub fn calls(steps: &[Step], out: &mut Vec<(usize, String)>) {
    for step in steps {
        if step.name_at > 0 {
            out.push((step.name_at, step.name.clone()));
        }
        for part in &step.parts {
            calls(&part.steps, out);
        }
    }
}

pub use super::read::is_test;

fn outside(path: &Path) -> String {
    let names: Vec<String> = path.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    if let Some(at) = names.iter().rposition(|name| name == "node_modules") {
        return names.get(at + 1).cloned().unwrap_or_default();
    }
    names.iter().rev().skip(1).find(|name| !matches!(name.as_str(), "src" | "lib" | "dist" | "types")).map(|name| name.split('@').next().unwrap_or(name).to_string()).unwrap_or_default()
}

fn byte_in(file: &File, client: &Client, at: lsp::Position) -> usize {
    // (rough: servers that count bytes are few, and names are ASCII)
    let _ = client.offset_encoding() == OffsetEncoding::Utf16;
    file.byte(at.line as usize, at.character as usize)
}

async fn body(client: &Client, loader: &Loader, location: &lsp::Location) -> Option<Target> {
    let file = Arc::new(File::read(loader, &asks::path_of(&location.uri))?);
    let (from, to) = (byte_in(&file, client, location.range.start), byte_in(&file, client, location.range.end));
    let func = file.funcs.iter().find(|func| (from..to.max(from + 1)).contains(&func.name_at))?.clone();
    Some((file, func))
}

/// Where the calls of a function lead.
pub async fn lead(client: Arc<Client>, loader: Arc<Loader>, root: PathBuf, id: usize, of: Target, to: Post) {
    let (file, func) = of;
    let mut names = Vec::new();
    calls(&func.steps, &mut names);
    let Ok(uri) = lsp::Url::from_file_path(&file.path) else { return };
    for round in 0..40 {
        let mut any = names.is_empty();
        for (at, _) in &names {
            let place = file.position(*at);
            let found = asks::definition(&client, &uri, place).await.unwrap_or_default();
            let answer = match found.first() {
                None => Answer::Nobody,
                Some(first) => {
                    any = true;
                    let path = asks::path_of(&first.uri);
                    if !path.starts_with(&root) || path.components().any(|part| part.as_os_str() == "node_modules") {
                        Answer::Outside(outside(&path))
                    } else if let Some(target) = body(&client, &loader, first).await {
                        Answer::Body(target)
                    } else {
                        let mut several = Vec::new();
                        for location in asks::implementations(&client, &uri, place).await.unwrap_or_default().iter().take(30) {
                            if asks::path_of(&location.uri).starts_with(&root) {
                                several.extend(body(&client, &loader, location).await);
                            }
                        }
                        several.sort_by_key(|(file, _)| is_test(&file.path));
                        match several.len() {
                            0 => Answer::Bodiless,
                            _ => Answer::Several(several),
                        }
                    }
                }
            };
            if any || round > 0 {
                post(&to, Said::Call(id, *at, answer));
            }
        }
        if any {
            break;
        }
        // the server is still reading
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
    post(&to, Said::Ready(id));
}

/// Without a server: a call leads to the one function with its name in the folder, if there is one.
pub fn by_name(loader: Arc<Loader>, id: usize, of: Target, to: Post) {
    std::thread::spawn(move || {
        let (file, func) = of;
        let mut names = Vec::new();
        calls(&func.steps, &mut names);
        let mut files = vec![file.clone()];
        for entry in file.path.parent().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten().take(200) {
            if entry.path() != file.path && entry.path().extension() == file.path.extension() {
                files.extend(File::read(&loader, &entry.path()).map(Arc::new));
            }
        }
        for (at, name) in names {
            // (its own file first: the same name in the next one is another)
            let here = file.funcs.iter().filter(|func| func.name == name).count() == 1;
            let mut found = files.iter().take(if here { 1 } else { usize::MAX }).flat_map(|file| file.funcs.iter().filter(|func| func.name == name).map(move |func| (file.clone(), func.clone())));
            let answer = match (found.next(), found.next()) {
                (Some(target), None) => Answer::Named(target),
                _ => Answer::Nobody,
            };
            post(&to, Said::Call(id, at, answer));
        }
        post(&to, Said::Ready(id));
    });
}

/// Where the function is named: called, or handed on.
pub async fn users(client: Arc<Client>, loader: Arc<Loader>, root: PathBuf, id: usize, of: Target, to: Post) {
    let (file, func) = of;
    let Ok(uri) = lsp::Url::from_file_path(&file.path) else { return };
    let mut found = asks::references(&client, &uri, file.position(func.name_at)).await.unwrap_or_default();
    found.sort_by_key(|location| (location.uri.to_string(), location.range.start));
    let mut users: Vec<User> = Vec::new();
    let mut last: Option<Arc<File>> = None;
    for location in found.iter().take(400) {
        let path = asks::path_of(&location.uri);
        if !path.starts_with(&root) {
            continue;
        }
        if last.as_ref().is_none_or(|file| file.path != path) {
            last = File::read(&loader, &path).map(Arc::new);
        }
        let Some(file) = &last else { continue };
        let at = byte_in(file, &client, location.range.start);
        let Some(called) = file.is_called(at) else { continue };
        users.push(User { func: file.around(at).cloned(), file: file.clone(), at, line: location.range.start.line as usize, called });
    }
    users.sort_by_key(|user| (is_test(&user.file.path), !user.called));
    post(&to, Said::Users(id, users, true));
}

/// The pieces of a text that stay the same when it is printed.
fn pieces(text: &str) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '%' => {
                while chars.next_if(|c| c.is_ascii_digit() || matches!(c, '+' | '#' | '.' | '-' | '*')).is_some() {}
                chars.next();
                pieces.push(String::new());
            }
            '$' if chars.peek() == Some(&'{') => {}
            '{' => {
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                }
                pieces.push(String::new());
            }
            '\\' => {
                chars.next();
                pieces.push(String::new());
            }
            c => {
                if let Some(last) = pieces.last_mut() {
                    last.push(c);
                }
            }
        }
    }
    pieces.retain(|piece| piece.trim().len() > 2);
    pieces
}

/// How much of `message` the text `written` says, when it can have printed it.
fn printed(message: &str, written: &str) -> usize {
    let (mut from, mut sum) = (0, 0);
    for piece in pieces(written) {
        let Some(at) = message.get(from..).and_then(|rest| rest.find(&piece)) else { return 0 };
        from += at + piece.len();
        sum += piece.trim().len();
    }
    sum
}

/// The texts between quotes of a line.
fn quoted(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut open: Option<(usize, char)> = None;
    let mut skip = false;
    for (at, c) in line.char_indices() {
        if skip {
            skip = false;
        } else if c == '\\' {
            skip = true;
        } else if let Some((from, quote)) = open {
            if c == quote {
                out.push(&line[from..at]);
                open = None;
            }
        } else if matches!(c, '"' | '`' | '\'') {
            open = Some((at + 1, c));
        }
    }
    out
}

/// Where the program may have printed `message`: the texts in the files that fit it, the longest
/// first.
pub fn message(loader: Arc<Loader>, root: PathBuf, message: String, to: Post) {
    std::thread::spawn(move || {
        let message = squeeze(&message);
        let mut found: Vec<(usize, bool, PathBuf, usize, String)> = Vec::new();
        let mut read = 0;
        for entry in ignore::WalkBuilder::new(&root).build().flatten() {
            let path = entry.path();
            if !entry.file_type().is_some_and(|kind| kind.is_file()) || loader.language_for_filename(path).is_none() {
                continue;
            }
            let Some(text) = std::fs::read(path).ok().filter(|text| text.len() < 1_500_000).and_then(|text| String::from_utf8(text).ok()) else { continue };
            read += 1;
            for (line, text) in text.lines().enumerate() {
                for written in quoted(text) {
                    let score = printed(&message, written);
                    if score >= 8 {
                        found.push((score, is_test(path), path.to_path_buf(), line, written.to_string()));
                    }
                }
            }
        }
        found.sort_by_key(|(score, test, path, line, _)| (*test, std::cmp::Reverse(*score), path.clone(), *line));
        let best = found.first().map_or(0, |found| found.0);
        found.retain(|found| found.0 * 2 >= best);
        let found = found.into_iter().take(40).filter_map(|(_, _, path, line, written)| Some((Arc::new(File::read(&loader, &path)?), line, written))).collect();
        post(&to, Said::Message(found, read));
    });
}

fn places(file: &Arc<File>, at: usize, line: usize) -> Option<Place> {
    let used = file.used(at)?;
    Some(Place { func: file.around(at).cloned(), file: file.clone(), at, line, used })
}

/// What happens to the field or the variable named at `name_at`.
pub async fn life(client: Arc<Client>, loader: Arc<Loader>, root: PathBuf, id: usize, file: Arc<File>, name_at: usize, to: Post) {
    let Ok(uri) = lsp::Url::from_file_path(&file.path) else { return };
    let mut found = Vec::new();
    for _ in 0..40 {
        found = asks::references(&client, &uri, file.position(name_at)).await.unwrap_or_default();
        if !found.is_empty() {
            break;
        }
        // the server is still reading, or there is none
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    found.sort_by_key(|location| (location.uri.to_string(), location.range.start));
    let mut out: Vec<Place> = Vec::new();
    let mut last: Option<Arc<File>> = None;
    for location in found.iter().take(1500) {
        let path = asks::path_of(&location.uri);
        if !path.starts_with(&root) {
            continue;
        }
        if last.as_ref().is_none_or(|file| file.path != path) {
            last = File::read(&loader, &path).map(Arc::new);
        }
        let Some(file) = &last else { continue };
        let at = byte_in(file, &client, location.range.start);
        if !out.iter().any(|place| place.at == at && place.file.path == file.path) {
            out.extend(places(file, at, location.range.start.line as usize));
        }
    }
    post(&to, Said::Life(id, out, true));
}

/// Without a server: the places in `files` where `name` is written; who calls the function, or
/// what happens to the field.
pub fn written(loader: Arc<Loader>, id: usize, files: Vec<PathBuf>, name: String, own: (PathBuf, usize), field: bool, to: Post) {
    std::thread::spawn(move || {
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let (mut users, mut life) = (Vec::new(), Vec::new());
        let outside = if field { File::read(&loader, &own.0).map(|file| outside_names(&file, own.1)).unwrap_or_default() } else { Vec::new() };
        for path in files {
            let Some(file) = File::read(&loader, &path).map(Arc::new) else { continue };
            for (line, text) in file.lines.iter().enumerate() {
                for name in &outside {
                    let whole = |at: usize| !text[..at].ends_with(part) && !text[at + name.len()..].starts_with(part);
                    // (another field's tag says nothing about this one)
                    if text.contains(&format!(":\"{name}")) {
                        continue;
                    }
                    if let Some((col, _)) = text.match_indices(name.as_str()).find(|(at, _)| whole(*at)) {
                        let at = file.byte(line, 0) + col;
                        life.push(Place { func: file.around(at).cloned(), file: file.clone(), at, line, used: Use { does: Does::Told, value: text.trim().to_string(), on: None } });
                    }
                }
            }
            let mut line = 0;
            let mut from = 0;
            for (at, _) in file.text.match_indices(name.as_str()) {
                line += file.text[from..at].matches('\n').count();
                from = at;
                if file.text[..at].chars().next_back().is_some_and(part) || file.text[at + name.len()..].chars().next().is_some_and(part) || path == own.0 && at == own.1 {
                    continue;
                }
                if field {
                    life.extend(places(&file, at, line));
                } else if let Some(called) = file.is_called(at).filter(|called| *called) {
                    users.push(User { func: file.around(at).cloned(), file: file.clone(), at, line, called });
                }
            }
        }
        users.sort_by_key(|user: &User| is_test(&user.file.path));
        post(&to, if field { Said::Life(id, life, false) } else { Said::Users(id, users, false) });
    });
}

/// What a field is called outside of the code, as its tag or its attribute says: `json:"parsing_error_count"`.
fn outside_names(file: &File, at: usize) -> Vec<String> {
    let line = file.position(at).0 as usize;
    let mut out: Vec<String> = Vec::new();
    for text in file.lines.get(line).into_iter().chain(line.checked_sub(1).and_then(|up| file.lines.get(up)).filter(|up| up.trim_start().starts_with(['#', '@']))) {
        for quoted in text.split('"').skip(1).step_by(2) {
            let name = quoted.split(',').next().unwrap_or_default();
            // (a common word would be found everywhere)
            if name.len() > 5 && name.contains('_') && name.chars().all(|c| c.is_alphanumeric() || c == '_') && !out.iter().any(|had| had == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// What has a type's name, in `files`: without a server.
pub fn kind_written(loader: Arc<Loader>, id: usize, files: Vec<PathBuf>, of: (Arc<File>, kinds::Def), kinds: Arc<std::sync::OnceLock<Kinds>>, done: bool, to: Post) {
    std::thread::spawn(move || {
        let Some(kinds) = kinds.get() else { return };
        let (file, def) = of;
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let mut known = Known { loader: Some(loader), ..Known::default() };
        let mut places = Vec::new();
        for path in files {
            if !std::fs::read_to_string(&path).is_ok_and(|text| text.contains(def.name.as_str())) {
                continue;
            }
            let Some(file) = known.file(&path) else { continue };
            for (at, _) in file.text.match_indices(def.name.as_str()) {
                if !file.text[..at].chars().next_back().is_some_and(part) && !file.text[at + def.name.len()..].chars().next().is_some_and(part) {
                    places.push((file.clone(), at));
                }
            }
        }
        known.places.insert((file.path.clone(), def.at), places);
        let mut life = kinds::life(&file, &def, kinds, &mut known, false);
        // who calls its methods and what is done to its fields isn't known by a name
        life.lines.retain(|line| match line.part {
            kinds::Part::Used => line.name.starts_with("handed to"),
            kinds::Part::Changed => line.name != "maybe also" && line.name != "none seen",
            kinds::Part::Born => !line.note.contains("call"),
            _ => true,
        });
        post(&to, Said::Kind(id, life, done, false));
    });
}

/// The life of a type, asked for in rounds: what is known says what to ask next.
pub async fn kind(client: Arc<Client>, loader: Arc<Loader>, root: PathBuf, id: usize, of: (Arc<File>, kinds::Def), kinds: Arc<std::sync::OnceLock<Kinds>>, to: Post) {
    let (file, def) = of;
    let owned = client.capabilities().semantic_tokens_provider.as_ref().is_some_and(|it| format!("{it:?}").contains("consuming"));
    let mut known = Known { loader: Some(loader), above: (!owned).then(HashMap::new), ..Known::default() };
    let Some(kinds) = kinds.get() else { return };
    let mut tries = 0;
    for _ in 0..12 {
        let life = kinds::life(&file, &def, kinds, &mut known, owned);
        let (missing, above) = (std::mem::take(&mut known.missing), std::mem::take(&mut known.missing_above));
        let defined = std::mem::take(&mut known.missing_defined);
        let done = missing.is_empty() && above.is_empty() && defined.is_empty();
        if done {
            // (a server that knows nothing of it: what the names tell stays)
            let any = known.places.get(&(file.path.clone(), def.at)).is_some_and(|places| !places.is_empty());
            post(&to, Said::Kind(id, if any { life } else { kinds::Life::default() }, true, any));
            return;
        }
        for (up, spot) in missing.into_iter().map(|spot| (0, spot)).chain(above.into_iter().map(|spot| (1, spot))).chain(defined.into_iter().map(|spot| (2, spot))) {
            let mut places = Vec::new();
            if let (Some(of), Ok(uri)) = (known.file(&spot.0), lsp::Url::from_file_path(&spot.0)) {
                let at = of.position(spot.1);
                let mut found = Vec::new();
                loop {
                    found = match up {
                        1 => asks::implementations(&client, &uri, at).await.unwrap_or_default(),
                        0 => asks::references(&client, &uri, at).await.unwrap_or(found),
                        _ => asks::definition(&client, &uri, at).await.unwrap_or_default(),
                    };
                    // (only the type itself is waited for: the server may still be reading)
                    if up > 0 || !found.is_empty() || spot.1 != def.at || tries > 60 {
                        break;
                    }
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(700)).await;
                }
                for location in found {
                    let path = asks::path_of(&location.uri);
                    if let Some(file) = known.file(&path).filter(|_| path.starts_with(&root)) {
                        let at = byte_in(&file, &client, location.range.start);
                        places.push((file, at));
                    }
                }
            }
            match (up, &mut known.above) {
                (2, _) => drop(known.defined.insert(spot, places)),
                (1, Some(of)) => drop(of.insert(spot, places)),
                _ => drop(known.places.insert(spot, places)),
            }
        }
    }
}
