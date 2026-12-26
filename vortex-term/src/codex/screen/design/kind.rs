//! ROUGH: the page of a type: its life.

use super::*;
use crate::steps::read::kinds::{Def, Life, Line};

pub struct Kind {
    pub file: Arc<File>,
    pub def: Def,
    pub life: Life,
    pub done: bool,
    pub told: bool,
    pub opened: HashMap<Part, u8>,
}

/// So many rows of a part before the rest is one row.
const FEW: usize = 6;

impl Kind {
    pub fn open(&self, part: Part) -> u8 {
        self.opened.get(&part).copied().unwrap_or(match part {
            Part::Has | Part::Named | Part::Tests => 0,
            Part::Kept => 2,
            _ => 1,
        })
    }
}

fn heading(part: Part) -> &'static str {
    match part {
        Part::Has => "Has",
        Part::Born => "Made in",
        Part::Kept => "Kept in",
        Part::Used => "Used",
        Part::Changed => "Seen to change it",
        Part::Replaced => "Put there, replaced, let go",
        Part::Ended => "Its end",
        Part::Is => "Kinds of it",
        Part::Named => "Named elsewhere",
        Part::Tests => "In tests",
    }
}

impl View {
    pub(super) fn lay_kind(&mut self, wide: usize) {
        let What::Kind(kind) = &self.what else { return };
        let (file, def) = (&kind.file, &kind.def);
        let row = |depth, bits, act, note, frame| Row { depth, bits, file: file.clone(), line: def.line, at: def.at, frame, act, note };
        if !kind.done {
            self.rows.push(row(0, vec![("By its name so far: the server is asked for the rest…".into(), Ink::Dim)], Act::None, String::new(), 90));
        } else if !kind.told {
            self.rows.push(row(0, vec![(cut("Where its name is written. Who calls its methods isn't known without a server.", 2 * wide), Ink::Dim)], Act::None, String::new(), 90));
        }
        for part in [Part::Has, Part::Born, Part::Kept, Part::Used, Part::Changed, Part::Replaced, Part::Ended, Part::Is, Part::Named, Part::Tests] {
            let of: Vec<(usize, &Line)> = kind.life.lines.iter().enumerate().filter(|(_, line)| line.part == part).collect();
            if of.is_empty() {
                // what is asked for and wasn't found is said where it matters
                if kind.done && matches!(part, Part::Kept) {
                    self.rows.push(row(0, vec![("Kept in  ".into(), Ink::Heading), ("no field by its type".into(), Ink::Dim)], Act::None, String::new(), 91));
                }
                continue;
            }
            let open = kind.open(part);
            let mut names: Vec<&str> = Vec::new();
            for (_, line) in &of {
                if !names.contains(&line.name.as_str()) {
                    names.push(&line.name);
                }
            }
            let head = format!("{}  ", heading(part));
            let list = if open > 0 { String::new() } else { cut(&names.join(", "), wide.saturating_sub(width(&head) + 5)) };
            let count = if of.len() > 1 { of.len().to_string() } else { String::new() };
            self.rows.push(row(0, vec![(head, Ink::Heading), (list, Ink::Text)], Act::Part(part, open), count, 100 + part as usize));
            if open == 0 {
                continue;
            }
            let few = if open == 1 && of.len() > FEW + 1 { FEW } else { of.len() };
            let room = of.iter().take(few).map(|(_, line)| width(&line.name)).max().unwrap_or(0);
            let notes = of.iter().take(few).map(|(_, line)| width(&line.note)).max().unwrap_or(0);
            let room = room.min(wide.saturating_sub(8 + notes.min(wide * 2 / 5)));
            for (index, line) in of.iter().take(few) {
                let name = cut(&line.name, room.max(8));
                let pad = " ".repeat((room + 2).saturating_sub(width(&name)));
                let quiet = part == Part::Tests || line.note.starts_with("only ") || line.note.starts_with("no call") || line.name == "maybe also" || line.name == "none seen";
                let note = cut(&line.note, wide.saturating_sub(room + 6));
                self.rows.push(Row {
                    depth: 1,
                    bits: vec![(name, if quiet { Ink::Dim } else { Ink::Name }), (pad, Ink::Text), (note, if quiet { Ink::Dim } else { Ink::Text })],
                    file: line.file.clone(),
                    line: line.file.position(line.at).0 as usize,
                    at: line.at,
                    frame: usize::MAX,
                    act: Act::Line(*index),
                    note: String::new(),
                });
            }
            if few < of.len() {
                self.rows.push(row(1, vec![(format!("{} more: ", of.len() - few), Ink::Dim), (cut(&of[few..].iter().map(|(_, line)| line.name.as_str()).collect::<Vec<_>>().join(", "), wide.saturating_sub(16)), Ink::Dim)], Act::Part(part, 1), String::new(), 200 + part as usize));
            }
        }
    }
}

impl Grown {
    pub(super) fn kind(&mut self, file: Arc<File>, def: Def, key: Option<char>) -> View {
        self.next += 1;
        let mut view = View::new(self.next, def.name.clone(), What::Kind(Box::new(Kind { file, def, life: Life::default(), done: false, told: false, opened: HashMap::new() })));
        view.key = key;
        view
    }

    /// Where the row leads: a field to its life, a method to what it does, one that keeps it to
    /// that one's life. `down`: to what a field is made of.
    pub(super) fn into_line(&mut self, at: usize, down: bool) {
        let Some(What::Kind(kind)) = self.view.as_ref().map(|view| &view.what) else { return };
        let Some(line) = kind.life.lines.get(at).cloned() else { return };
        let to = line.to.clone().filter(|_| matches!(line.part, Part::Kept | Part::Is) || down);
        let next = match to {
            Some(name) => {
                let near = (line.part != Part::Has).then_some(&line.file.path);
                let found = self.kinds.get().and_then(|kinds| {
                    let of = kinds.of.get(&name)?;
                    // (rough: of several with the name, the one in this file, or the nearest)
                    let common = |path: &Path| path.components().zip(line.file.path.components()).take_while(|(a, b)| a == b).count();
                    let one = near.and_then(|near| of.iter().find(|(path, ..)| **path == **near)).or_else(|| of.iter().max_by_key(|(path, _, aside)| (!aside, common(path))))?;
                    Some((one.0.clone(), one.1.clone()))
                });
                found.and_then(|(path, def)| {
                    let loader = self.loader.clone()?;
                    Some(self.kind(Arc::new(File::read(&loader, &path)?), def, None))
                })
            }
            None if line.part == Part::Has => Some(self.life(line.file.clone(), line.at)),
            None => line.file.around(line.at).cloned().map(|func| {
                let come = (func.name_at != line.at).then(|| line.file.position(line.at).0 as usize);
                self.function((line.file.clone(), func), come, None)
            }),
        };
        if let Some(next) = next {
            self.go(next);
        }
    }
}
