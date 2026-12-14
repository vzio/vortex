//! Switching to and from the scratch terminal with the mod (`C-space`) never opens a popup, and
//! closes the popups of the window that is left. Checked with the key as an event and as the
//! bytes a terminal sends (`\0`, and the kitty protocol's `CSI 32;5u`) parsed by termina.

use std::{io, time::Duration};

use termina::{event::Event, Parser};
use tokio::sync::mpsc::UnboundedSender;
use tokio_stream::wrappers::UnboundedReceiverStream;
use vortex_term::{
    application::Application,
    config::Config,
    ui::{Popup, Text},
};
use vortex_view::{
    document::Mode, editor::Config as EditorConfig, input::parse_macro, terminal::TerminalConfig,
};

use super::*;

fn config() -> Config {
    let mut config = test_config();
    config.editor = EditorConfig {
        terminal: TerminalConfig {
            shell: vec!["sh".to_string()],
            ..TerminalConfig::default()
        },
        ..test_editor_config()
    };
    config
}

struct Harness {
    app: Application,
    tx: UnboundedSender<io::Result<Event>>,
    rx: UnboundedReceiverStream<io::Result<Event>>,
}

/// The bytes a terminal sends for `C-space`, and how.
#[derive(Clone, Copy, Debug)]
enum Encoding {
    Event,
    Nul,
    Kitty,
}

impl Harness {
    fn new() -> anyhow::Result<Self> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let app = AppBuilder::new()
            .with_config(config())
            .with_input_text("#[h|]#ello\nworld\n")
            .build()?;
        Ok(Self {
            app,
            tx,
            rx: UnboundedReceiverStream::new(rx),
        })
    }

    async fn step(&mut self) {
        let _ = tokio::time::timeout(
            Duration::from_secs(3),
            self.app.event_loop_until_idle(&mut self.rx),
        )
        .await;
    }

    async fn keys(&mut self, keys: &str) -> anyhow::Result<()> {
        for key in parse_macro(keys)? {
            self.tx.send(Ok(Event::Key(key.into())))?;
        }
        self.step().await;
        Ok(())
    }

    /// `C-space` as the application receives it from the terminal.
    async fn mod_key(&mut self, encoding: Encoding) -> anyhow::Result<()> {
        let bytes: &[u8] = match encoding {
            Encoding::Event => return self.keys("<C-space>").await,
            Encoding::Nul => b"\0",
            Encoding::Kitty => b"\x1b[32;5u",
        };
        let mut parser = Parser::default();
        parser.parse(bytes, false);
        let mut count = 0;
        while let Some(event) = parser.pop() {
            count += 1;
            self.tx.send(Ok(event))?;
        }
        anyhow::ensure!(count == 1, "{encoding:?} parsed to {count} events");
        self.step().await;
        Ok(())
    }

    /// A popup like the hover's, over the focused text window; it stays on keys it doesn't
    /// take, so only closing it on purpose removes it.
    fn open_popup(&mut self) {
        self.app.compositor_mut().replace_or_push(
            "hover",
            Popup::new("hover", Text::new("docs".to_string())).auto_close(false),
        );
        assert_eq!(self.popups(), 1);
    }

    /// The layers above the editor: popups, menus, pickers.
    fn popups(&mut self) -> usize {
        self.app.compositor_mut().layer_count() - 1
    }

    fn in_terminal(&self) -> bool {
        vortex_term::terminal::focused(&self.app.editor).is_some()
    }

    async fn finish(mut self) -> anyhow::Result<()> {
        for key in parse_macro("<esc>:q!<ret>")? {
            self.tx.send(Ok(Event::Key(key.into())))?;
        }
        let _ =
            tokio::time::timeout(Duration::from_secs(2), self.app.event_loop(&mut self.rx)).await;
        let _ = self.app.close().await;
        Ok(())
    }
}

const ENCODINGS: [Encoding; 3] = [Encoding::Event, Encoding::Nul, Encoding::Kitty];

#[tokio::test(flavor = "multi_thread")]
async fn the_mod_from_normal_mode_opens_no_popup() -> anyhow::Result<()> {
    for encoding in ENCODINGS {
        let mut h = Harness::new()?;
        assert_eq!(h.popups(), 0);
        h.mod_key(encoding).await?;
        assert!(h.in_terminal(), "{encoding:?}: the terminal is focused");
        assert_eq!(h.popups(), 0, "{encoding:?}");
        h.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mod_from_insert_mode_opens_no_popup() -> anyhow::Result<()> {
    for encoding in ENCODINGS {
        let mut h = Harness::new()?;
        h.keys("i").await?;
        assert_eq!(h.app.editor.mode(), Mode::Insert);
        h.mod_key(encoding).await?;
        assert!(h.in_terminal(), "{encoding:?}: the terminal is focused");
        assert_eq!(h.popups(), 0, "{encoding:?}");
        h.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mod_back_from_the_terminal_opens_no_popup() -> anyhow::Result<()> {
    for encoding in ENCODINGS {
        let mut h = Harness::new()?;
        h.mod_key(encoding).await?;
        assert!(h.in_terminal());
        // the terminal's insert mode: the mod enters its normal mode, the next one hides it
        h.mod_key(encoding).await?;
        assert_eq!(h.popups(), 0, "{encoding:?}: normal mode of the terminal");
        h.mod_key(encoding).await?;
        assert!(!h.in_terminal(), "{encoding:?}: back in the text window");
        assert_eq!(h.popups(), 0, "{encoding:?}: back in the text window");
        h.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_popup_of_the_text_window_closes_when_the_terminal_opens() -> anyhow::Result<()> {
    for encoding in ENCODINGS {
        for insert in [false, true] {
            let mut h = Harness::new()?;
            if insert {
                h.keys("i").await?;
            }
            h.open_popup();
            h.mod_key(encoding).await?;
            assert!(h.in_terminal(), "{encoding:?}: the terminal is focused");
            assert_eq!(h.popups(), 0, "{encoding:?} insert={insert}");
            h.finish().await?;
        }
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_popup_closes_when_the_terminal_is_left() -> anyhow::Result<()> {
    for encoding in ENCODINGS {
        let mut h = Harness::new()?;
        h.mod_key(encoding).await?;
        h.mod_key(encoding).await?; // its normal mode
        h.open_popup();
        h.mod_key(encoding).await?; // hides it
        assert!(!h.in_terminal(), "{encoding:?}");
        assert_eq!(h.popups(), 0, "{encoding:?}");
        h.finish().await?;
    }
    Ok(())
}

/// A hover asked in a text window and answered after the mod switched to the terminal (the
/// server is slow) opens nothing over the terminal; asked and answered in the text window, the
/// same hover opens its popup.
#[tokio::test(flavor = "multi_thread")]
async fn a_hover_answered_after_the_switch_opens_no_popup() {
    use super::codex_facts::Fixture;
    use super::fake_lsp::Script;
    use serde_json::json;
    use vortex_core::Position;

    let script = |_: &std::path::Path| {
        Script::new()
            .capabilities(json!({"hoverProvider": true}))
            .hover(
                json!({"uri_suffix": "lib.rs"}),
                "answer: the documented function",
            )
            .delay("textDocument/hover", 800)
    };
    let mut fixture = Fixture::build(
        &[("src/lib.rs", "pub fn answer() {}\n")],
        Some(&script),
        None,
        "src/lib.rs",
        Position::new(0, 8),
        |_| {},
        |config| config.editor.terminal.shell = vec!["sh".to_string()],
    )
    .await;
    let layers = |fixture: &mut Fixture| fixture.harness.app.compositor_mut().layer_count();
    let base = layers(&mut fixture);
    fixture.keys("<space>k<C-space>").await;
    assert!(vortex_term::terminal::focused(&fixture.harness.app.editor).is_some());
    fixture.harness.pump_for(Duration::from_millis(1500)).await;
    assert_eq!(fixture.log().count("textDocument/hover"), 1);
    assert_eq!(
        layers(&mut fixture),
        base,
        "a popup opened over the terminal"
    );
    // back in the text window (the mod leaves the terminal's insert mode, then the terminal),
    // the hover shows
    fixture.keys("<C-space><C-space>").await;
    assert!(vortex_term::terminal::focused(&fixture.harness.app.editor).is_none());
    fixture.keys("<esc><space>k").await;
    fixture.harness.pump_for(Duration::from_millis(1500)).await;
    assert_eq!(fixture.log().count("textDocument/hover"), 2);
    assert_eq!(layers(&mut fixture), base + 1, "the hover's popup");
    fixture.finish().await;
}
