//! The settings of Codex's animations: `[editor.codex.animations]`, and `:set` taking
//! `false`, `true` and `auto` at run time.

use vortex_term::application::Application;
use vortex_view::animations::Animation;

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn set_changes_the_animations() -> anyhow::Result<()> {
    let mut app = AppBuilder::new().build()?;
    // the tests' default: off
    assert_eq!(app.editor.config().codex.animations.archive, Animation::Off);
    let archive = |expected: Animation| -> Box<dyn Fn(&Application)> {
        Box::new(move |app| {
            assert_eq!(app.editor.config().codex.animations.archive, expected);
        })
    };
    let (a, b, c, d, e) = (
        archive(Animation::On),
        archive(Animation::Off),
        archive(Animation::Auto),
        archive(Animation::On),
        archive(Animation::Off),
    );
    test_key_sequences(
        &mut app,
        vec![
            (Some(":set codex.animations.archive true<ret>"), Some(&*a)),
            (Some(":set codex.animations.archive false<ret>"), Some(&*b)),
            (Some(":set codex.animations.archive auto<ret>"), Some(&*c)),
            (Some(":set codex.animations.archive true<ret>"), Some(&*d)),
            (Some(":set codex.animations.archive false<ret>"), Some(&*e)),
        ],
        false,
    )
    .await
}

#[test]
fn the_toml_parses() {
    use vortex_view::editor::Config;
    let config: Config =
        toml::from_str("[codex.animations]\nopening = \"auto\"\narchive = false\n").unwrap();
    assert_eq!(config.codex.animations.opening, Animation::Auto);
    assert_eq!(config.codex.animations.archive, Animation::Off);
    let bad = toml::from_str::<Config>("[codex.animations]\narchive = \"sometimes\"\n");
    assert!(bad.is_err());
}
