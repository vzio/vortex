//! A past version closed on purpose, while it is looked at, brings back the lists or the diff it
//! hid; left any other way, they are dropped for good (see docs/guide/git/past-versions.md).

use std::time::Duration;

use super::git_log::{id, on_screen, Repo, Session};
use vortex_term::commands::line_history::walks_running;

use super::line_history::wait_until;
use super::past_versions::{
    assert_open, focused, make_story, open_after, open_list, open_log, past_versions, picker_shown,
    said, state, to_row,
};

const COMMIT: &str = "Change three places";

/// The name of the past version `notes.txt` after [`COMMIT`].
fn after() -> String {
    format!("notes.txt @ {}", id(COMMIT))
}

/// Whether the focused buffer is a past version.
fn on_past(session: &Session) -> bool {
    let editor = &session.app.editor;
    editor
        .tree
        .try_get(editor.tree.focus)
        .is_some_and(|view| editor.documents[&view.doc].past().is_some())
}

/// Whether the focused window is the side-by-side diff, at the hunk `footer`.
fn diff_shown(session: &Session, footer: &str) -> bool {
    on_screen(&session.rows(), footer)
}

/// Opens the commit log, if no picker is on the screen, over a buffer of `notes.txt`.
async fn open_the_log(session: &mut Session) {
    if !picker_shown(session) {
        session.keys(":o notes.txt<ret><space>l").await;
        session
            .wait_for_screen("the log", |rows| on_screen(rows, "Add the files"))
            .await;
    }
}

/// Opens the commit log again, if no picker is on the screen, and then the past version `after()`
/// from the list of the changes of [`COMMIT`].
async fn open_past(session: &mut Session) {
    open_the_log(session).await;
    open_after(session, COMMIT).await;
    assert_open(
        session,
        &after(),
        &super::past_versions::lines24_changed(),
        3,
    );
    assert!(on_past(session));
}

/// The commit log over a buffer of `notes.txt`: there is another buffer to go to.
async fn open_log_over_work() -> Session {
    let mut session = open_log().await;
    // (the tests over it send many keys)
    session.from_here = true;
    session.keys("<esc>:o notes.txt<ret>").await;
    assert!(!picker_shown(&session));
    assert_eq!(focused(&session.app.editor).0, "notes.txt");
    session
}

/// Nothing is over the buffer in front of the user, and it isn't the past version.
fn assert_dropped(session: &Session, what: &str) {
    assert!(!picker_shown(session), "{what}: {:#?}", session.rows());
    assert!(
        !on_past(session),
        "{what}: {:?}",
        focused(&session.app.editor)
    );
}

// -- it comes back --------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn every_way_of_closing_it_on_purpose_brings_the_list_back() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "every_way_of_closing_it_on_purpose_brings_the_list_back",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log().await;
    open_list(&mut session, COMMIT).await;
    let list = state(&session);
    for close in ["q", ":q<ret>", ":q!<ret>", ":bc<ret>", ":bc!<ret>"] {
        to_row(&mut session, "notes.txt:11-12").await;
        session.keys("<gt>").await;
        assert_open(
            &session,
            &after(),
            &super::past_versions::lines24_changed(),
            11,
        );
        session.keys(close).await;
        assert!(picker_shown(&session), "{close}: {:#?}", session.rows());
        assert_eq!(state(&session).0, list.0, "{close}");
        assert_eq!(past_versions(&session.app.editor), 0, "{close}");
        assert!(!on_past(&session), "{close}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_way_of_closing_it_on_purpose_brings_the_diff_back() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "every_way_of_closing_it_on_purpose_brings_the_diff_back",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log().await;
    open_list(&mut session, COMMIT).await;
    let list = state(&session);
    to_row(&mut session, "notes.txt:23").await;
    let list = (list.0, session.selected_row(), list.2);
    session.keys("<ret>").await;
    session.wait_for_hunk_footer("hunk 3/3").await;
    for close in ["q", ":q<ret>", ":q!<ret>", ":bc<ret>", ":bc!<ret>"] {
        for open in ["<lt>", "<gt>"] {
            session.keys(open).await;
            assert!(on_past(&session), "{close}");
            // the diff is aside, and the list under it too
            assert!(!diff_shown(&session, "hunk 3/3"), "{close}");
            assert!(!picker_shown(&session), "{close}");
            session.keys(close).await;
            session.wait_for_hunk_footer("hunk 3/3").await;
            assert!(!on_past(&session), "{close} {open}");
            assert_eq!(past_versions(&session.app.editor), 0, "{close} {open}");
        }
    }
    // and the diff closes to the list it came from
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(state(&session), list);
}

// -- left for good --------------------------------------------------------------------------

/// Closes the lists with Escape, as many as there are.
async fn close_the_lists(session: &mut Session) {
    for _ in 0..4 {
        if !picker_shown(session) {
            return;
        }
        session.keys("<esc>").await;
    }
    panic!("a picker stays: {:#?}", session.rows());
}

/// Goes back to the past version with `:bn`.
async fn back_to_the_past_version(session: &mut Session) {
    for _ in 0..6 {
        if on_past(session) {
            return;
        }
        session.keys(":bn<ret>").await;
    }
    panic!("no past version: {:#?}", session.rows());
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_to_another_buffer_drops_the_list_for_good() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "switching_to_another_buffer_drops_the_list_for_good",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    // `<space>b`, down and Enter: the picker's first row is the current buffer
    for switch in [
        "ga",
        ":bn<ret>",
        ":bp<ret>",
        "<space>b<down><ret>",
        ":o new.txt<ret>",
    ] {
        open_past(&mut session).await;
        let name = after();
        if switch.starts_with("<space>b") {
            // the buffer picker lists it by its name, not as a scratch buffer
            session.keys("<space>b").await;
            assert!(
                session.rows().iter().any(|row| row.contains(&name)),
                "{name}: {:#?}",
                session.rows()
            );
            session.keys("<down><ret>").await;
        } else {
            session.keys(switch).await;
        }
        assert_dropped(&session, switch);
        // the past version is still a buffer
        assert_eq!(past_versions(&session.app.editor), 1, "{switch}");
        // some work on the other buffer: nothing is over it
        session.keys("jjgg").await;
        session.keys("xx<esc>").await;
        assert_dropped(&session, switch);

        // coming back to it, `q` closes it and brings nothing back
        back_to_the_past_version(&mut session).await;
        assert_eq!(focused(&session.app.editor).0, name, "{switch}");
        assert!(!picker_shown(&session), "{switch}: {:#?}", session.rows());
        session.keys("q").await;
        assert_dropped(&session, switch);
        assert_eq!(past_versions(&session.app.editor), 0, "{switch}");
        // (the buffer picker's rows have no other buffer to wait for)
        close_the_lists(&mut session).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_it_any_other_way_drops_the_list() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "closing_it_any_other_way_drops_the_list",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    // from another buffer: `:bco` and `:bca` close it, they come after `:o` and `ga`
    for (switch, close) in [
        ("ga", ":bco<ret>"),
        ("ga", ":bco!<ret>"),
        (":o notes.txt<ret>", ":bco<ret>"),
        ("ga", ":bca<ret>"),
        ("ga", ":bca!<ret>"),
        (":o new.txt<ret>", ":bca<ret>"),
    ] {
        open_past(&mut session).await;
        session.keys(switch).await;
        assert_dropped(&session, switch);
        session.keys("jj").await;
        session.keys(close).await;
        assert_dropped(&session, close);
        assert_eq!(past_versions(&session.app.editor), 0, "{switch} {close}");
        session.keys("gg").await;
        assert_dropped(&session, close);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn close_all_while_looking_at_it_brings_nothing_back() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "close_all_while_looking_at_it_brings_nothing_back",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    for close in [":bca<ret>", ":bca!<ret>", ":bco<ret>", ":bco!<ret>"] {
        open_past(&mut session).await;
        session.keys(close).await;
        // `:bco` keeps the focused buffer: the past version stays, and its list is still aside
        if close.starts_with(":bco") {
            assert!(on_past(&session), "{close}");
            assert!(!picker_shown(&session), "{close}");
            session.keys("q").await;
            assert!(picker_shown(&session), "{close}: {:#?}", session.rows());
            close_the_lists(&mut session).await;
        } else {
            assert_dropped(&session, close);
            assert_eq!(past_versions(&session.app.editor), 0, "{close}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_diff_is_dropped_the_same_way() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "the_diff_is_dropped_the_same_way",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    // (what leaves it, whether to look at it again, what closes it)
    for (switch, look, close) in [
        ("ga", true, "q"),
        (":bn<ret>", false, ":bco<ret>"),
        (":o new.txt<ret>", false, ":bca<ret>"),
        ("ga", true, ":bca<ret>"),
    ] {
        open_the_log(&mut session).await;
        open_list(&mut session, COMMIT).await;
        to_row(&mut session, "notes.txt:23").await;
        session.keys("<ret>").await;
        session.wait_for_hunk_footer("hunk 3/3").await;
        session.keys("<gt>").await;
        assert!(on_past(&session), "{switch}");
        session.keys(switch).await;
        assert!(!on_past(&session), "{switch}");
        assert!(!diff_shown(&session, "hunk"), "{switch}");
        assert!(!picker_shown(&session), "{switch}");
        if look {
            back_to_the_past_version(&mut session).await;
        }
        session.keys(close).await;
        assert!(!diff_shown(&session, "hunk"), "{switch} {close}");
        assert!(!picker_shown(&session), "{switch} {close}");
        assert_eq!(past_versions(&session.app.editor), 0, "{switch} {close}");
        assert!(!on_past(&session), "{switch} {close}");
    }
}

// -- windows --------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_window_still_showing_it_keeps_the_list_waiting() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_window_still_showing_it_keeps_the_list_waiting",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;

    // a split, and the other window takes another buffer: it is still in the first window
    open_past(&mut session).await;
    session.keys("<C-w>v:o new.txt<ret>").await;
    assert_eq!(focused(&session.app.editor).0, "new.txt");
    assert!(!picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 1);
    session.keys("<C-w>w").await;
    assert!(on_past(&session));
    assert!(!picker_shown(&session));
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
    close_the_lists(&mut session).await;

    // a split of the past version, one of the two windows closed: the other one shows it
    open_past(&mut session).await;
    session.keys("<C-w>v").await;
    assert!(on_past(&session));
    session.keys("<C-w>q").await;
    assert!(on_past(&session));
    assert!(!picker_shown(&session));
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
    close_the_lists(&mut session).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_last_window_of_it_drops_the_list() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "closing_the_last_window_of_it_drops_the_list",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    // `<C-w>q` on its window, `<C-w>o` from the other window
    for (split, close) in [
        ("<C-w>v:o new.txt<ret><C-w>w", "<C-w>q"),
        ("<C-w>v:o new.txt<ret>", "<C-w>o"),
    ] {
        open_past(&mut session).await;
        session.keys(split).await;
        assert!(!picker_shown(&session), "{split}");
        session.keys(close).await;
        assert!(!picker_shown(&session), "{close}: {:#?}", session.rows());
        assert!(!on_past(&session), "{close}");
        // it is still a buffer
        assert_eq!(past_versions(&session.app.editor), 1, "{close}");
        session.keys("jj").await;
        assert!(!picker_shown(&session), "{close}");

        // and closing it later brings nothing back
        back_to_the_past_version(&mut session).await;
        assert!(!picker_shown(&session), "{close}");
        session.keys("q").await;
        assert!(!picker_shown(&session), "{close}: {:#?}", session.rows());
        assert!(!on_past(&session), "{close}");
        assert_eq!(past_versions(&session.app.editor), 0, "{close}");
        // (back to one window)
        session.keys("<C-w>o").await;
    }
}

// -- quitting -------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn quitting_closes_it_cleanly_and_q_on_the_only_window_does_not_quit() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "quitting_closes_it_cleanly_and_q_on_the_only_window_does_not_quit",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    // the only window: `:q` closes the past version, it doesn't quit, the list is back
    for close in [":q<ret>", ":q!<ret>", "q"] {
        open_past(&mut session).await;
        assert!(!session.quits_on(close).await, "{close}");
        assert!(picker_shown(&session), "{close}: {:#?}", session.rows());
        assert_eq!(past_versions(&session.app.editor), 0, "{close}");
        close_the_lists(&mut session).await;
    }

    // with a past version open and its lists aside, `:qa!` quits
    open_past(&mut session).await;
    assert!(session.quits_on(":qa!<ret>").await);
    let errors = session.app.close().await;
    assert!(errors.is_empty(), "{errors:?}");
}

// -- stacking -------------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_past_version_of_a_diff_of_a_list_closes_back_step_by_step() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_past_version_of_a_diff_of_a_list_closes_back_step_by_step",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log().await;
    open_list(&mut session, COMMIT).await;
    to_row(&mut session, "notes.txt:23").await;
    let list = state(&session);
    for (past, diff) in [
        ("q", "q"),
        (":q<ret>", "q"),
        (":q!<ret>", "q"),
        (":bc<ret>", "q"),
    ] {
        session.keys("<ret>").await;
        session.wait_for_hunk_footer("hunk 3/3").await;
        session.keys("<gt>").await;
        assert!(on_past(&session), "{past}");
        // the past version closes to the diff, not to the list
        session.keys(past).await;
        session.wait_for_hunk_footer("hunk 3/3").await;
        assert!(!picker_shown(&session), "{past}: {:#?}", session.rows());
        assert_eq!(past_versions(&session.app.editor), 0, "{past}");
        // and the diff to the list
        session.keys(diff).await;
        assert!(picker_shown(&session), "{past} {diff}");
        assert!(!diff_shown(&session, "hunk 3/3"), "{past} {diff}");
        assert_eq!(state(&session), list, "{past} {diff}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_past_version_replaced_by_another_in_its_window_was_left() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_past_version_replaced_by_another_in_its_window_was_left",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    open_past(&mut session).await;
    let a = after();

    // the commit log again, over A: a list of another commit gives B in the same window, so no
    // window shows A any more. That is the rule: a past version another one took the window of
    // was left, and what it hid is dropped (what B hid is the second log, which comes back)
    session.keys("<space>l").await;
    session
        .wait_for_screen("the log", |rows| on_screen(rows, "Add the files"))
        .await;
    open_list(&mut session, "Greet by name").await;
    session.keys("<gt>").await;
    let (b, ..) = focused(&session.app.editor);
    assert!(b.starts_with("extra.rs @ "), "{b}");
    assert_eq!(past_versions(&session.app.editor), 2);
    assert!(!picker_shown(&session), "{:#?}", session.rows());

    // `q` on B: its lists, the second log, come back
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 1);
    close_the_lists(&mut session).await;

    // A is the buffer again, or the one before it: closing it brings nothing back
    back_to_the_past_version(&mut session).await;
    assert_eq!(focused(&session.app.editor).0, a);
    session.keys("q").await;
    assert!(!picker_shown(&session), "{:#?}", session.rows());
    assert_eq!(past_versions(&session.app.editor), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_past_version_has_no_history_and_keeps_its_lists_aside() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_past_version_has_no_history_and_keeps_its_lists_aside",
        make_story,
    ) else {
        return;
    };
    let mut session = open_log_over_work().await;
    open_past(&mut session).await;
    // a past version has no file: the line history and the file history say so
    for keys in ["<space>L", "%<space>L", ":line-history<ret>"] {
        session.app.editor.clear_status();
        session.keys(keys).await;
        session.run_for(std::time::Duration::from_millis(300)).await;
        let (message, error) = said(&session.app);
        assert!(error, "{keys}: {message:?}");
        assert_eq!(
            message.trim_start_matches("'line-history': "),
            "The buffer has no file: line history needs one in a git repository",
            "{keys}"
        );
        assert!(!picker_shown(&session), "{keys}: {:#?}", session.rows());
        assert_eq!(focused(&session.app.editor).0, after(), "{keys}");
        assert_eq!(past_versions(&session.app.editor), 1, "{keys}");
    }
    // the lists are still aside
    session.keys("q").await;
    assert!(picker_shown(&session), "{:#?}", session.rows());
}

// -- background work ------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn dropping_a_history_stops_its_walk() {
    let repo = super::line_history::big(20_000, 50);
    let tracked = repo.tracked.clone();
    // the file history (`%` then `<space>L`), and `ga` from the past version. (The line history of
    // line 1 can't be seen like this: it only opens a past version once its walk has ended.)
    for (select, leave) in [("%", "ga")] {
        let mut session = super::line_history::open_file(&tracked, 1);
        session.keys(select).await;
        session.send("<space>L");
        wait_until(
            &mut session,
            "the walk to run",
            Duration::from_secs(20),
            |s| walks_running(&s.app.editor, &tracked) == 1,
        )
        .await;
        // the newest commit is listed while it goes on: a past version of it
        wait_until(&mut session, "a row", Duration::from_secs(20), |s| {
            picker_shown(s) && !s.list().is_empty()
        })
        .await;
        session.send("<gt>");
        // (the walk goes on while it opens: the slices are long enough for it to finish opening)
        let mut walking = false;
        for _ in 0..400 {
            session.pump(Duration::from_millis(50)).await;
            if on_past(&session) {
                walking = walks_running(&session.app.editor, &tracked) == 1;
                break;
            }
        }
        assert!(on_past(&session), "{select}: {:#?}", session.rows());
        assert!(
            walking,
            "{select}: the walk ended before the test could look"
        );
        assert!(!picker_shown(&session), "{select}: {:#?}", session.rows());
        // the history is only set aside: its walk goes on
        assert_eq!(
            walks_running(&session.app.editor, &tracked),
            1,
            "{select}: ended too early"
        );

        // another buffer takes the window: the history is dropped, its walk stops
        session.send(leave);
        wait_until(
            &mut session,
            "the walk to stop",
            Duration::from_secs(2),
            |s| !on_past(s) && walks_running(&s.app.editor, &tracked) == 0,
        )
        .await;
        assert!(!picker_shown(&session), "{select}: {:#?}", session.rows());
        session.pump(Duration::from_millis(200)).await;
        assert!(!picker_shown(&session), "{select}");
        assert_eq!(past_versions(&session.app.editor), 1, "{select}");
    }
}
