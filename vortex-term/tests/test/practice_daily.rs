//! `:practice daily`: the picker of the day's set.

use vortex_term::application::Application;
use vortex_term::practice::{self, exercise::Kind, Exercise};

use super::*;

fn exercise(n: usize) -> Exercise {
    Exercise {
        id: format!("a/{n:02}-x"),
        title: format!("Daily exercise {n}"),
        chapter: "a".to_owned(),
        kind: Kind::Learn,
        feature: "A feature".to_owned(),
        lesson: "The lesson.\n".to_owned(),
        before: Vec::new(),
        base: None,
        start: "foo bar\n".to_owned(),
        goal: "bar\n".to_owned(),
        language: None,
        hints: ["one", "two", "three"].map(str::to_owned).to_vec(),
        teach: "dw".to_owned(),
        gold: None,
        naive: "dw".to_owned(),
        chapter_number: 1,
        chapter_title: "Chapter a".to_owned(),
        number: n,
        chapter_len: 7,
        typing: None,
    }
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
async fn daily_opens_the_set_and_enter_starts_its_first_exercise() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = AppBuilder::new().build()?;
    practice::set_progress_file(&mut app.editor, dir.path().join("practice.toml"));
    practice::set_exercises(&app.editor, (1..=7).map(exercise).collect());

    test_key_sequences(
        &mut app,
        vec![
            (
                Some(":practice daily<ret>"),
                Some(&|app| {
                    for n in 1..=5 {
                        assert!(
                            on_screen(app, &format!("Daily exercise {n}")),
                            "{:#?}",
                            rows(app)
                        );
                    }
                    assert!(!on_screen(app, "Daily exercise 6"));
                    assert!(!on_screen(app, "Daily exercise 7"));
                    assert!(on_screen(app, "next 5 unsolved"));
                    assert!(practice::attempt(&app.editor).is_none());
                }),
            ),
            (
                Some("<ret>"),
                Some(&|app| {
                    let attempt = practice::attempt(&app.editor).expect("an exercise started");
                    assert_eq!(attempt.exercise, 0);
                }),
            ),
        ],
        false,
    )
    .await
}
