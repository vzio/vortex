//! Macros you keep (this fork): the literal register, playback one step at a time, saved macros.

use super::*;

use vortex_term::application::Application;
use vortex_term::macros::play::frames;

fn config_with_speed(speed: u32) -> Config {
    let mut config = test_config();
    config.editor.macro_speed = speed;
    config
}

fn app_with_speed(text: &str, speed: u32) -> anyhow::Result<Application> {
    AppBuilder::new()
        .with_config(config_with_speed(speed))
        .with_input_text(text)
        .build()
}

fn text(app: &Application) -> String {
    vortex_view::doc!(app.editor).text().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_literal_paste_replays_what_was_yanked_when_recording() -> anyhow::Result<()> {
    // yank "one" to the literal register, record a macro that pastes it at the end of the line,
    // then yank "two" into the same register and replay on the next line
    let mut app = app_with_speed("#[one|]#\ntwo\n", 0)?;
    test_key_sequence(
        &mut app,
        // yank "one", record pasting it, yank the line "two" over it, replay
        Some("\"=yQ\"=pQjx\"=yq"),
        Some(&|app| assert_eq!(text(app), "oneone\ntwo\none")),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_macro_register_keeps_the_literal_text() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[a|]#bc\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=yQ\"=pQ"),
        Some(&|app| {
            let keys = app.editor.registers.first('@', &app.editor).unwrap();
            assert_eq!(keys, "<paste_after \"a\">");
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn steps_are_drawn_one_at_a_time_and_the_macro_is_one_undo_step() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[|]#\n", 20)?;
    // record instantly-typed keys, then play: one frame per step
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qiab<esc>Q"), None),
            (
                Some("q"),
                Some(&|app| {
                    assert_eq!(text(app), "abab\n");
                    let drawn = frames::take();
                    eprintln!("frames: {drawn:?}");
                    assert_eq!(drawn.len(), 4);
                }),
            ),
            (Some("u"), Some(&|app| assert_eq!(text(app), "ab\n"))),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_stops_a_playing_macro_and_other_keys_are_dropped() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[|]#\n", 20)?;
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            // the first step plays with `q`; `<esc>` stops it right after
            (
                Some("uq<esc>"),
                Some(&|app| {
                    assert_eq!(app.editor.mode, vortex_view::document::Mode::Normal);
                    assert!(app.editor.macro_playback.is_none());
                    assert_eq!(text(app), "\n");
                }),
            ),
        ],
        false,
    )
    .await?;

    let mut app = app_with_speed("#[|]#\n", 20)?;
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Qu"), None),
            // `d` while it plays doesn't reach the buffer
            (Some("qdd"), Some(&|app| assert_eq!(text(app), "xyz\n"))),
        ],
        false,
    )
    .await
}
