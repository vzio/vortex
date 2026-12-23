use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tokio_stream::wrappers::UnboundedReceiverStream;
use vortex_term::application::Application;
use vortex_term::practice::{self, Exercise};
use vortex_view::input::parse_macro;

use termina::event::{Event, KeyEvent};

use super::*;

/// Replays every solution of every exercise in the runtime directory, as keys typed in an
/// application, and checks the data and the rules of the exercise format:
///
/// - `teach`, `gold` and `naive` each solve the exercise in exactly as many keys as they have,
/// - `naive` has at least twice as many keys as `teach` (the par), and so has retyping the goal
///   (`%c`, its characters, `<esc>`: the characters of the goal and 3),
/// - the commands recorded while `teach` and `naive` run are all keys of the chapter of the
///   exercise or of a chapter before it,
/// - every key a chapter lists is recorded in the `teach` or `gold` of one of its exercises,
/// - `CURRICULUM.md` agrees with `index.toml` (see `practice::validate`),
/// - the typing metric: the characters `teach` types in insert mode (`typed`, a column of the
///   table, next to `prompt`, the characters it types into prompts such as the regex of `s`)
///   are at most the `typing` of the chapter, unless the exercise has a `typing` reason, and an
///   exercise that has a reason does exceed it.
///
/// All failures are collected and reported together. A table of the numbers of keys is printed,
/// and after it the total of `typed`: run it with `--nocapture` to see it.
///
/// For authoring, two environment variables:
///
/// - `PRACTICE_DIR=<dir>` loads the exercises, `index.toml` and `CURRICULUM.md` from this
///   directory instead of the runtime one,
/// - `PRACTICE_FILTER=<substring>` replays only the exercises whose id contains it. The static
///   checks still run on everything, and the check that every key of a chapter is used is skipped.
#[tokio::test(flavor = "multi_thread")]
async fn the_solutions_of_all_exercises_solve_them_in_exactly_their_keys() -> anyhow::Result<()> {
    let dir = match std::env::var_os("PRACTICE_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => practice::exercise::exercises_dir()?,
    };
    let filter = std::env::var("PRACTICE_FILTER")
        .ok()
        .filter(|f| !f.is_empty());
    let chapters = practice::exercise::load_chapters(&dir)?;
    let exercises = practice::load_exercises_from(&dir)?;
    assert!(!exercises.is_empty());

    let mut failures = Vec::new();

    failures.extend(practice::validate(
        &exercises,
        &dir,
        &test_syntax_loader(None),
    ));

    // the commands recorded for the teach and gold solutions of each chapter
    let mut used: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();

    println!(
        "{:<44} {:<9} {:>3} {:>4} {:>5} {:>6} {:>5} {:>5} {:>6}",
        "id", "kind", "par", "gold", "naive", "retype", "n/par", "typed", "prompt"
    );
    let mut total_typed = 0;
    let progress_dir = tempfile::tempdir()?;
    for exercise in &exercises {
        if filter
            .as_ref()
            .is_some_and(|filter| !exercise.id.contains(filter))
        {
            continue;
        }
        let par = exercise.par();
        let naive = exercise.naive_keys();
        let retype = exercise.goal.chars().count() + 3;
        let mut row = format!(
            "{:<44} {:<9} {:>3} {:>4} {:>5} {:>6} {:>5.1}",
            exercise.id,
            exercise.kind.name(),
            par,
            exercise
                .gold_par()
                .map_or_else(|| "-".to_owned(), |gold| gold.to_string()),
            naive,
            retype,
            naive as f64 / par.max(1) as f64
        );
        let mut teach_typing = None;
        if naive < 2 * par {
            failures.push(format!(
                "{}: naive has {naive} keys, at least 2 x par ({par}) = {}",
                exercise.id,
                2 * par
            ));
        }
        if retype < 2 * par {
            failures.push(format!(
                "{}: retyping the goal takes {retype} keys, at least 2 x par ({par}) = {}",
                exercise.id,
                2 * par
            ));
        }

        // the keys of the chapter and of the ones before it
        let allowed: BTreeSet<&str> = chapters
            .iter()
            .take(exercise.chapter_number)
            .flat_map(|chapter| chapter.keys.iter().map(String::as_str))
            .collect();
        for (name, keys) in [
            ("teach", Some(&exercise.teach)),
            ("gold", exercise.gold.as_ref()),
            ("naive", Some(&exercise.naive)),
        ] {
            let Some(keys) = keys else { continue };
            let progress = progress_dir.path().join("p.toml");
            let replayed = match replay(exercise, keys, progress).await {
                Ok(replayed) => replayed,
                Err(failure) => {
                    failures.push(format!("{} [{name}: {keys}]: {failure}", exercise.id));
                    continue;
                }
            };
            if name == "teach" {
                teach_typing = Some((replayed.typed, replayed.prompt_typed));
            }
            let commands = replayed.commands;
            if name != "gold" {
                let unknown: BTreeSet<&str> = commands
                    .iter()
                    .map(String::as_str)
                    .filter(|command| !allowed.contains(command))
                    .collect();
                if !unknown.is_empty() {
                    failures.push(format!(
                        "{} [{name}: {keys}]: uses keys that are not taught yet: {unknown:?} (recorded {commands:?})",
                        exercise.id
                    ));
                }
            }
            if name != "naive" {
                used.entry(exercise.chapter.as_str())
                    .or_default()
                    .extend(commands);
            }
        }

        match teach_typing {
            Some((typed, prompt_typed)) => {
                row.push_str(&format!(" {typed:>5} {prompt_typed:>6}"));
                total_typed += typed;
                let max = chapters[exercise.chapter_number - 1].typing;
                match (&exercise.typing, typed > max) {
                    (None, true) => failures.push(format!(
                        "{}: teach types {typed} characters in insert mode, the chapter allows {max}; type less or give a `typing` reason",
                        exercise.id
                    )),
                    (Some(_), false) => failures.push(format!(
                        "{}: has a `typing` reason but types only {typed}, within the chapter's {max}",
                        exercise.id
                    )),
                    _ => (),
                }
            }
            None => row.push_str(&format!(" {:>5} {:>6}", "?", "?")),
        }
        println!("{row}");
    }
    println!("total typed in insert mode by the teach solutions: {total_typed}");

    if filter.is_none() {
        for chapter in &chapters {
            let recorded = used.get(chapter.dir.as_str());
            for key in &chapter.keys {
                if !recorded.is_some_and(|recorded| recorded.contains(key)) {
                    failures.push(format!(
                        "chapter {}: the key `{key}` is not recorded in the teach or gold of any of its exercises",
                        chapter.dir
                    ));
                }
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

/// The challenge of the literal register (`macros/05-the-fixed-word`) isn't beaten by multiple
/// cursors: the old shortcut (yank the address, select every placeholder with `%s`, `R`) no
/// longer applies, and selecting the hosts to replace with cursors takes more keys than par.
#[tokio::test(flavor = "multi_thread")]
async fn the_word_that_stays_is_not_beaten_by_multiple_cursors() -> anyhow::Result<()> {
    let dir = practice::exercise::exercises_dir()?;
    let exercise = practice::load_exercises_from(&dir)?
        .into_iter()
        .find(|exercise| exercise.id == "macros/05-the-fixed-word")
        .expect("the exercise of the literal register");
    let par = exercise.par();
    let progress_dir = tempfile::tempdir()?;
    let progress = || progress_dir.path().join("p.toml");

    // the shortcut of the old exercise, where every line had the same placeholder
    let shortcut = "y%sTBD<ret>R";
    assert!(
        replay(&exercise, shortcut, progress()).await.is_err(),
        "{shortcut} solves it"
    );

    // all the hosts as cursors, the ones that stay dropped: it works, in more keys than par
    let mut cursors = String::from("\"ay%sdb\\d<ret>");
    // the hosts in order, five a line; the one to replace in each line
    let targets = [1, 5, 14, 17, 21];
    for host in 0..25 {
        cursors.push_str(if targets.contains(&host) {
            ")"
        } else {
            "<A-,>"
        });
    }
    cursors.push_str("d\"aPA # was <C-r>\"<esc>");
    replay(&exercise, &cursors, progress())
        .await
        .map_err(|err| anyhow::anyhow!("the solution with cursors: {err}"))?;
    let keys = parse_macro(&cursors)?.len();
    assert!(
        keys > par,
        "with cursors in {keys} keys, the par is {par}: {cursors}"
    );
    Ok(())
}

/// The exercise of the runtime directory with this id.
fn runtime_exercise(id: &str) -> anyhow::Result<Exercise> {
    let dir = practice::exercise::exercises_dir()?;
    practice::load_exercises_from(&dir)?
        .into_iter()
        .find(|exercise| exercise.id == id)
        .ok_or_else(|| anyhow::anyhow!("no exercise {id}"))
}

/// Faster paths that skip what an exercise teaches were closed when the exercises became katas:
/// each of these either doesn't reach the goal, or takes at least par keys.
#[tokio::test(flavor = "multi_thread")]
async fn shortcuts_past_the_feature_do_not_beat_par() -> anyhow::Result<()> {
    let shortcuts = [
        // every single quote replaced with `r`, without `mr`: the apostrophes of the comment
        // would turn into double quotes too
        ("surround/02-replace-quotes", "%s'<ret>r\""),
        // a cursor on every `todo!()`: the decoy arm `other => todo!()` gets filled too
        (
            "multi-cursor/15-fill-the-fields",
            "jjglhBy%stodo!..<ret>Rgseyf\"leR",
        ),
        // the names yanked with one cursor and pasted with three: one value, three cursors,
        // every line gets the first name
        ("multi-cursor/13-each-its-own", "jjjjgseyCCf{p"),
        // a cursor copied down each line instead of splitting the selection
        ("multi-cursor/02-split-into-lines", "CCCCCCCI/<esc>"),
    ];
    let progress_dir = tempfile::tempdir()?;
    let mut failures = Vec::new();
    for (id, keys) in shortcuts {
        let exercise = runtime_exercise(id)?;
        let par = exercise.par();
        let count = parse_macro(keys)?.len();
        if replay(&exercise, keys, progress_dir.path().join("p.toml"))
            .await
            .is_ok()
            && count < par
        {
            failures.push(format!("{id}: {keys} solves it in {count} keys, par {par}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

/// "Fill the fields" is solved by its teach, which works only because a register holds a value
/// per selection; selecting every `todo!()`, the decoy one included, ends with the decoy filled.
#[tokio::test(flavor = "multi_thread")]
async fn fill_the_fields_fails_when_every_todo_is_selected() -> anyhow::Result<()> {
    let exercise = runtime_exercise("multi-cursor/15-fill-the-fields")?;
    let progress_dir = tempfile::tempdir()?;
    let progress = || progress_dir.path().join("p.toml");
    replay(&exercise, &exercise.teach, progress())
        .await
        .map_err(|err| anyhow::anyhow!("teach: {err}"))?;
    let careless = "jjglhBy%stodo!..<ret>Rgseyf\"leR";
    let err = replay(&exercise, careless, progress())
        .await
        .expect_err("every todo!() selected solves it");
    assert!(err.contains("other => t.get(\\\"other\\\")"), "{err}");
    Ok(())
}

/// What a replayed solution recorded.
#[derive(Debug)]
struct Replayed {
    commands: Vec<String>,
    /// Characters typed in insert mode.
    typed: usize,
    /// Characters typed into prompts other than the command line.
    prompt_typed: usize,
}

/// Types `keys` into a fresh application that has just started `exercise`, and returns what was
/// recorded.
async fn replay(exercise: &Exercise, keys: &str, progress: PathBuf) -> Result<Replayed, String> {
    let _ = std::fs::remove_file(&progress);

    let mut app = AppBuilder::new().build().map_err(|e| e.to_string())?;
    practice::set_progress_file(&mut app.editor, progress);
    practice::set_exercises(&app.editor, vec![exercise.clone()]);
    practice::start_exercise(&mut app.editor, &exercise.id).map_err(|e| e.to_string())?;

    let expected = parse_macro(keys).map_err(|e| e.to_string())?.len();
    let outcome = RefCell::new(Err(String::new()));
    test_key_sequence(
        &mut app,
        Some(keys),
        Some(&|app| {
            let attempt = practice::attempt(&app.editor).expect("the attempt is running");
            let text = vortex_view::doc!(app.editor).text().to_string();
            *outcome.borrow_mut() = match attempt.solved_at {
                None => Err(format!(
                    "not solved after {} keys, the text is {text:?}",
                    attempt.keys
                )),
                Some(at) if at != expected => Err(format!(
                    "solved after {at} keys, but the solution has {expected}, the text is {text:?}"
                )),
                Some(_) if !exercise.is_goal(&text) => {
                    Err(format!("solved, but the text is {text:?}"))
                }
                Some(_) => Ok(Replayed {
                    commands: attempt.commands,
                    typed: attempt.typed,
                    prompt_typed: attempt.prompt_typed,
                }),
            };
        }),
        false,
    )
    .await
    .map_err(|e| e.to_string())?;
    outcome.into_inner()
}

// The tests of the runner use small exercises of their own, not the ones of the runtime directory.

fn exercise(id: &str, start: &str, goal: &str, teach: &str) -> Exercise {
    let chapter = id.split('/').next().unwrap();
    Exercise {
        id: id.to_owned(),
        title: format!("Title of {id}"),
        chapter: chapter.to_owned(),
        kind: practice::exercise::Kind::Learn,
        feature: "A feature".to_owned(),
        lesson: "The lesson of this exercise.\nA second line of the lesson.\n".to_owned(),
        before: Vec::new(),
        base: None,
        start: start.to_owned(),
        goal: goal.to_owned(),
        language: None,
        hints: ["first hint", "second hint", "third hint"]
            .map(str::to_owned)
            .to_vec(),
        teach: teach.to_owned(),
        gold: None,
        typing: None,
        naive: teach.to_owned(),
        // (set by `exercises`)
        chapter_number: 0,
        chapter_title: format!("Chapter {chapter}"),
        number: 0,
        chapter_len: 0,
    }
}

/// Numbers the exercises like the loader does: the chapters in order of first appearance.
fn numbered(mut exercises: Vec<Exercise>) -> Vec<Exercise> {
    let mut chapters: Vec<String> = Vec::new();
    for exercise in &exercises {
        if !chapters.contains(&exercise.chapter) {
            chapters.push(exercise.chapter.clone());
        }
    }
    for (n, chapter) in chapters.iter().enumerate() {
        let len = exercises.iter().filter(|e| &e.chapter == chapter).count();
        for (i, exercise) in exercises
            .iter_mut()
            .filter(|e| &e.chapter == chapter)
            .enumerate()
        {
            exercise.chapter_number = n + 1;
            exercise.number = i + 1;
            exercise.chapter_len = len;
        }
    }
    exercises
}

pub(super) fn exercises() -> Vec<Exercise> {
    numbered(vec![
        // 2 keys
        exercise(
            "a/01-first",
            "The #[q|]#uick quick brown fox\n",
            "The quick brown fox\n",
            "wd",
        ),
        // 3 keys
        exercise("a/02-second", "foo\nbar\n", "foo\n", "jxd"),
        // 3 keys, types text
        exercise("b/01-third", "x\n", "xy\n", "ay<esc>"),
    ])
}

/// An application with the exercises above and a progress file in the returned directory.
fn setup() -> (tempfile::TempDir, Application) {
    setup_with(AppBuilder::new())
}

/// [`setup`] for an application built by `builder`.
fn setup_with(builder: AppBuilder) -> (tempfile::TempDir, Application) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = builder.build().unwrap();
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, exercises());
    (dir, app)
}

fn progress(dir: &tempfile::TempDir) -> String {
    std::fs::read_to_string(dir.path().join("practice.toml")).unwrap_or_default()
}

fn keys(app: &Application) -> usize {
    practice::attempt(&app.editor)
        .expect("an attempt is running")
        .keys
}

fn exercise_index(app: &Application) -> usize {
    practice::attempt(&app.editor)
        .expect("an attempt is running")
        .exercise
}

fn status(app: &Application) -> String {
    app.editor
        .get_status()
        .map(|(message, _)| message.to_string())
        .unwrap_or_default()
}

fn rows(app: &Application) -> Vec<String> {
    let screen = app.screen();
    (0..screen.area.height)
        .map(|y| {
            (0..screen.area.width)
                .map(|x| screen.get(x, y).map_or(" ", |cell| cell.symbol.as_str()))
                .collect()
        })
        .collect()
}

fn on_screen(app: &Application, text: &str) -> bool {
    rows(app).iter().any(|row| row.contains(text))
}

#[tokio::test(flavor = "multi_thread")]
async fn every_key_counts() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 0);
                    assert_eq!(keys(app), 0);
                }),
            ),
            // Esc, a count and a motion (2 keys), an edit and its undo, after a motion
            (
                Some("l<esc>3ldu"),
                Some(&|app| {
                    assert_eq!(keys(app), 6, "{}", status(app));
                }),
            ),
            // keys typed into a prompt count too: `s`, the regex, <ret>, then insert mode
            (
                Some("%sq<ret>cz<esc>"),
                Some(&|app| assert_eq!(keys(app), 6 + 7)),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn practice_commands_do_not_count_other_commands_do() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>ll"),
                Some(&|app| assert_eq!(keys(app), 2)),
            ),
            (
                Some(":practice hint<ret>"),
                Some(&|app| {
                    assert_eq!(keys(app), 2);
                    assert_eq!(status(app), "Hint 1/3: first hint");
                }),
            ),
            // also when the command line was left, started again and left
            (
                Some(":practice h<esc>:practice lesson<ret>:practice lesson<ret>"),
                // `:practice h<esc>` was typed and left: 12 keys
                Some(&|app| assert_eq!(keys(app), 2 + 12)),
            ),
            // another command does count: `:`, `sort`, <ret>
            (
                Some(":sort<ret>"),
                Some(&|app| assert_eq!(keys(app), 14 + 6)),
            ),
            // reset starts again at 0
            (
                Some(":practice reset<ret>"),
                Some(&|app| assert_eq!(keys(app), 0)),
            ),
            (Some("l"), Some(&|app| assert_eq!(keys(app), 1))),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_practice_command_from_a_key_binding_does_not_count() -> anyhow::Result<()> {
    let mut config = test_config();
    config.keys = toml::from_str("[normal]\nH = \":practice hint\"")?;
    let (_dir, mut app) = setup_with(AppBuilder::new().with_config(config));
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>l"),
                Some(&|app| assert_eq!(keys(app), 1)),
            ),
            (
                Some("H"),
                Some(&|app| {
                    assert_eq!(keys(app), 1);
                    assert_eq!(status(app), "Hint 1/3: first hint");
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn solving_freezes_the_count_and_saves_the_best() -> anyhow::Result<()> {
    let (dir, mut app) = setup();
    let dir = &dir;
    test_key_sequences(
        &mut app,
        vec![
            // 4 keys: not at par, a first solution is the new best
            (
                Some(":practice<ret>lhwd"),
                Some(&|app| {
                    let attempt = practice::attempt(&app.editor).unwrap();
                    assert_eq!(attempt.solved_at, Some(4));
                    assert_eq!(status(app), "Solved in 4 keys · par 2 · new best");
                    assert_eq!(progress(dir), "[exercises.\"a/01-first\"]\nbest = 4\n");
                }),
            ),
            // more keys change nothing
            (
                Some("jkjk"),
                Some(&|app| {
                    assert_eq!(keys(app), 4);
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(4));
                }),
            ),
            // a worse attempt keeps the best
            (
                Some(":practice reset<ret>llhhwd"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(6));
                    assert_eq!(status(app), "Solved in 6 keys · par 2 · best 4");
                    assert!(progress(dir).contains("best = 4"));
                }),
            ),
            // a better one replaces it
            (
                Some(":practice reset<ret>wd"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(2));
                    assert_eq!(status(app), "Solved in 2 keys · par 2 · new best");
                    assert_eq!(progress(dir), "[exercises.\"a/01-first\"]\nbest = 2\n");
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_solution_that_types_text_is_solved_in_normal_mode() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice b<ret>ay"),
                Some(&|app| {
                    // the text is right, but still in insert mode
                    assert_eq!(vortex_view::doc!(app.editor).text().to_string(), "xy\n");
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, None);
                }),
            ),
            (
                Some("<esc>"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(3));
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn practice_resumes_at_the_first_unsolved_exercise() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 0)),
            ),
            // the same exercise, still unsolved: the count is kept
            (
                Some("ll:practice<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 0);
                    assert_eq!(keys(app), 2);
                }),
            ),
            (
                Some("hhwd:practice<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 1);
                    assert_eq!(keys(app), 0);
                }),
            ),
            // a chapter: its first unsolved exercise
            (
                Some(":practice b<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 2)),
            ),
            (
                Some(":practice a<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 1)),
            ),
            (
                Some(":practice nonesuch<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 1);
                    assert_eq!(
                        status(app),
                        "'practice': unknown chapter `nonesuch`, the chapters are: a, b"
                    );
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn next_and_prev_walk_the_global_order() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice prev<ret>"),
                Some(&|app| {
                    assert!(practice::attempt(&app.editor).is_none());
                    assert!(
                        status(app).contains("no exercise is open"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some(":practice<ret>:practice prev<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 0);
                    assert!(
                        status(app).contains("this is the first exercise"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some(":practice next<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 1)),
            ),
            (
                Some(":practice next<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 2)),
            ),
            (
                Some(":practice next<ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 2);
                    assert!(
                        status(app).contains("this is the last exercise"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some(":practice prev<ret>"),
                Some(&|app| assert_eq!(exercise_index(app), 1)),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn hints_are_revealed_one_by_one_and_reset_needs_an_exercise() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice reset<ret>"),
                Some(&|app| {
                    assert!(
                        status(app).contains("no exercise is open"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some(":practice hint<ret>"),
                Some(&|app| {
                    assert!(
                        status(app).contains("no exercise is open"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some(":practice<ret>:practice hint<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Hint 1/3: first hint");
                    assert!(on_screen(app, "1 first hint"));
                    assert!(!on_screen(app, "second hint"));
                }),
            ),
            (
                Some(":practice hint<ret>:practice hint<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Hint 3/3: third hint");
                    assert!(on_screen(app, "2 second hint"));
                    assert_eq!(keys(app), 0);
                }),
            ),
            (
                Some(":practice hint<ret>"),
                Some(&|app| assert_eq!(status(app), "No more hints")),
            ),
            // the hints stay after a reset of the same exercise
            (
                Some(":practice reset<ret>"),
                Some(&|app| {
                    assert!(on_screen(app, "3 third hint"));
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_replaces_the_buffer_and_closes_the_one_before() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    let first = RefCell::new(None);
    let first = &first;
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>"),
                Some(&|app| {
                    *first.borrow_mut() = Some(practice::attempt(&app.editor).unwrap().doc);
                    assert_eq!(
                        vortex_view::doc!(app.editor).text().to_string(),
                        "The quick quick brown fox\n"
                    );
                    let sel = vortex_view::doc!(app.editor)
                        .selection(vortex_view::view!(app.editor).id)
                        .primary();
                    assert_eq!((sel.from(), sel.to()), (4, 5));
                }),
            ),
            (
                Some("x:practice next<ret>"),
                Some(&|app| {
                    let attempt = practice::attempt(&app.editor).unwrap();
                    assert_ne!(Some(attempt.doc), *first.borrow());
                    assert!(!app.editor.documents.contains_key(&first.borrow().unwrap()));
                    assert_eq!(
                        vortex_view::doc!(app.editor).text().to_string(),
                        "foo\nbar\n"
                    );
                    assert_eq!(app.editor.documents.len(), 1);
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_buffer_ends_the_session() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>l"),
                Some(&|app| assert_eq!(keys(app), 1)),
            ),
            (
                Some(":bc<ret>"),
                Some(&|app| {
                    assert!(practice::attempt(&app.editor).is_none(), "{}", status(app));
                    assert!(!on_screen(app, "The lesson of this exercise."));
                }),
            ),
            (
                Some("lll"),
                Some(&|app| assert!(practice::attempt(&app.editor).is_none())),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_buffer_never_blocks_quitting() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    // edited, and undone, and edited again
    test_key_sequence(
        &mut app,
        Some(":practice<ret>xdu<esc>wd:q<ret>"),
        None,
        true,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_picks_an_exercise_and_its_keys_do_not_count() -> anyhow::Result<()> {
    let (dir, mut app) = setup();
    let dir = &dir;
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>ll"),
                Some(&|app| assert_eq!(keys(app), 2)),
            ),
            (
                Some(":practice list<ret>"),
                Some(&|app| {
                    assert_eq!(keys(app), 2);
                    assert!(on_screen(app, "Title of a/01-first"), "{:#?}", rows(app));
                    assert!(on_screen(app, "Title of b/01-third"));
                    assert!(on_screen(app, "·"));
                }),
            ),
            // moving, filtering and leaving the picker
            (
                Some("jk<esc>"),
                Some(&|app| {
                    assert_eq!(keys(app), 2);
                    assert!(!on_screen(app, "Title of b/01-third"));
                }),
            ),
            // choosing starts the exercise at 0
            (Some(":practice list<ret>"), None),
            (
                Some("<C-n><C-n><ret>"),
                Some(&|app| {
                    assert_eq!(exercise_index(app), 2);
                    assert_eq!(keys(app), 0);
                }),
            ),
        ],
        false,
    )
    .await?;
    assert_eq!(progress(dir), "");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_shows_the_status_best_and_par() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            // solved over par (4 > 2), and the second at par (3)
            (Some(":practice<ret>lhwd:practice<ret>jxd"), None),
            (
                Some(":practice list<ret>"),
                Some(&|app| {
                    let rows = rows(app);
                    let row = |title: &str| {
                        rows.iter()
                            .find(|row| row.contains(title))
                            .unwrap_or_else(|| panic!("{title} in {rows:#?}"))
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    assert!(
                        row("Title of a/01-first")
                            .contains("Title of a/01-first ✓ 1.1 2 4 Chapter a"),
                        "{}",
                        row("Title of a/01-first")
                    );
                    assert!(
                        row("Title of a/02-second")
                            .contains("Title of a/02-second ★ 1.2 3 3 Chapter a"),
                        "{}",
                        row("Title of a/02-second")
                    );
                    assert!(
                        row("Title of b/01-third")
                            .contains("Title of b/01-third · 2.1 3 Chapter b"),
                        "{}",
                        row("Title of b/01-third")
                    );
                }),
            ),
        ],
        false,
    )
    .await
}

/// Sends events to an application, other than keys too.
struct Driver {
    app: Application,
    tx: tokio::sync::mpsc::UnboundedSender<std::io::Result<Event>>,
    input: UnboundedReceiverStream<std::io::Result<Event>>,
}

impl Driver {
    fn new(app: Application) -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            app,
            tx,
            input: UnboundedReceiverStream::new(rx),
        }
    }

    async fn send(&mut self, events: Vec<Event>) {
        for event in events {
            self.tx.send(Ok(event)).unwrap();
        }
        assert!(self.app.event_loop_until_idle(&mut self.input).await);
    }

    async fn close(mut self) {
        let events = parse_macro("<esc>:q<ret>")
            .unwrap()
            .into_iter()
            .map(|key| Event::Key(KeyEvent::from(key)));
        for event in events {
            self.tx.send(Ok(event)).unwrap();
        }
        // (this one ends the application, the buffer of the exercise doesn't stop it)
        assert!(!self.app.event_loop_until_idle(&mut self.input).await);
        let errors = self.app.close().await;
        assert!(errors.is_empty(), "{errors:?}");
    }

    async fn keys(&mut self, keys: &str) {
        let events = parse_macro(keys)
            .unwrap()
            .into_iter()
            .map(|key| Event::Key(KeyEvent::from(key)))
            .collect();
        self.send(events).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_keys_and_pastes_count() -> anyhow::Result<()> {
    let (_dir, app) = setup();
    let mut driver = Driver::new(app);
    driver.keys(":practice<ret>").await;
    assert_eq!(keys(&driver.app), 0);

    let others = vec![
        Event::FocusOut,
        Event::FocusIn,
        Event::WindowResized(termina::WindowSize {
            cols: 80,
            rows: 24,
            pixel_width: None,
            pixel_height: None,
        }),
    ];
    driver.send(others).await;
    assert_eq!(keys(&driver.app), 0);

    // a paste counts for each character, `ä` is one
    driver.keys("a").await;
    driver.send(vec![Event::Paste("päste".to_owned())]).await;
    assert_eq!(keys(&driver.app), 1 + 5);
    driver.keys("<esc>").await;
    assert_eq!(keys(&driver.app), 1 + 5 + 1);
    // the pasted characters are not typed
    assert_eq!(practice::attempt(&driver.app.editor).unwrap().typed, 0);

    driver.close().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corrupt_progress_file_is_not_overwritten() -> anyhow::Result<()> {
    let (dir, mut app) = setup();
    std::fs::write(dir.path().join("practice.toml"), "this is = not [valid")?;
    let dir = &dir;
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>"),
                Some(&|app| {
                    assert!(
                        status(app).contains("progress is not saved"),
                        "{}",
                        status(app)
                    );
                }),
            ),
            (
                Some("wd"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(2));
                    assert!(
                        status(app).contains("progress is not saved"),
                        "{}",
                        status(app)
                    );
                    assert_eq!(progress(dir), "this is = not [valid");
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_offers_subcommands_and_chapters() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![(
            Some(":practice <tab>"),
            Some(&|app| {
                // the first completion is filled in, the rest is listed
                let rows = rows(app);
                assert!(rows.iter().any(|row| row.contains("list")), "{rows:#?}");
                assert!(rows.iter().any(|row| row.contains("hint")), "{rows:#?}");
            }),
        )],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn before_texts_are_the_undo_history_of_the_buffer() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut with_history = exercise("a/01-history", "t#[h|]#ree\n", "four\n", "cwfour<esc>");
    with_history.before = vec!["one\n".into(), "two\nmore\n".into()];
    let mut app = AppBuilder::new().build()?;
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, numbered(vec![with_history]));

    let text = |app: &Application| vortex_view::doc!(app.editor).text().to_string();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>"),
                Some(&|app| {
                    // it starts at `start`, with its selection, never modified
                    assert_eq!(text(app), "three\n");
                    assert_eq!(
                        vortex_view::doc!(app.editor)
                            .selection(vortex_view::view!(app.editor).id)
                            .primary()
                            .from(),
                        1
                    );
                    assert!(!vortex_view::doc!(app.editor).is_modified());
                    assert_eq!(keys(app), 0);
                }),
            ),
            // `u` goes back through the `before` texts one by one
            (
                Some("u"),
                Some(&|app| {
                    assert_eq!(text(app), "two\nmore\n");
                    assert!(!vortex_view::doc!(app.editor).is_modified());
                }),
            ),
            (Some("u"), Some(&|app| assert_eq!(text(app), "one\n"))),
            // nothing before the first
            (Some("u"), Some(&|app| assert_eq!(text(app), "one\n"))),
            // `U` goes forward again, to `start`
            (Some("U"), Some(&|app| assert_eq!(text(app), "two\nmore\n"))),
            (Some("U"), Some(&|app| assert_eq!(text(app), "three\n"))),
            // an edit after the history is a revision of its own: `u` gives `start` back
            (Some("xd"), Some(&|app| assert_eq!(text(app), ""))),
            (Some("u"), Some(&|app| assert_eq!(text(app), "three\n"))),
            (Some("u"), Some(&|app| assert_eq!(text(app), "two\nmore\n"))),
        ],
        false,
    )
    .await
}

/// An exercise whose goal can't be reached by accident, to look at the recorded commands.
fn sandbox() -> Vec<Exercise> {
    numbered(vec![exercise(
        "a/01-sandbox",
        "foo (bar) foo\nsecond line\nthird line\n",
        "never\n",
        "x",
    )])
}

/// The commands recorded after `:practice<ret>` and `keys`.
async fn recorded(keys: &str) -> anyhow::Result<Vec<String>> {
    let dir = tempfile::tempdir()?;
    let mut app = AppBuilder::new().build()?;
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, sandbox());
    let commands = RefCell::new(Vec::new());
    let keys = format!(":practice<ret>{keys}");
    test_key_sequence(
        &mut app,
        Some(&keys),
        Some(&|app| {
            *commands.borrow_mut() = practice::attempt(&app.editor)
                .expect("an attempt is running")
                .commands
        }),
        false,
    )
    .await?;
    Ok(commands.into_inner())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_keys_are_named_by_the_state_before_them() -> anyhow::Result<()> {
    let cases: &[(&str, &[&str])] = &[
        // counts, and a command that is complete
        ("3w", &["count", "w"]),
        ("10w", &["count", "count", "w"]),
        ("gg", &["gg"]),
        ("<A-o>", &["<A-o>"]),
        ("<gt>", &["<gt>"]),
        ("<lt>", &["<lt>"]),
        ("w<space>", &["w"]),
        // the argument of a command is text
        ("mi(", &["mi"]),
        ("\"ay", &["\"", "y"]),
        ("fo", &["f"]),
        ("rx", &["r"]),
        // insert mode: the typed text is nothing
        ("ifoo<esc>", &["i", "<esc>"]),
        ("ifoo bar<ret><tab><backspace><esc>", &["i", "<esc>"]),
        ("i<C-w><esc>", &["i", "insert:<C-w>", "<esc>"]),
        ("ia<left><esc>", &["i", "insert:<left>", "<esc>"]),
        ("i<C-r>a<esc>", &["i", "insert:<C-r>", "<esc>"]),
        // prompts: the text is nothing, but the command line names the command
        ("%sfoo<ret>", &["%", "s"]),
        ("/bar<ret>", &["/"]),
        (":sort<ret>", &[":sort"]),
        (":sort -r<ret>", &[":sort"]),
        (":foo<esc>", &[]),
        // sticky mode
        ("Mk", &["M", "k"]),
        // a practice command leaves no trace
        (":practice hint<ret>", &[]),
        ("w:practice hint<ret>l", &["w", "l"]),
        (":practice lesson<ret>:practice lesson<ret>", &[]),
    ];
    for (keys, expected) in cases {
        assert_eq!(&recorded(keys).await?, expected, "{keys}");
    }
    Ok(())
}

/// The characters typed in insert mode and in prompts after `:practice<ret>` and `keys`.
async fn typed_after(keys: &str) -> anyhow::Result<(usize, usize)> {
    let dir = tempfile::tempdir()?;
    let mut app = AppBuilder::new().build()?;
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, sandbox());
    let typed = RefCell::new((0, 0));
    let keys = format!(":practice<ret>{keys}");
    test_key_sequence(
        &mut app,
        Some(&keys),
        Some(&|app| {
            let attempt = practice::attempt(&app.editor).expect("an attempt is running");
            *typed.borrow_mut() = (attempt.typed, attempt.prompt_typed);
        }),
        false,
    )
    .await?;
    Ok(typed.into_inner())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_characters_typed_are_counted_apart_from_the_keys() -> anyhow::Result<()> {
    let cases: &[(&str, (usize, usize))] = &[
        // insert mode: characters (shifted too), enter and tab count, deleting doesn't
        ("ifoo<ret>bar<esc>", (7, 0)),
        ("iFoo<tab><backspace><del><esc>", (4, 0)),
        ("ia<left>b<C-w><esc>", (2, 0)),
        // the argument of a command is not typed text
        ("i<C-r>a<esc>", (0, 0)),
        ("ix<C-r>ay<esc>", (2, 0)),
        ("fo", (0, 0)),
        ("rx", (0, 0)),
        ("wfora", (0, 0)),
        // prompts other than the command line
        ("%sq<ret>", (0, 1)),
        ("/bar<ret>", (0, 3)),
        ("/ba<backspace>r<esc>", (0, 3)),
        ("%s(o+)<ret>", (0, 4)),
        // the command line counts for neither
        (":sort -r<ret>", (0, 0)),
        (":foo<esc>", (0, 0)),
        (":practice hint<ret>", (0, 0)),
        // insert mode after a prompt
        ("/foo<ret>cx<esc>", (1, 3)),
    ];
    for (keys, expected) in cases {
        assert_eq!(&typed_after(keys).await?, expected, "{keys}");
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_typed_counts_freeze_when_solved() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    let counts = |app: &Application| {
        let attempt = practice::attempt(&app.editor).unwrap();
        (attempt.typed, attempt.prompt_typed)
    };
    test_key_sequences(
        &mut app,
        vec![
            // `b/01-third` is solved by `ay<esc>`
            (
                Some(":practice b<ret>ay"),
                Some(&|app| assert_eq!(counts(app), (1, 0))),
            ),
            (
                Some("<esc>"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(3));
                    assert_eq!(counts(app), (1, 0));
                }),
            ),
            (
                Some("ixyz<esc>/abc<ret>"),
                Some(&|app| assert_eq!(counts(app), (1, 0))),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_practice_binding_leaves_no_trace_and_the_record_freezes_when_solved(
) -> anyhow::Result<()> {
    let mut config = test_config();
    config.keys = toml::from_str("[normal]\nH = \":practice hint\"")?;
    let (_dir, mut app) = setup_with(AppBuilder::new().with_config(config));
    let commands = |app: &Application| practice::attempt(&app.editor).unwrap().commands;
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>hHl"),
                Some(&|app| assert_eq!(commands(app), ["h", "l"])),
            ),
            // solved by `w`, `d`: the record stops there
            (
                Some("wd"),
                Some(&|app| {
                    assert_eq!(practice::attempt(&app.editor).unwrap().solved_at, Some(4));
                    assert_eq!(commands(app), ["h", "l", "w", "d"]);
                }),
            ),
            (
                Some("ll3j"),
                Some(&|app| assert_eq!(commands(app), ["h", "l", "w", "d"])),
            ),
            // starting again forgets them
            (
                Some(":practice reset<ret>"),
                Some(&|app| assert!(commands(app).is_empty())),
            ),
        ],
        false,
    )
    .await
}

/// An authoring tool, not a test: feeds the keys to an exercise one at a time and shows what
/// happens after each. Run it with
///
/// ```text
/// PRACTICE_TRY=path/to/01-name.toml cargo integration-test -- practice_try --ignored --nocapture
/// ```
///
/// - `PRACTICE_TRY=<file>` (required) is an exercise file, which can be anywhere,
/// - `PRACTICE_KEYS=<keys>` are the keys to type, the `teach` solution by default,
/// - `PRACTICE_SOLUTION=gold|naive` types that solution of the exercise instead.
///
/// After each key it prints the key, the mode, the commands recorded so far, and the buffer with
/// the selections in the markup of the tests (`#[a|]#` primary, `#(b|)#` others). At the end it
/// says whether the exercise is solved and when, and if not, how the text differs from the goal.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "an authoring tool, see its doc comment"]
async fn practice_try() -> anyhow::Result<()> {
    let path = std::env::var_os("PRACTICE_TRY")
        .ok_or_else(|| anyhow::anyhow!("PRACTICE_TRY is not set: the exercise file to try"))?;
    let exercise = practice::load_exercise_file(Path::new(&path))?;
    let keys = match (
        std::env::var("PRACTICE_KEYS").ok(),
        std::env::var("PRACTICE_SOLUTION").ok().as_deref(),
    ) {
        (Some(keys), _) => keys,
        (None, None | Some("teach")) => exercise.teach.clone(),
        (None, Some("naive")) => exercise.naive.clone(),
        (None, Some("gold")) => exercise
            .gold
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the exercise has no gold solution"))?,
        (None, Some(other)) => anyhow::bail!("PRACTICE_SOLUTION is gold or naive, not `{other}`"),
    };
    let events = parse_macro(&keys)?;
    anyhow::ensure!(!events.is_empty(), "there are no keys to type");
    println!("{}: {keys}  ({} keys)", exercise.id, events.len());

    let dir = tempfile::tempdir()?;
    let mut app = AppBuilder::new().build()?;
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, vec![exercise.clone()]);
    practice::start_exercise(&mut app.editor, &exercise.id)?;

    fn frame(app: &Application) -> String {
        let (view, doc) = vortex_view::current_ref!(app.editor);
        let text = vortex_core::test::plain(doc.text().slice(..), doc.selection(view.id));
        let mut out = String::from("----\n");
        for line in text.lines() {
            out += &format!("    {line}\n");
        }
        out + "----"
    }
    println!("start\n{}", frame(&app));

    let total = events.len();
    // (`<{key}>` is how every key, plain or not, is spelled in a macro)
    let names: Vec<String> = events.iter().map(|event| format!("<{event}>")).collect();
    type Check = Box<dyn Fn(&Application)>;
    let checks: Vec<Check> = names
        .iter()
        .enumerate()
        .map(|(n, name)| {
            let (n, name) = (n + 1, name.clone());
            let exercise = exercise.clone();
            Box::new(move |app: &Application| {
                let attempt = practice::attempt(&app.editor).expect("the attempt is running");
                println!(
                    "{n}/{total} key {name}  mode {:?}  commands {:?}\n{}",
                    app.editor.mode(),
                    attempt.commands,
                    frame(app)
                );
                if n < total {
                    return;
                }
                match attempt.solved_at {
                    Some(at) if at == total => println!("SOLVED at the last key ({at})"),
                    Some(at) => println!("SOLVED early, at key {at} of {total}"),
                    None => {
                        println!("NOT SOLVED after {total} keys (goal -, text +)");
                        let text = vortex_view::doc!(app.editor).text().to_string();
                        let (goal, text): (Vec<_>, Vec<_>) =
                            (exercise.goal.lines().collect(), text.lines().collect());
                        for n in 0..goal.len().max(text.len()) {
                            match (goal.get(n), text.get(n)) {
                                (Some(a), Some(b)) if a == b => println!("    {a}"),
                                (a, b) => {
                                    if let Some(a) = a {
                                        println!("  - {a}");
                                    }
                                    if let Some(b) = b {
                                        println!("  + {b}");
                                    }
                                }
                            }
                        }
                    }
                }
            }) as Check
        })
        .collect();
    let inputs = names
        .iter()
        .zip(&checks)
        .map(|(name, check)| (Some(name.as_str()), Some(&**check)))
        .collect();
    test_key_sequences(&mut app, inputs, false).await
}

/// The keys of an attempt whose buffer was closed are not those of the next one.
#[tokio::test(flavor = "multi_thread")]
async fn an_attempt_starts_without_the_keys_of_the_last() -> anyhow::Result<()> {
    let (_dir, mut app) = setup();
    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice<ret>lll"),
                Some(&|app| assert_eq!(keys(app), 3)),
            ),
            (Some(":bc<ret>"), None),
            (
                Some(":practice b<ret>"),
                Some(&|app| {
                    assert_eq!(keys(app), 0);
                    let attempt = practice::attempt(&app.editor).unwrap();
                    assert!(attempt.commands.is_empty(), "{:?}", attempt.commands);
                }),
            ),
            (Some("l"), Some(&|app| assert_eq!(keys(app), 1))),
        ],
        false,
    )
    .await
}
