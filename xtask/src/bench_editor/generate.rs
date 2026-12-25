//! The hard cases' data: the same bytes on every machine, made once and kept.

use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    process::{Command, Stdio},
};

use crate::DynError;

/// The directory of a set of data, made by `make` unless a marker says that it is complete.
pub fn data(
    root: &Path,
    name: &str,
    make: fn(&Path) -> Result<(), DynError>,
) -> Result<std::path::PathBuf, DynError> {
    let dir = root.join("data").join(name);
    let marker = root.join("data").join(format!("{name}.complete"));
    if !marker.exists() {
        eprintln!("generating {name}");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        make(&dir)?;
        fs::write(marker, "")?;
    }
    Ok(dir)
}

fn git(dir: &Path, args: &[&str]) -> Result<(), DynError> {
    let status = Command::new("git").args(args).current_dir(dir).status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("git {args:?} failed in {}", dir.display()).into())
}

/// Makes `dir` a workspace of its own: the data lies inside the sources' repository otherwise.
fn workspace_root(dir: &Path) -> Result<(), DynError> {
    git(dir, &["init", "-q"])
}

/// A repository of the commits that `commits` writes as a `git fast-import` stream, checked out.
fn repository(
    dir: &Path,
    commits: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> Result<(), DynError> {
    git(dir, &["init", "-q", "-b", "main"])?;
    let mut import = Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut input = BufWriter::new(import.stdin.take().unwrap());
    commits(&mut input)?;
    input.flush()?;
    drop(input);
    if !import.wait()?.success() {
        return Err("git fast-import failed".into());
    }
    git(dir, &["reset", "-q", "--hard", "main"])
}

fn commit(out: &mut dyn Write, number: usize, message: &str) -> std::io::Result<()> {
    let time = 1_600_000_000 + number * 60;
    write!(
        out,
        "commit refs/heads/main\ncommitter Bench <bench@example.com> {time} +0000\ndata {}\n{message}\n",
        message.len()
    )
}

fn file(out: &mut dyn Write, path: &str, text: &str) -> std::io::Result<()> {
    write!(out, "M 100644 inline {path}\ndata {}\n{text}\n", text.len())
}

/// 200,000 files in 2,000 folders and a folder of 50,000, a few of them changed.
pub fn many_files(dir: &Path) -> Result<(), DynError> {
    repository(dir, |out| {
        commit(out, 0, "all the files")?;
        file(out, "aaa_start.txt", "startmarker\n")?;
        for n in 0..50_000 {
            file(out, &format!("aaa_big/big{n:05}.txt"), "content\n")?;
        }
        for folder in 0..2_000 {
            for n in 0..100 {
                let text = if folder % 100 == 0 && n == 0 {
                    "zzneedle here\n"
                } else {
                    "content\n"
                };
                file(out, &format!("dir{folder:04}/file{n:03}.rs"), text)?;
            }
        }
        Ok(())
    })?;
    for folder in 0..20 {
        fs::write(dir.join(format!("dir{folder:04}/file001.rs")), "changed\n")?;
    }
    git(dir, &["update-index", "-q", "--refresh"]).ok();
    Ok(())
}

pub fn many_commits(dir: &Path) -> Result<(), DynError> {
    repository(dir, |out| {
        for n in 0..50_000 {
            commit(out, n, &format!("commit number {n:05} of the history"))?;
            file(
                out,
                &format!("f{:02}.txt", n % 100),
                &format!("version {n}\n"),
            )?;
        }
        Ok(())
    })
}

pub fn many_changes(dir: &Path) -> Result<(), DynError> {
    let text = |first: &str| format!("{first}\ntwo\nthree\nfour\n");
    repository(dir, |out| {
        commit(out, 0, "before the changes")?;
        for n in 0..5_000 {
            file(out, &format!("m{n:04}.txt"), &text("one"))?;
        }
        Ok(())
    })?;
    for n in 0..5_000 {
        fs::write(dir.join(format!("m{n:04}.txt")), text("changed"))?;
    }
    Ok(())
}

pub const DEPTH: usize = 60;

pub fn deep_path() -> String {
    (0..DEPTH).map(|n| format!("d{n:02}/")).collect::<String>() + "leafmarker.txt"
}

pub fn deep_folders(dir: &Path) -> Result<(), DynError> {
    let mut folder = dir.to_path_buf();
    for n in 0..DEPTH {
        folder.push(format!("d{n:02}"));
        fs::create_dir_all(folder.join("sibling"))?;
        fs::write(folder.join("other.txt"), "other\n")?;
    }
    fs::write(folder.join("leafmarker.txt"), "the leaf\n")?;
    git(dir, &["init", "-q"])
}

/// About `lines` lines of Rust, as `tests/test/editing_cost.rs` writes them.
fn rust_source(lines: usize) -> String {
    let mut out = String::from("// rustmarker\n");
    let mut written = 1;
    let mut n = 0;
    while written < lines {
        let item = format!(
            r#"/// A record of kind {n}, kept in the store.
#[derive(Debug, Clone, PartialEq)]
pub struct Record{n} {{
    pub id: u64,
    pub name: String,
    pub tags: Vec<&'static str>,
}}

impl Record{n} {{
    /// Builds the record with the given id.
    pub fn new(id: u64) -> Self {{
        // the name is derived from the id
        let name = format!("record-{{}}-{n}", id);
        Self {{ id, name, tags: vec!["a", "b", "c"] }}
    }}

    pub fn score(&self, weights: &[f64]) -> f64 {{
        let mut total = 0.0;
        for (i, w) in weights.iter().enumerate() {{
            if self.tags.len() > i {{
                total += w * (self.id as f64 + i as f64);
            }} else {{
                total -= 1.5;
            }}
        }}
        total
    }}
}}

"#
        );
        written += item.lines().count();
        out.push_str(&item);
        n += 1;
    }
    out
}

pub fn rust_repository(dir: &Path) -> Result<(), DynError> {
    let source = rust_source(20_000);
    repository(dir, |out| {
        commit(out, 0, "the records")?;
        file(out, "main.rs", &source)
    })
}

fn lines(path: &Path, bytes: usize, line: impl Fn(usize) -> String) -> Result<(), DynError> {
    let mut out = BufWriter::new(fs::File::create(path)?);
    let mut written = 0;
    let mut n = 0;
    while written < bytes {
        let line = line(n);
        out.write_all(line.as_bytes())?;
        written += line.len();
        n += 1;
    }
    Ok(out.flush()?)
}

pub fn large_files(dir: &Path) -> Result<(), DynError> {
    let mut out = BufWriter::new(fs::File::create(dir.join("million.txt"))?);
    writeln!(out, "millionmarker first line")?;
    for n in 1..1_000_000 {
        writeln!(out, "line {n} of a million, with some words in it")?;
    }
    out.flush()?;
    lines(&dir.join("plain.txt"), 100 << 20, |n| match n {
        0 => "plainmarker first line\n".into(),
        _ => format!("{n}: the quick brown fox jumps over the lazy dog and runs away again\n"),
    })?;
    lines(&dir.join("log.rs"), 100 << 20, |n| {
        match n {
        0 => "// logmarker\n".into(),
        _ => format!(
            "2026-01-01T00:00:{:02}Z INFO server::request{{id={n}}}: \"GET /items/{n}\" (took {}ms) [ok]\n",
            n % 60,
            n % 997
        ),
    }
    })?;
    for (name, start, end) in [
        ("line.txt", "linemarker ", "\n"),
        ("line.json", "[\"linemarker\"", "]\n"),
    ] {
        let mut out = BufWriter::new(fs::File::create(dir.join(name))?);
        out.write_all(start.as_bytes())?;
        let mut written = 0;
        let mut n = 0;
        while written < 10 << 20 {
            let part = if name.ends_with("json") {
                format!(",{{\"id\":{n},\"name\":\"item\"}}")
            } else {
                format!("word{n} and more ")
            };
            out.write_all(part.as_bytes())?;
            written += part.len();
            n += 1;
        }
        out.write_all(end.as_bytes())?;
        out.flush()?;
    }
    workspace_root(dir)
}

pub fn cursor_lines(dir: &Path) -> Result<(), DynError> {
    let text: String = (0..10_000)
        .map(|n| format!("row {n} of the cursors\n"))
        .collect();
    fs::write(dir.join("cursors.txt"), text)?;
    workspace_root(dir)
}

/// 4 GiB of nothing with a word at its very end.
pub fn huge_binary(dir: &Path) -> Result<(), DynError> {
    use std::io::Seek;
    let mut out = fs::File::create(dir.join("huge.bin"))?;
    out.set_len(4 << 30)?;
    out.seek(std::io::SeekFrom::End(-16))?;
    out.write_all(b"NEEDLEXYZ")?;
    workspace_root(dir)
}

/// 1,500,000 lines that all match one word.
pub fn many_matches(dir: &Path) -> Result<(), DynError> {
    for file in 0..150 {
        let text: String = (0..10_000)
            .map(|n| format!("needle {file} {n}\n"))
            .collect();
        fs::write(dir.join(format!("m{file:03}.txt")), text)?;
    }
    fs::write(dir.join("aaa.txt"), "startmarker\n")?;
    git(dir, &["init", "-q"])
}

/// 1,100,000 empty files in 1,100 folders.
pub fn million_files(dir: &Path) -> Result<(), DynError> {
    for folder in 0..1_100 {
        let folder = dir.join(format!("dir{folder:04}"));
        fs::create_dir(&folder)?;
        for n in 0..1_000 {
            fs::File::create(folder.join(format!("file{n:03}.rs")))?;
        }
    }
    fs::write(dir.join("aaa_start.txt"), "startmarker\n")?;
    workspace_root(dir)
}
