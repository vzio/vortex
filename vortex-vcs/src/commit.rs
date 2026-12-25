/// A commit, as listed by the commit log picker.
#[derive(Clone)]
pub struct CommitInfo {
    /// Full hex id.
    pub id: String,
    /// The id abbreviated as git does (`core.abbrev`, 7 characters at least), unique in the
    /// repository.
    pub short_id: String,
    /// First line of the message.
    pub summary: String,
    pub author: String,
    /// Author date, `YYYY-MM-DD`.
    pub date: String,
}

impl CommitInfo {
    /// The same commit where it is the oldest of a range, for comparing the range with parent
    /// `number` of it, from 1: `id^2` for a merge's second one, which whatever takes the oldest
    /// commit of a range understands. The first parent is what it is compared with anyway.
    pub fn against_parent(&self, number: usize) -> Self {
        let suffix = match number {
            0 | 1 => String::new(),
            number => format!("^{number}"),
        };
        let with = |id: &str| format!("{}{suffix}", id.split('^').next().unwrap_or_default());
        Self {
            id: with(&self.id),
            short_id: with(&self.short_id),
            ..self.clone()
        }
    }

    /// The number of the parent it is compared with, from 1.
    pub fn parent_number(&self) -> usize {
        let number = self.id.split_once('^').map(|(_, number)| number.parse());
        number.and_then(Result::ok).unwrap_or(1)
    }

    /// The parent it is compared with, as git takes it: `id^`, `id^2`.
    pub fn parent_id(&self) -> String {
        parent_of(&self.id)
    }

    /// [`Self::parent_id`] with the short id.
    pub fn parent_label(&self) -> String {
        parent_of(&self.short_id)
    }
}

fn parent_of(id: &str) -> String {
    match id.contains('^') {
        true => id.to_string(),
        false => format!("{id}^"),
    }
}

/// A row of the commit log: a commit, or the divider that starts a section of the log (the
/// commits of a branch).
#[derive(Clone)]
pub enum LogEntry {
    /// The divider of the section that follows.
    Divider(Divider),
    Commit(CommitInfo),
}

/// The divider that starts a section of the commit log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divider {
    /// The name of the section: `main (unpushed)`, `origin/main`...
    pub label: String,
    /// Whether the section's commits are on no remote: the commits of the current branch that
    /// its upstream doesn't have, or all of those not on the base branch when it has no upstream.
    pub unpushed: bool,
}

/// A whole commit, see [`crate::DiffProviderRegistry::commit_details`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetails {
    /// Full hex id.
    pub id: String,
    /// The id abbreviated as [`CommitInfo::short_id`].
    pub short_id: String,
    pub author: Person,
    /// `2026-12-01 14:03 +0100`.
    pub author_date: String,
    pub committer: Person,
    pub commit_date: String,
    /// The full and short ids of the parents.
    pub parents: Vec<(String, String)>,
    /// The message as written, without the line breaks at its end.
    pub message: String,
    /// The words of the message that are hashes of commits of the repository.
    pub mentioned: Vec<Mention>,
}

/// The author or the committer of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub email: String,
}

/// A hash in a commit's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    /// As the message has it.
    pub word: String,
    /// The commit's full hex id.
    pub id: String,
}

/// A branch, tag or commit whose log is asked for: what it was called, and the id of the commit
/// it stood for (see [`crate::DiffProviderRegistry::resolve_rev`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRev {
    pub name: String,
    pub id: String,
}

/// A branch or a tag, by the short name it is asked for by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
}
