//! The keys of the hex view are a layer of the keymap, `[keys.hex]`: they can be changed, take
//! counts, and `?` shows them as they are bound.

use super::{hex_view::*, *};

/// A view of 4 KiB of zeros, with the keys that `toml` binds.
async fn session(toml: &str) -> (tempfile::TempDir, Session) {
    let (dir, path) = file_with("zeros.bin", &[0; 4096]);
    let mut config = helpers::test_config();
    config.layers = vortex_term::config::Config::load(
        Ok(&toml.to_string()),
        Err(vortex_term::config::ConfigLoadError::default()),
    )
    .unwrap()
    .layers;
    let app = helpers::AppBuilder::new()
        .with_config(config)
        .with_file(&path, None)
        .build()
        .unwrap();
    let mut session = Session::new(app);
    session.resize(100, 40).await;
    (dir, session)
}

#[tokio::test(flavor = "multi_thread")]
async fn counts() {
    let (_dir, mut session) = session("").await;
    for (keys, expected) in [
        ("10l", 10),
        ("5j", 80),
        ("5j2k", 48),
        ("3w", 12),
        ("3wl2b", 8),
        ("20l5h", 15),
        ("2<C-f>gh", 2 * 38 * 16),
        ("420G", 420),
        // over the end, to the last byte or row
        ("9999l", 4095),
        ("9999j", 4080),
    ] {
        session.keys(&format!("gg{keys}")).await;
        assert_eq!(offset(&session.app), expected, "{keys}");
    }
    // a count is spent by a key that is refused, and `esc` drops one
    session.keys("gg5xl").await;
    assert_eq!(offset(&session.app), 1);
    session.keys("5<esc>l").await;
    assert!(is_hex(&session.app));
    assert_eq!(offset(&session.app), 2);
    session.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_takes_a_count() {
    let (_dir, mut session) = session("").await;
    session.keys("i11<esc>i22<esc>i33<esc>").await;
    assert_eq!(hex(&session.app).bytes(0..4), [0x11, 0x22, 0x33, 0]);
    session.keys("2u").await;
    assert_eq!(hex(&session.app).bytes(0..4), [0x11, 0, 0, 0]);
    session.keys("9U").await;
    assert_eq!(hex(&session.app).bytes(0..4), [0x11, 0x22, 0x33, 0]);
    session.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_can_be_changed() {
    let toml = r#"
[keys.hex]
x = "hex_next_byte"
l = "no_op"
"." = "hex_next_row"
space = "hex_prev_byte"
[keys.hex.g]
t = "hex_first_byte"
"#;
    let (_dir, mut session) = session(toml).await;
    session.keys("3x").await;
    assert_eq!(offset(&session.app), 3);
    session.keys("l").await;
    assert_eq!(offset(&session.app), 3);
    assert_eq!(status(&session.app), "read-only", "`l` is unbound");
    session.keys("..").await;
    assert_eq!(offset(&session.app), 35);
    session.keys("2<space>").await;
    assert_eq!(offset(&session.app), 33);
    // added to a menu, whose other keys stay
    session.keys("gegt").await;
    assert_eq!(offset(&session.app), 0);

    session.keys("?").await;
    let rows = screen_rows(&session.app).join("\n");
    assert!(rows.contains("the next byte"), "{rows}");
    let row = rows.lines().find(|row| row.contains("the next byte"));
    assert!(row.unwrap().contains("right, x"), "{row:?}");
    let row = rows.lines().find(|row| row.contains("the first byte"));
    assert!(row.unwrap().contains("gg, gt"), "{row:?}");
    session.keys("<esc>").await;

    // what is typed in overwrite mode is data, whatever the keys are bound to
    session.keys("i<tab>x.l5<esc>").await;
    assert_eq!(hex(&session.app).bytes(0..4), *b"x.l5");
    session.close().await;
}
