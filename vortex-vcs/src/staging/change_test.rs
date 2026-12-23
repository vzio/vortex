use super::*;

/// The lines of these numbers, of HEAD and of the working tree.
fn chosen(change: &Change, old: &[usize], new: &[usize]) -> Lines {
    let mut lines = change.no_lines();
    old.iter().for_each(|line| lines.old[*line] = true);
    new.iter().for_each(|line| lines.new[*line] = true);
    lines
}

fn stage(texts: [&str; 3], old: &[usize], new: &[usize]) -> String {
    let change = Change::new(texts[0], texts[1], texts[2]);
    let lines = chosen(&change, old, new);
    change.stage(&lines, change.staged(None).as_ref()).0
}

fn unstage(texts: [&str; 3], old: &[usize], new: &[usize]) -> String {
    let change = Change::new(texts[0], texts[1], texts[2]);
    let lines = chosen(&change, old, new);
    change.unstage(&lines, change.staged(None).as_ref()).0
}

fn revert(texts: [&str; 3], old: &[usize], new: &[usize]) -> String {
    let change = Change::new(texts[0], texts[1], texts[2]);
    let lines = chosen(&change, old, new);
    change.revert(&lines, change.staged(None).as_ref())
}

#[test]
fn a_changed_line_stays_in_its_place() {
    let (head, work) = ("a\nb\nc\n", "A\nB\nC\n");
    assert_eq!(stage([head, head, work], &[0], &[0]), "A\nb\nc\n");
    assert_eq!(stage([head, head, work], &[1], &[1]), "a\nB\nc\n");
    assert_eq!(stage([head, "a\nB\nc\n", work], &[2], &[2]), "a\nB\nC\n");
    assert_eq!(unstage([head, work, work], &[1], &[1]), "A\nb\nC\n");
    assert_eq!(revert([head, head, work], &[1], &[1]), "A\nb\nC\n");
    // what is staged stays
    assert_eq!(
        revert([head, "a\nB\nc\n", work], &[1, 2], &[1, 2]),
        "A\nB\nc\n"
    );
}

#[test]
fn one_side_of_a_changed_line() {
    let (head, work) = ("a\nb\nc\n", "a\nB\nc\n");
    assert_eq!(stage([head, head, work], &[], &[1]), "a\nb\nB\nc\n");
    assert_eq!(stage([head, head, work], &[1], &[]), "a\nc\n");
    assert_eq!(unstage([head, work, work], &[1], &[]), "a\nb\nB\nc\n");
    assert_eq!(unstage([head, work, work], &[], &[1]), "a\nc\n");
}

#[test]
fn some_lines_of_a_new_file() {
    let work = "a\nb\nc\nd\n";
    let index = stage(["", "", work], &[], &[1, 3]);
    assert_eq!(index, "b\nd\n");
    let change = Change::new("", &index, work);
    let staged = change.staged(None).unwrap();
    assert_eq!(staged.new, [false, true, false, true]);
    assert_eq!(change.states(Some(&staged)), [HunkState::PartlyStaged]);
    assert_eq!(unstage(["", &index, work], &[], &[1, 3]), "");
}

#[test]
fn a_last_line_without_an_ending_gets_one_before_another() {
    let (head, work) = ("a\nb", "a\nb\nc");
    assert_eq!(stage([head, head, work], &[], &[2]), "a\nb\nc");
    assert_eq!(stage([head, head, work], &[], &[1, 2]), "a\nb\nb\nc");
    let (head, work) = ("a\r\nb", "a\r\nX\r\nY");
    assert_eq!(stage([head, head, work], &[], &[1]), "a\r\nb\r\nX\r\n");
    // and is itself again
    let index = "a\r\nb\r\nX\r\n";
    assert_eq!(unstage([head, index, work], &[], &[1]), head);
}

#[test]
fn line_endings_stay_as_they_are() {
    let (head, work) = ("a\nb\nc\n", "a\r\nB\r\nc\r\n");
    let change = Change::new(head, head, work);
    assert_eq!(change.hunks().len(), 1);
    assert_eq!(stage([head, head, work], &[1], &[1]), "a\nB\nc\n");
    assert_eq!(unstage([head, "a\nB\nc\n", work], &[1], &[1]), head);
    // the index has them staged
    assert_eq!(stage([head, "a\r\nb\r\nc\r\n", work], &[1], &[1]), work);
    assert_eq!(revert([head, head, work], &[1], &[1]), "a\r\nb\r\nc\r\n");
    // nothing but the endings
    assert!(Change::new(head, head, "a\r\nb\r\nc\r\n")
        .hunks()
        .is_empty());
    assert_eq!(
        changed_endings(head, work),
        Some((Ending::Lf, Ending::Crlf))
    );
    assert_eq!(changed_endings(head, "a\n"), None);
    assert_eq!(changed_endings("", work), None);
    // one line with another ending is a changed line
    let mixed = "a\nb\r\nc\n";
    assert_eq!(
        changed_endings(head, mixed),
        Some((Ending::Lf, Ending::Mixed))
    );
    assert_eq!(stage([head, head, mixed], &[1], &[1]), mixed);
}

/// The index has a version of a line that neither HEAD nor the working tree has.
#[test]
fn an_index_with_a_line_of_its_own() {
    let head = "a\nb\nc\nd\ne\nf\n";
    let index = "a\nown\nc\nd\ne\nf\n";
    let work = "a\nB\nc\nd\nE\nF\n";
    let change = Change::new(head, index, work);
    assert_eq!(change.staged(None), None);
    assert_eq!(
        change.states(None),
        [HunkState::PartlyStaged, HunkState::Unstaged]
    );
    // other lines leave it alone
    assert_eq!(
        stage([head, index, work], &[4], &[4]),
        "a\nown\nc\nd\nE\nf\n"
    );
    // it goes with the line whose place it took
    assert_eq!(stage([head, index, work], &[1], &[1]), "a\nB\nc\nd\ne\nf\n");
    assert_eq!(unstage([head, index, work], &[1], &[1]), head);
    assert_eq!(unstage([head, index, work], &[4], &[4]), index);
    assert_eq!(
        revert([head, index, work], &[1], &[1]),
        "a\nown\nc\nd\nE\nF\n"
    );
    assert_eq!(
        revert([head, index, work], &[5], &[5]),
        "a\nB\nc\nd\nE\nf\n"
    );
}

/// Where lines repeat, the text of the index doesn't say which of them it has.
#[test]
fn known_lines_are_kept() {
    let work = "}\n}\n";
    let change = Change::new("", "}\n", work);
    let second = chosen(&change, &[], &[1]);
    assert_eq!(change.staged(Some(&second)), Some(second.clone()));
    // not for another index
    let change = Change::new("", work, work);
    assert_eq!(change.staged(Some(&second)).unwrap().new, [true, true]);
}

/// The time grows with the lines, not with their square.
#[test]
fn a_big_file() {
    let line = |n: usize| match n % 7 {
        0 => "}\n".to_string(),
        1 => "\n".to_string(),
        _ => format!("line {n}\n"),
    };
    let work: String = (0..60_000).map(line).collect();
    let index: String = (0..60_000).filter(|n| n / 100 % 2 == 0).map(line).collect();
    let started = std::time::Instant::now();
    let change = Change::new("", &index, &work);
    let staged = change.staged(None).expect("the index is read");
    assert_eq!(staged.new.iter().filter(|line| **line).count(), 30_000);
    // all the same lines: given up on, not hung
    let work = "}\n".repeat(60_000);
    let index = "}\n".repeat(30_000);
    let change = Change::new("", &index, &work);
    assert_eq!(change.staged(None), None);
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
}
