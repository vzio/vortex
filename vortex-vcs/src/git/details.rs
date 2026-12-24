//! The whole of a commit: who wrote and committed it, its parents and its message.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use gix::bstr::ByteSlice;
use gix::{ObjectId, Repository};
use vortex_core::encoding::Encoding;

use super::open_repo;
use crate::commit::{CommitDetails, Mention, Person};

/// `2026-12-01 14:03 +0100`: the time in its own timezone.
const DATE: gix::date::time::CustomFormat = gix::date::time::CustomFormat::new("%Y-%m-%d %H:%M %z");

/// The lengths of the hashes looked for in a message.
const HASH_LENGTHS: std::ops::RangeInclusive<usize> = 7..=40;

/// The commit `id` (its full hex id) of the repository `cwd` is in. Looks the hashes of its
/// message up too: not for the main thread.
pub fn commit_details(cwd: &Path, trust_full: bool, id: &str) -> Result<CommitDetails> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let commit = repo.find_commit(ObjectId::from_hex(id.as_bytes())?)?;
    let decoded = commit.decode()?;
    let encoding = decoded
        .encoding
        .and_then(|label| Encoding::for_label(label));
    let text = |bytes: &[u8]| match encoding {
        Some(encoding) => encoding.decode(bytes).0.into_owned(),
        None => bytes.to_str_lossy().into_owned(),
    };
    let person = |signature: gix::actor::SignatureRef<'_>| {
        let date = signature.time().map(|time| time.format_or_unix(DATE));
        let person = Person {
            name: text(signature.name),
            email: text(signature.email),
        };
        anyhow::Ok((person, date?))
    };
    let (author, author_date) = person(commit.author()?)?;
    let (committer, commit_date) = person(commit.committer()?)?;
    let parents = commit
        .parent_ids()
        .map(|parent| (parent.to_string(), short(&repo, parent.detach())))
        .collect();
    let message = text(decoded.message).trim_end().to_string();
    let mentioned = mentioned(&repo, &message);
    Ok(CommitDetails {
        id: commit.id.to_string(),
        short_id: short(&repo, commit.id),
        author,
        author_date,
        committer,
        commit_date,
        parents,
        message,
        mentioned,
    })
}

/// The id as git abbreviates it (`core.abbrev`), unique in the repository.
fn short(repo: &Repository, id: ObjectId) -> String {
    use gix::prelude::ObjectIdExt;
    id.attach(repo).shorten().map_or_else(
        |_| id.to_hex_with_len(7).to_string(),
        |short| short.to_string(),
    )
}

/// The words of `message` that are the hash of a commit of the repository, or the start of only
/// one.
fn mentioned(repo: &Repository, message: &str) -> Vec<Mention> {
    let mut seen = HashSet::new();
    message
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| {
            HASH_LENGTHS.contains(&word.len()) && word.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .filter(|word| seen.insert(*word))
        .filter_map(|word| {
            let prefix = gix::hash::Prefix::from_hex(word).ok()?;
            let id = repo.objects.lookup_prefix(prefix, None).ok()??.ok()?;
            (repo.find_header(id).ok()?.kind() == gix::object::Kind::Commit).then(|| Mention {
                word: word.to_string(),
                id: id.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test::{create_commit_with_message, empty_git_repo, exec_git_args};

    fn head(repo: &Path) -> String {
        crate::git::head_id(repo, true).unwrap()
    }

    #[test]
    fn a_commit_has_its_people_its_dates_and_its_message() {
        let repo = empty_git_repo();
        std::fs::write(repo.path().join("a"), "a\n").unwrap();
        create_commit_with_message(repo.path(), true, "Title\n\nOne\nTwo\n\n\n");
        let details = commit_details(repo.path(), true, &head(repo.path())).unwrap();
        assert_eq!(details.message, "Title\n\nOne\nTwo");
        assert_eq!(details.author.name, "author");
        assert_eq!(details.author.email, "author@example.com");
        assert_eq!(details.author_date, "2000-01-01 00:00 +0000");
        assert_eq!(details.committer.name, "committer");
        assert_eq!(details.commit_date, "2000-01-02 00:00 +0000");
        assert!(details.id.starts_with(&details.short_id));
        assert!(details.parents.is_empty());
        assert!(details.mentioned.is_empty());
    }

    #[test]
    fn only_the_hashes_of_commits_are_mentioned() {
        let repo = empty_git_repo();
        std::fs::write(repo.path().join("a"), "a\n").unwrap();
        create_commit_with_message(repo.path(), true, "first");
        let first = head(repo.path());
        let tree = first_tree(repo.path());
        let message = format!(
            "second\n\nAfter {short} (deadbeef1234, {tree}, x{first}), {first}.",
            short = &first[..10],
        );
        exec_git_args(&["commit", "--allow-empty", "-m", &message], repo.path());
        let details = commit_details(repo.path(), true, &head(repo.path())).unwrap();
        let words: Vec<_> = details.mentioned.iter().map(|m| m.word.as_str()).collect();
        assert_eq!(words, [&first[..10], first.as_str()]);
        assert!(details.mentioned.iter().all(|m| m.id == first));
        assert_eq!(details.parents.len(), 1);
        assert_eq!(details.parents[0].0, first);
    }

    fn first_tree(repo: &Path) -> String {
        let repo = open_repo(repo, true).unwrap().to_thread_local();
        let tree = repo.head_commit().unwrap().tree_id().unwrap();
        tree.to_string()
    }

    #[test]
    fn a_message_in_another_encoding_is_read_in_it() {
        let repo = empty_git_repo();
        std::fs::write(repo.path().join("a"), "a\n").unwrap();
        std::fs::write(repo.path().join("message"), b"Caf\xe9\n").unwrap();
        exec_git_args(&["add", "a"], repo.path());
        exec_git_args(
            &[
                "-c",
                "i18n.commitEncoding=ISO-8859-1",
                "commit",
                "-F",
                "message",
            ],
            repo.path(),
        );
        let details = commit_details(repo.path(), true, &head(repo.path())).unwrap();
        assert_eq!(details.message, "Café");
    }
}
