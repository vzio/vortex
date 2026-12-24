//! Tests of the popup with a commit's message (`m`): over the commit log, over the list of a
//! commit's changes and over its diff. See [`Repo::enter_with`] for how they run.

use std::path::{Path, PathBuf};

use termina::event::{Event, Modifiers, MouseEvent, MouseEventKind};

use super::git_log::{full_id, git, id, on_screen, status, Repo, Session};

/// Three commits, newest first: a plain one, one that someone else wrote with a long message,
/// and the first.
fn repository(parent: &Path) -> PathBuf {
    let work = parent.join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, "", &["init", "-q"]);
    let commit = |file: &str, minute: u32, args: &[&str]| {
        std::fs::write(work.join(file), format!("{file}\n")).unwrap();
        let date = format!("2024-03-01T12:{minute:02}:00+01:00");
        git(&work, &date, &["add", "-A"]);
        let args: Vec<&str> = ["commit", "-q"].iter().chain(args).copied().collect();
        git(&work, &date, &args);
    };
    commit("first.txt", 1, &["-m", "Initial commit"]);
    let first = git(&work, "", &["rev-parse", "HEAD"]);
    let mut message = format!(
        "Explain at length\n\nSee https://example.com/issues/1, after {}.\n\
         Not a commit: deadbeefdead.\n\n",
        &first[..12]
    );
    for line in 1..=200 {
        message.push_str(&format!("line number {line}\n"));
    }
    commit(
        "long.txt",
        2,
        &["--author", "Ann Other <ann@example.com>", "-m", &message],
    );
    commit("plain.txt", 3, &["-m", "A plain change"]);
    work
}

fn enter(test: &str) -> Option<PathBuf> {
    Repo::enter_with(module_path!(), test, repository)
}

impl Session {
    async fn shows(&mut self, text: &str) {
        self.wait_for_screen(text, |rows| on_screen(rows, text))
            .await;
    }

    fn has(&self, text: &str) -> bool {
        on_screen(&self.rows(), text)
    }

    /// The popup: what is inside of its box, row by row.
    fn popup(&self) -> String {
        let rows: Vec<Vec<char>> = self.rows().iter().map(|r| r.chars().collect()).collect();
        // its box is the one whose top right corner is the screen's last column
        let (top, left) = rows
            .iter()
            .enumerate()
            .find_map(|(y, row)| {
                let left = row.iter().rposition(|&c| c == '┌')?;
                (row.last() == Some(&'┐')).then_some((y, left))
            })
            .unwrap_or_else(|| panic!("no popup:\n{:#?}", self.rows()));
        rows[top..]
            .iter()
            .map(|row| row[left..].iter().collect::<String>())
            .take_while(|row| !row.starts_with('└'))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn yanked(&self) -> String {
        self.app
            .editor
            .registers
            .read('+', &self.app.editor)
            .and_then(|mut values| values.next().map(|v| v.to_string()))
            .unwrap_or_default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_popup_follows_the_cursor_of_the_log() {
    let Some(_) = enter("the_popup_follows_the_cursor_of_the_log") else {
        return;
    };
    let mut session = Session::open_log().await;
    session.keys("m").await;
    session
        .shows("Author     Jane Doe <jane@example.com>")
        .await;
    let popup = session.popup();
    assert!(popup.contains(&full_id("A plain change")), "{popup}");
    assert!(
        popup.contains(&format!(" {} ", id("A plain change"))),
        "{popup}"
    );
    assert!(
        popup.contains("Date       2024-03-01 12:03 +0100"),
        "{popup}"
    );
    // the committer is the author
    assert!(!popup.contains("Committer"), "{popup}");
    assert!(popup.contains("Parents    "), "{popup}");

    session.keys("j").await;
    session
        .shows("Author     Ann Other <ann@example.com>")
        .await;
    let popup = session.popup();
    assert!(popup.contains("Committer  Jane Doe"), "{popup}");
    assert!(
        popup.contains("Committed  2024-03-01 12:02 +0100"),
        "{popup}"
    );
    assert!(popup.contains("Explain at length"), "{popup}");

    // the uncommitted changes, two rows above
    session.keys("kk").await;
    session.shows("Not committed yet").await;
    session.keys("y").await;
    assert_eq!(status(&session.app), "These changes aren't committed yet");
    session.keys("j").await;
    session.shows("A plain change").await;

    // `esc` closes the popup alone, `m` opens and closes it
    session.keys("<esc>").await;
    assert!(!session.has("Author     "));
    assert!(session.has("Initial commit"));
    session.keys("m").await;
    session.shows("Author     ").await;
    session.keys("m").await;
    assert!(!session.has("Author     "));
    assert!(session.has("Initial commit"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_message_scrolls_and_its_links_and_hashes_are_yanked() {
    let Some(_) = enter("a_long_message_scrolls_and_its_links_and_hashes_are_yanked") else {
        return;
    };
    let mut session = Session::open_log().await;
    session.keys("jm").await;
    session.shows("Explain at length").await;
    assert!(!session.has("line number 200"));
    assert!(session.has(" 1-"), "how far it is scrolled");
    for _ in 0..6 {
        session.keys("<C-d>").await;
    }
    assert!(session.has("line number 200"));
    assert!(!session.has("Explain at length"));
    for _ in 0..6 {
        session.keys("<C-u>").await;
    }
    assert!(session.has("Explain at length"));
    // the wheel over it
    let wheel = Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 100,
        row: 10,
        modifiers: Modifiers::NONE,
    });
    session.tx.send(Ok(wheel)).unwrap();
    session.keys("").await;
    // (three rows down)
    assert!(!session.popup().contains("Author     "));
    assert!(session.has(" 4-"));
    session.keys("<C-u>").await;

    let long = full_id("Explain at length");
    session.keys("y").await;
    assert_eq!(session.yanked(), long);
    assert_eq!(status(&session.app), format!("yanked {long}"));
    // the hash, the parent, the link, the hash in the message: nothing else
    let first = full_id("Initial commit");
    let link = "https://example.com/issues/1";
    for expected in [&long, &first, link, &first, &long] {
        session.keys("<tab>y").await;
        assert_eq!(session.yanked(), *expected);
    }
    // back over the start, to the last one
    session.keys("<S-tab><S-tab>y").await;
    assert_eq!(session.yanked(), link);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_key_closes_the_popup_and_reaches_the_log() {
    let Some(_) = enter("another_key_closes_the_popup_and_reaches_the_log") else {
        return;
    };
    let mut session = Session::open_log().await;
    session.keys("m").await;
    session.shows("Author     ").await;
    // `s` filters the log
    session.keys("s").await;
    assert!(!session.has("Author     "));
    session.keys("Explain").await;
    session
        .wait_for_screen("the filtered log", |rows| {
            !on_screen(rows, "Initial commit")
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_and_the_diff_of_a_commit_show_its_message() {
    let Some(_) = enter("the_list_and_the_diff_of_a_commit_show_its_message") else {
        return;
    };
    let mut session = Session::open_log().await;
    session.keys("j<ret>").await;
    session.shows("long.txt").await;
    session.keys("m").await;
    session.shows("Explain at length").await;
    session.keys("<esc>").await;
    assert!(!session.has("Author     "));
    assert!(session.has("long.txt"));

    session.keys("<ret>").await;
    session
        .wait_for_screen("the diff", |rows| !on_screen(rows, "┌"))
        .await;
    session.keys("m").await;
    session.shows("Author     Ann Other").await;
    session.keys("q").await;
    assert!(!session.has("Author     "));
    assert!(session.has("long.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_range_of_commits_has_no_message() {
    let Some(_) = enter("a_range_of_commits_has_no_message") else {
        return;
    };
    let mut session = Session::open_log().await;
    session.keys("vj<ret>").await;
    session.shows("long.txt").await;
    session.keys("m").await;
    assert_eq!(
        status(&session.app),
        "A range of commits has no one message"
    );
    assert!(!session.has("Author     "));
    session.keys("<ret>").await;
    session
        .wait_for_screen("the diff", |rows| !on_screen(rows, "┌"))
        .await;
    session.app.editor.clear_status();
    session.keys("m").await;
    assert_eq!(
        status(&session.app),
        "A range of commits has no one message"
    );
    assert!(!session.has("Author     "));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_diff_of_uncommitted_changes_has_no_message() {
    let Some(work) = enter("the_diff_of_uncommitted_changes_has_no_message") else {
        return;
    };
    std::fs::write(work.join("first.txt"), "changed\n").unwrap();
    let mut session = Session::open_log_on_uncommitted().await;
    session.keys("<ret>").await;
    session.shows("first.txt").await;
    session.keys("<ret>").await;
    session
        .wait_for_screen("the diff", |rows| !on_screen(rows, "┌"))
        .await;
    session.keys("m").await;
    assert_eq!(status(&session.app), "These changes aren't committed yet");
}
