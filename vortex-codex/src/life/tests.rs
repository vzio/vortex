//! Lives told of small repositories in memory, by a server made of their names.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vortex_codex_layout::SymbolKind;
use vortex_core::syntax::Loader;
use vortex_core::Rope;

use super::{defines, of_type, of_value, Ask, File, Known, Life, Part, Spot};

/// How the scripted server answers.
#[derive(Clone, Copy, Default)]
struct Server {
    /// There is none.
    absent: bool,
    /// The files that it knows nothing of.
    without: &'static [&'static str],
    /// It says of a member that it is declared first where that is, in the order of the files: in
    /// the interface that asks for it.
    asks_first: bool,
}

struct Repository {
    files: Vec<Arc<File>>,
    /// `(this, is one of these)`, from lines `this < these` at the head of the first file.
    kinds: Vec<(String, String)>,
}

impl Repository {
    /// `text` has the files, each after a line `== path`.
    fn new(text: &str) -> Self {
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let text = format!("\n{text}");
        let mut files = text.split("\n== ");
        let kinds = files.next().unwrap_or_default().lines();
        let kinds = kinds.filter_map(|line| line.split_once(" < "));
        let kinds = kinds.map(|(of, what)| (of.to_string(), what.to_string()));
        let kinds = kinds.collect();
        let files = files.map(|file| {
            let (path, text) = file.split_once('\n').unwrap();
            let aside = path.starts_with("tests/");
            let file = File::read(&loader, Path::new(path), &Rope::from(text), aside);
            Arc::new(file.unwrap_or_else(|| panic!("no lives.scm for {path}")))
        });
        let files = files.collect();
        Self { files, kinds }
    }

    fn written(&self, name: &str) -> Vec<Spot> {
        let of = |file: &Arc<File>| {
            let places = file.written(name).map(|at| Spot::new(file, at));
            places.collect::<Vec<_>>()
        };
        self.files.iter().flat_map(of).collect()
    }

    /// Where `name` is declared; sooner in what has it than in an interface that asks for it.
    fn declared(&self, name: &str) -> Option<Spot> {
        let mut places = self.written(name);
        places.retain(|spot| defines(&spot.file, spot.at));
        let asked = |spot: &Spot| {
            let owner = spot
                .file
                .owner(spot.at)
                .filter(|(_, head)| *head != spot.at);
            let is = |head: usize| spot.file.definitions.iter().find(|it| it.at == head);
            let owner = owner.and_then(|(_, head)| is(head));
            owner.is_some_and(|it| it.what == SymbolKind::Interface)
        };
        let own = places.iter().find(|spot| !asked(spot));
        own.or(places.first()).cloned()
    }

    fn answer(&self, server: Server, ask: &Ask) -> Option<Vec<Spot>> {
        if server.absent && ask.is_of_server() {
            return None;
        }
        let file = |path: &PathBuf| {
            let mut files = self.files.iter();
            files.find(|file| file.path == *path).unwrap()
        };
        let known = |spot: &Spot| {
            let path = spot.file.path.to_str().unwrap();
            !server.without.contains(&path)
        };
        Some(match ask {
            Ask::References(path, at) => {
                let places = self.written(file(path).name_at(*at));
                let is_code = |spot: &Spot| !super::of_value::is_only_text(&spot.file, spot.at);
                places.into_iter().filter(known).filter(is_code).collect()
            }
            Ask::Kinds(path, at) => {
                let name = file(path).name_at(*at);
                let kinds = self.kinds.iter().filter(|(of, _)| *of == name);
                kinds.filter_map(|(_, what)| self.declared(what)).collect()
            }
            Ask::Definition(path, at) => {
                let spot = Spot::new(file(path), *at);
                if !known(&spot) {
                    return Some(Vec::new());
                }
                let name = spot.file.name_at(*at);
                let mut places = self.written(name).into_iter();
                let declared = match server.asks_first {
                    true => places.find(|spot| defines(&spot.file, spot.at)),
                    false => self.declared(name),
                };
                vec![declared.unwrap_or_else(Spot::outside)]
            }
            Ask::Written(name) => self.written(name),
            Ask::Calls(names) => {
                let places = names.iter().flat_map(|name| self.written(name));
                places.filter(|spot| spot.file.is_called(spot.at)).collect()
            }
        })
    }

    /// The life of what is declared as `name`.
    fn life(&self, name: &str, server: Server) -> Life {
        let of = self.declared(name).unwrap_or_else(|| panic!("no {name}"));
        let mut definitions = of.file.definitions.iter();
        let definition = definitions.find(|definition| definition.at == of.at);
        let is_type = definition.is_some_and(|it| it.what.has_members());
        let mut known = Known::default();
        for _ in 0..50 {
            let life = match is_type {
                true => of_type(&of.file, of.at, &mut known),
                false => of_value(&of.file, of.at, &mut known),
            };
            let missing = known.missing();
            if missing.is_empty() {
                return life;
            }
            for ask in missing {
                let answer = self.answer(server, &ask);
                known.tell(ask, answer);
            }
        }
        panic!("the life of {name} asks for ever");
    }
}

/// The life in lines, as `Part: name | note`.
fn said(life: &Life) -> String {
    let mut said = String::new();
    for line in &life.lines {
        let by_name = if line.by_name { " (by name)" } else { "" };
        let line = format!("{:?}: {} | {}{by_name}", line.part, line.name, line.note);
        said += line.trim_end();
        said += "\n";
    }
    for spot in &life.unknown {
        let path = spot.file.path.display();
        said += &format!("Unknown: {path}:{}\n", spot.file.place(spot.at).0 + 1);
    }
    said
}

/// Each `tests/lives/<language>.txt`: a repository, then the lives told of it, each after a line
/// `--- name`, or `--- name without a server`.
#[test]
fn languages() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lives");
    let mut failed = String::new();
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
    files.sort_by_key(|file| file.file_name());
    for file in files {
        let text = std::fs::read_to_string(file.path()).unwrap();
        let mut parts = text.split("\n--- ");
        let repository = Repository::new(parts.next().unwrap());
        for part in parts {
            let (name, told) = part.split_once('\n').unwrap_or((part, ""));
            let alone = name.strip_suffix(" without a server");
            let server = Server {
                absent: alone.is_some(),
                ..Server::default()
            };
            let now = said(&repository.life(alone.unwrap_or(name), server));
            if now.trim() != told.trim() {
                let file = file.file_name();
                failed += &format!("{}\n--- {name}\n{now}\n", file.to_string_lossy());
            }
        }
    }
    assert!(failed.is_empty(), "told otherwise:\n{failed}");
}

fn proxy() -> Repository {
    let text = include_str!("../../tests/lives/rust.txt");
    Repository::new(text.split("\n--- ").next().unwrap())
}

/// A server that leaves calls out: the page has to say it.
#[test]
fn what_the_server_leaves_out_is_told_apart() {
    let without = Server {
        without: &["src/pool.rs"],
        ..Server::default()
    };
    let whole = proxy().life("Transport", Server::default());
    assert!(whole.unknown.is_empty(), "{}", said(&whole));
    let life = proxy().life("Transport", without);
    let kept = life.of(Part::Kept).filter(|line| line.by_name).count();
    assert!(kept > 0 && !life.unknown.is_empty(), "{}", said(&life));
}

/// What is called on an interface may be this type's; what is only named there calls nothing.
#[test]
fn calls_through_an_interface_are_counted_apart() {
    let text = include_str!("../../tests/lives/typescript.txt");
    let repository = Repository::new(text.split("\n--- ").next().unwrap());
    let server = Server {
        asks_first: true,
        ..Server::default()
    };
    let life = repository.life("Actor", server);
    let said = said(&life);
    assert!(
        said.contains("perform | by maybe 1 call through Stage"),
        "{said}"
    );
}

/// Without a server all of it is by names, and nothing is said to be all there is.
#[test]
fn without_a_server_the_life_is_told_by_names() {
    let absent = Server {
        absent: true,
        ..Server::default()
    };
    let life = proxy().life("Transport", absent);
    assert!(life.by_name);
    let lines = said(&life);
    for part in ["Has:", "Made:", "Kept:", "Used:"] {
        assert!(lines.contains(part), "{lines}");
    }
    for never in ["only", "never", "no call seen"] {
        assert!(!lines.contains(never), "{lines}");
    }
}
