//! Random lines of random diffs, staged, unstaged and reverted: the index is what
//! `git apply --cached` makes of a patch with the same lines, and unstaging them gives back the
//! index from before.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use vortex_vcs::staging::{line_hunks, Change, LineHunk, Lines};
use vortex_vcs::DiffProviderRegistry;

use super::{changed, git_in, random_text, run, seeds, Random};

/// How many files are in one patch.
const BATCH: u64 = 50;

/// A line of HEAD or of the working tree, and which of the two versions of a patch have it.
struct Line<'a> {
    text: &'a str,
    before: bool,
    after: bool,
}

/// The patch from the file with the lines of `before` to the one with those of `after`, both HEAD
/// with some changed lines, in the order of a side by side view. The whole file is its context,
/// so that git has no choice where it goes. `None` when nothing changes.
fn patch(name: &str, lines: &[Line], eol: &str) -> Option<String> {
    let last = |of: fn(&Line) -> bool| lines.iter().rposition(of);
    let (last_before, last_after) = (last(|line| line.before), last(|line| line.after));
    let (mut body, mut old, mut new, mut changes) = (String::new(), 0, 0, false);
    for (n, line) in lines.iter().enumerate() {
        // a last line without an ending gets one when another line comes after it
        let ended = |last: Option<usize>| line.text.ends_with('\n') || last != Some(n);
        let mut say = |sign: char, ended: bool| {
            body.push(sign);
            body += line.text;
            body += match ended {
                true if line.text.ends_with('\n') => "",
                true => eol,
                false => "\n\\ No newline at end of file\n",
            };
        };
        let (was, is) = (ended(last_before), ended(last_after));
        old += usize::from(line.before);
        new += usize::from(line.after);
        match (line.before, line.after) {
            (true, true) if was == is => say(' ', is),
            (false, false) => (),
            (before, after) => {
                changes = true;
                if before {
                    say('-', was);
                }
                if after {
                    say('+', is);
                }
            }
        }
    }
    let start = |count| usize::from(count > 0);
    changes.then(|| {
        format!(
            "diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -{},{old} +{},{new} @@\n{body}",
            start(old),
            start(new),
        )
    })
}

/// The ending that a line gets that had none: that of the first line of the file.
fn eol(head: &str, work: &str) -> &'static str {
    let ended = |text: &&str| text.contains('\n');
    let first = [head, work].into_iter().find(ended).unwrap_or("\n");
    match first
        .split_inclusive('\n')
        .next()
        .unwrap()
        .ends_with("\r\n")
    {
        true => "\r\n",
        false => "\n",
    }
}

/// All lines of HEAD and of the working tree, with `(before, after)` for those that changed: of
/// an old line whether the versions are without it, of a new one whether they have it.
fn all_lines<'a>(
    head: &'a str,
    work: &'a str,
    hunks: &[LineHunk],
    before: &Lines,
    after: &Lines,
) -> Vec<Line<'a>> {
    let head: Vec<_> = head.split_inclusive('\n').collect();
    let work: Vec<_> = work.split_inclusive('\n').collect();
    let mut lines = Vec::new();
    let same = |text: &&'a str| Line {
        text,
        before: true,
        after: true,
    };
    let mut at = 0;
    for LineHunk {
        before: old,
        after: new,
    } in hunks
    {
        lines.extend(head[at..old.start as usize].iter().map(same));
        at = old.end as usize;
        let (mut old, mut new) = (old.clone(), new.clone());
        while !old.is_empty() || !new.is_empty() {
            lines.extend(old.next().map(|n| n as usize).map(|n| Line {
                text: head[n],
                before: !before.old[n],
                after: !after.old[n],
            }));
            lines.extend(new.next().map(|n| n as usize).map(|n| Line {
                text: work[n],
                before: before.new[n],
                after: after.new[n],
            }));
        }
    }
    lines.extend(head[at..].iter().map(same));
    lines
}

/// Some of the changed lines.
fn some_lines(random: &mut Random, change: &Change) -> Lines {
    let mut lines = change.no_lines();
    let often = 1 + random.below(3);
    for hunk in change.hunks() {
        // as it is often done: all of a hunk, or a part from one line to another
        let kind = random.below(4);
        for n in hunk.before.clone() {
            lines.old[n as usize] = kind == 0 || (kind > 1 && random.below(4) < often);
        }
        for n in hunk.after.clone() {
            lines.new[n as usize] = kind == 0 || (kind > 1 && random.below(4) < often);
        }
    }
    lines
}

fn each(a: &Lines, b: &Lines, with: fn(bool, bool) -> bool) -> Lines {
    let each = |a: &[bool], b: &[bool]| a.iter().zip(b).map(|(a, b)| with(*a, *b)).collect();
    Lines {
        old: each(&a.old, &b.old),
        new: each(&a.new, &b.new),
    }
}

/// HEAD with some of the lines, as git makes it: `None` when that is HEAD.
type Patches = BTreeMap<String, (String, Option<String>, String)>;

/// More lines than [`random_text`], some of them long runs of the same.
fn long_text(random: &mut Random) -> String {
    let parts = 1 + random.below(6);
    (0..parts)
        .map(|part| {
            let mut text = random_text(random);
            if !text.is_empty() && !text.ends_with('\n') && part + 1 < parts {
                text.push('\n');
            }
            text
        })
        .collect()
}

/// One diff: what Vortex makes of it goes to `patches`, with the patch that git gets.
fn one(seed: u64, patches: &mut Patches) -> Result<(), String> {
    let mut random = Random::new(seed);
    let head = match random.below(8) {
        // a new file
        0 => String::new(),
        1..=3 => long_text(&mut random),
        _ => random_text(&mut random),
    };
    let work = match random.below(10) {
        // a deleted one
        0 => String::new(),
        1..=3 => changed(
            &changed(&changed(&head, &mut random), &mut random),
            &mut random,
        ),
        _ => changed(&head, &mut random),
    };
    let hunks = line_hunks(&head, &work);
    let nothing = Change::to_the_byte(&head, &head, &work, hunks.clone());
    let none = nothing.no_lines();
    let before = match random.below(3) {
        0 => none.clone(),
        _ => some_lines(&mut random, &nothing),
    };
    // the index to start with, as if git had staged those lines
    let index = nothing.stage(&before, Some(&none)).0;
    let lines = |before: &Lines, after: &Lines| {
        patch(
            &seed.to_string(),
            &all_lines(&head, &work, &hunks, before, after),
            eol(&head, &work),
        )
    };
    patches.insert(
        format!("{seed}-start"),
        (head.clone(), lines(&none, &before), index.clone()),
    );

    let change = Change::to_the_byte(&head, &index, &work, hunks.clone());
    let context = |what: &str, text: &str| {
        format!(
            "{what}: {text:?}\nhead {head:?}\nwork {work:?}\nindex {index:?}\nbefore {before:?}"
        )
    };
    // read from the texts, the index has lines that give the same text
    let read = change
        .staged(None)
        .ok_or_else(|| context("can't read", ""))?;
    if change.stage(&none, Some(&read)).0 != index {
        return Err(context("read", &format!("{read:?}")));
    }
    let staged = change.staged(Some(&before));
    if staged.as_ref() != Some(&before) {
        return Err(context("known", &format!("{staged:?}")));
    }

    let chosen = some_lines(&mut random, &change);
    let after = each(&before, &chosen, |has, chosen| has || chosen);
    let (with, has) = change.stage(&chosen, staged.as_ref());
    if has.as_ref() != Some(&after) {
        return Err(context("staged lines", &format!("{has:?}")));
    }
    patches.insert(
        format!("{seed}-stage"),
        (index.clone(), lines(&before, &after), with.clone()),
    );

    let without = each(&before, &chosen, |has, chosen| has && !chosen);
    let unstaged = change.unstage(&chosen, staged.as_ref()).0;
    patches.insert(
        format!("{seed}-unstage"),
        (index.clone(), lines(&before, &without), unstaged),
    );

    // the working tree is HEAD with all the changed lines
    let all = hunks.iter().fold(none.clone(), |all, hunk| {
        each(&all, &change.lines_of(hunk), |a, b| a || b)
    });
    let dropped = each(&chosen, &before, |chosen, staged| chosen && !staged);
    let kept = each(&all, &dropped, |all, dropped| all && !dropped);
    patches.insert(
        format!("{seed}-revert"),
        (
            work.clone(),
            lines(&all, &kept),
            change.revert(&chosen, staged.as_ref()),
        ),
    );

    // the same lines the other way
    let fresh = each(&chosen, &before, |chosen, staged| chosen && !staged);
    let (with, has) = change.stage(&fresh, staged.as_ref());
    let back = Change::to_the_byte(&head, &with, &work, hunks.clone());
    if back.unstage(&fresh, back.staged(has.as_ref()).as_ref()).0 != index {
        return Err(context("there and back", &with));
    }
    // and without what is known of the index, when its text says which lines it has
    if before == none
        && back.staged(None) == has
        && back.unstage(&fresh, back.staged(None).as_ref()).0 != index
    {
        return Err(context("there and back from the text", &with));
    }

    // an index with lines of its own: what isn't chosen stays
    let own = changed(&index, &mut random);
    let change = Change::to_the_byte(&head, &own, &work, hunks);
    let staged = change.staged(None);
    for (what, text, should) in [
        (
            "stage nothing",
            change.stage(&none, staged.as_ref()).0,
            &own,
        ),
        (
            "unstage nothing",
            change.unstage(&none, staged.as_ref()).0,
            &own,
        ),
        (
            "revert nothing",
            change.revert(&none, staged.as_ref()),
            &work,
        ),
    ] {
        if text != *should {
            return Err(format!("own {own:?}\n{}", context(what, &text)));
        }
    }
    let staged = change.staged(None);
    let _ = change.stage(&chosen, staged.as_ref());
    let _ = change.unstage(&chosen, staged.as_ref());
    let _ = change.revert(&chosen, staged.as_ref());
    Ok(())
}

fn git(dir: &Path, args: &[&str], input: &str) -> Result<String, String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_string();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    match out.status.success() {
        true => Ok(String::from_utf8(out.stdout).unwrap()),
        false => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
    }
}

/// What the index has after `git apply --cached` of all patches at once, in one repository.
fn compare(patches: &Patches) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"], "").unwrap();
    git(dir.path(), &["config", "core.autocrlf", "false"], "").unwrap();
    let mut all = String::new();
    for (name, (from, patch, _)) in patches {
        std::fs::write(dir.path().join(name), from).unwrap();
        if let Some(patch) = patch {
            let seed = name.split('-').next().unwrap();
            let named = |side: &str| patch_name(side, seed, name);
            let patch = patch.replacen(&named("a").0, &named("a").1, 2).replacen(
                &named("b").0,
                &named("b").1,
                2,
            );
            all += &patch;
        }
    }
    git(dir.path(), &["add", "-A"], "").unwrap();
    let apply = ["apply", "--cached", "--whitespace=nowarn", "-"];
    if !all.is_empty() {
        git(dir.path(), &apply, &all).map_err(|err| format!("git apply: {err}\n{all}"))?;
    }
    let texts: String = patches.keys().map(|name| format!("{name}\n")).collect();
    let should = git(dir.path(), &["ls-files", "-s"], "").unwrap();
    for (name, (.., is)) in patches {
        std::fs::write(dir.path().join(name), is).unwrap();
    }
    let is = git(dir.path(), &["hash-object", "--stdin-paths"], &texts).unwrap();
    let ids: BTreeMap<_, _> = should
        .lines()
        .map(|line| {
            let (info, name) = line.split_once('\t').unwrap();
            (name, info.split(' ').nth(1).unwrap())
        })
        .collect();
    for ((name, (from, patch, text)), id) in patches.iter().zip(is.lines()) {
        if ids.get(name.as_str()) != Some(&id) {
            let git = git(dir.path(), &["show", &format!(":{name}")], "");
            return Err(format!(
                "{name}: {text:?}\ngit {git:?}\nfrom {from:?}\npatch {}",
                patch.as_deref().unwrap_or("none")
            ));
        }
    }
    Ok(())
}

/// How a patch names its file, and how it should: they were made with the seed as the name.
fn patch_name(side: &str, seed: &str, name: &str) -> (String, String) {
    (format!(" {side}/{seed}"), format!(" {side}/{name}"))
}

fn batch(batch: u64) -> Result<(), String> {
    let mut patches = Patches::new();
    for seed in batch * BATCH..(batch + 1) * BATCH {
        one(seed, &mut patches).map_err(|err| format!("diff {seed}: {err}"))?;
    }
    compare(&patches)
}

#[test]
fn lines_are_staged_as_git_applies_them() {
    run("lines, by 50", 0..40, batch);
}

#[test]
#[ignore = "long: see docs/development/testing.md"]
fn lines_long() {
    run("lines, by 50", seeds(4_000), batch);
}

// -- with what git does to a file on its way to the index -----------------------------------

/// How a repository changes files on their way in and out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Conversion {
    None,
    /// `core.autocrlf`: CRLF on disk, LF in the index.
    AutoCrlf,
    /// `eol=crlf` in `.gitattributes`, the same.
    Attribute,
    /// A filter of the user's.
    Filter,
}

/// Lines of a file on disk, staged and unstaged through the index of a real repository: it is
/// what git makes of the patch, and the file isn't touched.
fn on_disk(seed: u64) -> Result<(), String> {
    let mut random = Random::new(seed);
    let conversion = *random.one(&[
        Conversion::None,
        Conversion::AutoCrlf,
        Conversion::Attribute,
        Conversion::Filter,
    ]);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    git(&root, &["init", "-q"], "").unwrap();
    let crlf = matches!(conversion, Conversion::AutoCrlf | Conversion::Attribute);
    match conversion {
        Conversion::None => (),
        Conversion::AutoCrlf => {
            git(&root, &["config", "core.autocrlf", "true"], "").unwrap();
        }
        Conversion::Attribute => {
            std::fs::write(root.join(".gitattributes"), "file text eol=crlf\n").unwrap();
        }
        Conversion::Filter => {
            std::fs::write(root.join(".gitattributes"), "file filter=upper\n").unwrap();
            for (key, command) in [("clean", "tr a-z A-Z"), ("smudge", "tr A-Z a-z")] {
                git(
                    &root,
                    &["config", &format!("filter.upper.{key}"), command],
                    "",
                )
                .unwrap();
            }
        }
    }
    let disk = |text: &str| match crlf {
        true => text.replace('\n', "\r\n"),
        false => text.to_string(),
    };
    let stored = |text: &str| match conversion {
        Conversion::Filter => text.to_uppercase(),
        _ => text.replace("\r\n", "\n"),
    };
    let head = long_text(&mut random).replace('\r', "");
    let work = changed(&head, &mut random);
    let file = root.join("file");
    // another file, so that there is a commit
    std::fs::write(root.join("other"), "x\n").unwrap();
    let new = random.below(4) == 0;
    let head = if new { String::new() } else { head };
    if !new {
        std::fs::write(&file, disk(&head)).unwrap();
    }
    git(&root, &["add", "-A"], "").unwrap();
    git_in(&root, &["commit", "-q", "-m", "x"]);
    std::fs::write(&file, disk(&work)).unwrap();

    let registry = DiffProviderRegistry::default();
    let read = || -> Result<String, String> {
        let index = registry
            .index_file(&file, true)
            .map_err(|err| format!("{err:#}"))?;
        Ok(String::from_utf8(index.unwrap_or_default()).unwrap())
    };
    let context =
        |what: &str| format!("{what} ({conversion:?}, new: {new})\nhead {head:?}\nwork {work:?}");
    let (head_text, work_text) = (disk(&head), disk(&work));
    let hunks = line_hunks(&head, &work);
    let none = Change::new(&head_text, &head_text, &work_text).no_lines();
    let mut has = none.clone();
    for step in 0..2 {
        let index = read()?;
        let change = Change::new(&head_text, &index, &work_text);
        if change.hunks() != hunks {
            return Err(context("other hunks"));
        }
        let chosen = some_lines(&mut random, &change);
        let after = each(&has, &chosen, |has, chosen| has || chosen);
        let patch = patch("file", &all_lines(&head, &work, &hunks, &has, &after), "\n");
        let staged = change.staged(Some(&has));
        let (with, now) = change.stage(&chosen, staged.as_ref());
        let blob = || git(&root, &["show", ":file"], "").unwrap_or_default();
        let before = blob();
        let set = |text: &str| {
            let set = registry.set_index_file(&file, Some(text.as_bytes()), true);
            set.map_err(|err| context(&format!("{err:#}")))
        };
        set(&with)?;
        let is = blob();
        // and git, from the same index
        set(&index)?;
        if blob() != before {
            return Err(context(&format!("written back at {step}: {before:?}")));
        }
        if let Some(patch) = patch {
            git(
                &root,
                &["apply", "--cached", "--whitespace=nowarn", "-"],
                &stored_patch(&patch, stored),
            )
            .map_err(|err| context(&format!("git apply: {err}\n{patch}")))?;
        }
        if blob() != is {
            return Err(context(&format!("step {step}: {is:?}\ngit {:?}", blob())));
        }
        if std::fs::read_to_string(&file).unwrap() != work_text {
            return Err(context("the file changed"));
        }
        has = now.ok_or_else(|| context("not HEAD with lines"))?;
    }
    Ok(())
}

/// The patch, with its lines as they are in the index.
fn stored_patch(patch: &str, stored: impl Fn(&str) -> String) -> String {
    let lines = patch.split_inclusive('\n').enumerate();
    let line = |(n, line): (usize, &str)| match n < 4 || line.starts_with('\\') {
        true => line.to_string(),
        false => stored(line),
    };
    lines.map(line).collect()
}

#[test]
fn lines_of_files_on_disk() {
    run("lines on disk", 0..24, on_disk);
}

#[test]
#[ignore = "long: see docs/development/testing.md"]
fn lines_of_files_on_disk_long() {
    run("lines on disk", seeds(1_000), on_disk);
}
