//! The settings of Codex's animations (this fork): `[editor.codex.animations]`, and `:set` taking
//! `false`, `true` and `auto` at run time.

use vortex_term::application::Application;
use vortex_view::animations::Animation;

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn set_changes_the_animations() -> anyhow::Result<()> {
    let mut app = AppBuilder::new().build()?;
    // the tests' default: both off
    assert_eq!(app.editor.config().codex.animations.minimap, Animation::Off);
    let minimap = |expected: Animation| -> Box<dyn Fn(&Application)> {
        Box::new(move |app| {
            assert_eq!(app.editor.config().codex.animations.minimap, expected);
        })
    };
    let atlas = |expected: Animation| -> Box<dyn Fn(&Application)> {
        Box::new(move |app| {
            assert_eq!(app.editor.config().codex.animations.atlas, expected);
        })
    };
    let (a, b, c, d, e) = (
        minimap(Animation::On),
        minimap(Animation::Off),
        atlas(Animation::Auto),
        atlas(Animation::On),
        minimap(Animation::Auto),
    );
    test_key_sequences(
        &mut app,
        vec![
            (Some(":set codex.animations.minimap true<ret>"), Some(&*a)),
            (Some(":set codex.animations.minimap false<ret>"), Some(&*b)),
            (Some(":set codex.animations.atlas auto<ret>"), Some(&*c)),
            (Some(":set codex.animations.atlas true<ret>"), Some(&*d)),
            (Some(":set codex.animations.minimap auto<ret>"), Some(&*e)),
        ],
        false,
    )
    .await
}

#[test]
fn the_toml_parses() {
    use vortex_view::editor::Config;
    let config: Config =
        toml::from_str("[codex.animations]\nminimap = \"auto\"\natlas = false\n").unwrap();
    assert_eq!(config.codex.animations.minimap, Animation::Auto);
    assert_eq!(config.codex.animations.atlas, Animation::Off);
    let bad = toml::from_str::<Config>("[codex.animations]\nminimap = \"sometimes\"\n");
    assert!(bad.is_err());
}
