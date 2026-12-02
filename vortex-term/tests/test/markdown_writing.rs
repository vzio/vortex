//! Markdown writing helpers (this fork), end to end: list continuation on `Enter` and `o`/`O`,
//! the built-in actions of `space a`, format on save with its fallback.

use std::time::Duration;

use vortex_view::doc;

use super::{
    debug::harness::Harness,
    fake_lsp::{fake_languages_toml, Script},
    helpers::{
        test_config, test_key_sequence_with_input_text, test_syntax_loader, test_with_config,
        AppBuilder,
    },
};

fn md() -> AppBuilder {
    AppBuilder::new().with_file("notes.md", None)
}

async fn case(input: &str, keys: &str, output: &str) -> anyhow::Result<()> {
    test_with_config(md(), (input, keys, output)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_continues_bullets_tasks_and_numbers() -> anyhow::Result<()> {
    case("- one#[\n|]#", "i<ret>two<esc>", "- one\n- two#[|\n]#").await?;
    case("* a#[\n|]#", "i<ret>b<esc>", "* a\n* b#[|\n]#").await?;
    case(
        "- [x] done#[\n|]#",
        "i<ret>next<esc>",
        "- [x] done\n- [ ] next#[|\n]#",
    )
    .await?;
    case("1. one#[\n|]#", "i<ret>two<esc>", "1. one\n2. two#[|\n]#").await?;
    case(
        "  1) one#[\n|]#",
        "i<ret>two<esc>",
        "  1) one\n  2) two#[|\n]#",
    )
    .await?;
    case(
        "> quote#[\n|]#",
        "i<ret>more<esc>",
        "> quote\n> more#[|\n]#",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_item_ends_the_list() -> anyhow::Result<()> {
    case("- one\n- #[\n|]#", "i<ret>", "- one\n#[|\n]#").await?;
    case("> - #[\n|]#", "i<ret>", "> #[|\n]#").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn new_items_renumber_the_list() -> anyhow::Result<()> {
    case(
        "1. one#[\n|]#2. two\n   1. nested\n3. three\n",
        "i<ret>new<esc>",
        "1. one\n2. new#[|\n]#3. two\n   1. nested\n4. three\n",
    )
    .await?;
    case(
        "1. one\n2. #[t|]#wo\n3. three\n",
        "O<esc>",
        "1. one\n2. #[\n|]#3. two\n4. three\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn code_blocks_get_a_plain_newline() -> anyhow::Result<()> {
    case(
        "```\n- one#[\n|]#```\n",
        "i<ret>x<esc>",
        "```\n- one\nx#[|\n]#```\n",
    )
    .await?;
    Ok(())
}

/// Runs `keys` on `input` in a Markdown buffer and checks the text only (not the selections).
async fn text(input: &str, keys: &str, output: &str) -> anyhow::Result<()> {
    text_in(md(), input, keys, output).await
}

async fn text_in(builder: AppBuilder, input: &str, keys: &str, output: &str) -> anyhow::Result<()> {
    // (the expected selection is not checked, but the markup needs a primary one)
    let input = if input.contains("#[") {
        input.to_string()
    } else {
        format!("#[|]#{input}")
    };
    let case = super::helpers::TestCase::from((input, keys, format!("#[|]#{output}")));
    let expected = case.out_text.clone();
    test_key_sequence_with_input_text(
        Some(builder.build()?),
        case,
        &|app| assert_eq!(expected, doc!(app.editor).text().to_string()),
        false,
    )
    .await
}

// ---------------------------------------------------------------- list continuation

#[tokio::test(flavor = "multi_thread")]
async fn every_marker_continues() -> anyhow::Result<()> {
    text("- a#[\n|]#", "i<ret>b<esc>", "- a\n- b\n").await?;
    text("* a#[\n|]#", "i<ret>b<esc>", "* a\n* b\n").await?;
    text("+ a#[\n|]#", "i<ret>b<esc>", "+ a\n+ b\n").await?;
    text("1. a#[\n|]#", "i<ret>b<esc>", "1. a\n2. b\n").await?;
    text("1) a#[\n|]#", "i<ret>b<esc>", "1) a\n2) b\n").await?;
    text("9. a#[\n|]#", "i<ret>b<esc>", "9. a\n10. b\n").await?;
    text("- [ ] a#[\n|]#", "i<ret>b<esc>", "- [ ] a\n- [ ] b\n").await?;
    text("- [x] a#[\n|]#", "i<ret>b<esc>", "- [x] a\n- [ ] b\n").await?;
    text("* [X] a#[\n|]#", "i<ret>b<esc>", "* [X] a\n* [ ] b\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_items_continue_at_their_indentation() -> anyhow::Result<()> {
    text("- a\n  - b#[\n|]#", "i<ret>c<esc>", "- a\n  - b\n  - c\n").await?;
    text(
        "1. a\n   1. b#[\n|]#2. c\n",
        "i<ret>x<esc>",
        "1. a\n   1. b\n   2. x\n2. c\n",
    )
    .await?;
    text("  - a#[\n|]#", "i<ret>b<esc>", "  - a\n  - b\n").await?;
    text("   - a#[\n|]#", "i<ret>b<esc>", "   - a\n   - b\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_item_ends_the_list_at_every_level() -> anyhow::Result<()> {
    text("- a\n- #[\n|]#", "i<ret>", "- a\n\n").await?;
    text("1. a\n2. #[\n|]#", "i<ret>", "1. a\n\n").await?;
    text("- [ ] a\n- [ ] #[\n|]#", "i<ret>", "- [ ] a\n\n").await?;
    // nested: only the innermost marker goes, the indentation stays
    text("- a\n  - #[\n|]#", "i<ret>", "- a\n  \n").await?;
    // inside a quote
    text("> - a\n> - #[\n|]#", "i<ret>", "> - a\n> \n").await?;
    text("> a\n> #[\n|]#", "i<ret>", "> a\n\n").await?;
    text("> #[\n|]#", "i<ret>", "\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_item_does_not_add_a_line() -> anyhow::Result<()> {
    // the line count stays: two lines before, two after
    text("a\n- #[\n|]#", "i<ret>", "a\n\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn renumbering_touches_only_the_list_at_that_level() -> anyhow::Result<()> {
    // insert in the middle
    text(
        "1. a#[\n|]#2. b\n3. c\n",
        "i<ret>x<esc>",
        "1. a\n2. x\n3. b\n4. c\n",
    )
    .await?;
    // the nested list is untouched, the following items of the level shift
    text(
        "1. a#[\n|]#2. b\n   1. n1\n   2. n2\n3. c\n",
        "i<ret>x<esc>",
        "1. a\n2. x\n3. b\n   1. n1\n   2. n2\n4. c\n",
    )
    .await?;
    // an item of the nested list renumbers the nested list only
    text(
        "1. a\n   1. n1#[\n|]#   2. n2\n2. b\n",
        "i<ret>x<esc>",
        "1. a\n   1. n1\n   2. x\n   3. n2\n2. b\n",
    )
    .await?;
    // a later, separate list is untouched
    text(
        "1. a#[\n|]#2. b\n\npara\n\n5. q\n6. r\n",
        "i<ret>x<esc>",
        "1. a\n2. x\n3. b\n\npara\n\n5. q\n6. r\n",
    )
    .await?;
    // `)` lists too
    text("1) a#[\n|]#2) b\n", "i<ret>x<esc>", "1) a\n2) x\n3) b\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_of_one_number_is_not_renumbered() -> anyhow::Result<()> {
    text(
        "1. a#[\n|]#1. b\n1. c\n",
        "i<ret>x<esc>",
        "1. a\n1. x\n1. b\n1. c\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_in_the_middle_of_an_item_splits_it() -> anyhow::Result<()> {
    // the space at the split is dropped
    text("- hello#[ |]#world\n", "i<ret>", "- hello\n- world\n").await?;
    text("- hello #[w|]#orld\n", "i<ret>", "- hello\n- world\n").await?;
    text(
        "- [ ] hello#[ |]#world\n",
        "i<ret>",
        "- [ ] hello\n- [ ] world\n",
    )
    .await?;
    text("1. ab#[ |]#cd\n2. ef\n", "i<ret>", "1. ab\n2. cd\n3. ef\n").await?;
    text("> hello#[ |]#world\n", "i<ret>", "> hello\n> world\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_inside_the_leader_is_a_plain_newline() -> anyhow::Result<()> {
    text("#[-|]# foo\n", "i<ret>", "\n- foo\n").await?;
    text("1. foo\n#[2|]#. bar\n", "i<ret>", "1. foo\n\n2. bar\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn block_quotes_continue_and_end() -> anyhow::Result<()> {
    text("> a#[\n|]#", "i<ret>b<esc>", "> a\n> b\n").await?;
    text("> > a#[\n|]#", "i<ret>b<esc>", "> > a\n> > b\n").await?;
    text("> a\n> #[\n|]#", "i<ret>", "> a\n\n").await?;
    text("> - a#[\n|]#", "i<ret>b<esc>", "> - a\n> - b\n").await?;
    text("> 1. a#[\n|]#", "i<ret>b<esc>", "> 1. a\n> 2. b\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_special_in_code_or_front_matter() -> anyhow::Result<()> {
    // a fenced code block
    text(
        "```\n- one#[\n|]#```\n",
        "i<ret>x<esc>",
        "```\n- one\nx\n```\n",
    )
    .await?;
    text(
        "~~~\n1. one#[\n|]#~~~\n",
        "i<ret>x<esc>",
        "~~~\n1. one\nx\n~~~\n",
    )
    .await?;
    text(
        "```\n> one#[\n|]#```\n",
        "i<ret>x<esc>",
        "```\n> one\nx\n```\n",
    )
    .await?;
    // an indented code block (the plain newline keeps the indentation, as before)
    text(
        "para\n\n    - one#[\n|]#",
        "i<ret>x<esc>",
        "para\n\n    - one\n    x\n",
    )
    .await?;
    // front matter, YAML and TOML
    text(
        "---\nitems:\n- one#[\n|]#---\n\nbody\n",
        "i<ret>x<esc>",
        "---\nitems:\n- one\nx\n---\n\nbody\n",
    )
    .await?;
    text(
        "---\n- one#[\n|]#---\n\nbody\n",
        "i<ret>x<esc>",
        "---\n- one\nx\n---\n\nbody\n",
    )
    .await?;
    text(
        "+++\nx = [\n- one#[\n|]#+++\n\nbody\n",
        "i<ret>x<esc>",
        "+++\nx = [\n- one\nx\n+++\n\nbody\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_code_block_lists_continue_again() -> anyhow::Result<()> {
    text(
        "```\ncode\n```\n\n- a#[\n|]#",
        "i<ret>b<esc>",
        "```\ncode\n```\n\n- a\n- b\n",
    )
    .await?;
    text(
        "---\ntitle: a\n---\n\n- a#[\n|]#",
        "i<ret>b<esc>",
        "---\ntitle: a\n---\n\n- a\n- b\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn each_cursor_continues_its_own_item() -> anyhow::Result<()> {
    text(
        "- a#[\n|]#- b#(\n|)#",
        "i<ret>x<esc>",
        "- a\n- x\n- b\n- x\n",
    )
    .await?;
    // bullets and numbers
    text(
        "- a#[\n|]#\n1. b#(\n|)#",
        "i<ret>x<esc>",
        "- a\n- x\n1. b\n2. x\n",
    )
    .await?;
    // two cursors in one ordered list renumber it correctly
    text(
        "1. a#[\n|]#2. b#(\n|)#3. c\n",
        "i<ret>x<esc>",
        "1. a\n2. x\n3. b\n4. x\n5. c\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn o_and_big_o_continue_the_item() -> anyhow::Result<()> {
    text("- a\n- b\n", "ox<esc>", "- a\n- x\n- b\n").await?;
    text("- a\n- b\n", "Ox<esc>", "- x\n- a\n- b\n").await?;
    text("- a\n- b\n", "jox<esc>", "- a\n- b\n- x\n").await?;
    text("- [x] a\n", "ox<esc>", "- [x] a\n- [ ] x\n").await?;
    text("> a\n", "ox<esc>", "> a\n> x\n").await?;
    text("1. a\n2. b\n3. c\n", "ox<esc>", "1. a\n2. x\n3. b\n4. c\n").await?;
    text("1. a\n2. b\n3. c\n", "jOx<esc>", "1. a\n2. x\n3. b\n4. c\n").await?;
    // above the first item
    text("1. a\n2. b\n", "Ox<esc>", "1. x\n2. a\n3. b\n").await?;
    // nested
    text(
        "1. a\n   1. n\n2. b\n",
        "jox<esc>",
        "1. a\n   1. n\n   2. x\n2. b\n",
    )
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn o_with_a_count_opens_numbered_items() -> anyhow::Result<()> {
    text("1. a\n2. b\n", "3ox<esc>", "1. a\n2. x\n3. x\n4. x\n5. b\n").await?;
    text("- a\n", "3ox<esc>", "- a\n- x\n- x\n- x\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn o_in_code_is_plain() -> anyhow::Result<()> {
    text("```\n- a\n```\n", "2Gox<esc>", "```\n- a\nx\n```\n").await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn one_undo_step_restores_the_text_and_the_numbers() -> anyhow::Result<()> {
    // (a buffer loaded from a file, so that undo stops at the file's text)
    let original = "1. a\n2. b\n   1. n\n3. c\n";
    let continued = "1. a\n2. x\n3. b\n   1. n\n4. c\n";
    let mut ed = Editing::new(original, None).await?;
    ed.keys("A<ret>x<esc>").await?;
    assert_eq!(ed.text(), continued);
    ed.keys("u").await?;
    assert_eq!(ed.text(), original);
    // redo brings it all back at once
    ed.keys("U").await?;
    assert_eq!(ed.text(), continued);
    ed.finish().await?;

    // `o` and the splitting of an item too
    let mut ed = Editing::new("1. a\n2. b\n3. c\n", None).await?;
    ed.keys("ox<esc>").await?;
    assert_eq!(ed.text(), "1. a\n2. x\n3. b\n4. c\n");
    ed.keys("u").await?;
    assert_eq!(ed.text(), "1. a\n2. b\n3. c\n");
    ed.finish().await?;

    let mut ed = Editing::new("1. ab cd\n2. ef\n", None).await?;
    ed.keys("fbli<ret><esc>").await?;
    assert_eq!(ed.text(), "1. ab\n2. cd\n3. ef\n");
    ed.keys("u").await?;
    assert_eq!(ed.text(), "1. ab cd\n2. ef\n");
    ed.finish().await?;

    // an empty item ending the list
    let mut ed = Editing::new("- a\n- \n", None).await?;
    ed.keys("jA<ret><esc>").await?;
    assert_eq!(ed.text(), "- a\n\n");
    ed.keys("u").await?;
    assert_eq!(ed.text(), "- a\n- \n");
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn other_buffers_are_unaffected() -> anyhow::Result<()> {
    for name in ["foo.txt", "foo.rs"] {
        let builder = AppBuilder::new().with_file(name, None);
        text_in(builder, "- a#[\n|]#", "i<ret>b<esc>", "- a\nb\n").await?;
        let builder = AppBuilder::new().with_file(name, None);
        text_in(builder, "1. a#[\n|]#", "i<ret>b<esc>", "1. a\nb\n").await?;
        let builder = AppBuilder::new().with_file(name, None);
        text_in(builder, "- a\n", "ob<esc>", "- a\nb\n").await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn continue_comments_false_turns_it_off() -> anyhow::Result<()> {
    let mut config = test_config();
    config.editor.continue_comments = false;
    let builder = || {
        AppBuilder::new()
            .with_config(config.clone())
            .with_file("notes.md", None)
    };
    text_in(builder(), "- a#[\n|]#", "i<ret>b<esc>", "- a\nb\n").await?;
    text_in(builder(), "1. a\n2. b\n", "ox<esc>", "1. a\nx\n2. b\n").await?;
    // and on by default
    text("- a#[\n|]#", "i<ret>b<esc>", "- a\n- b\n").await?;
    Ok(())
}

// ---------------------------------------------------------------- the built-in actions

/// A harness on `notes.md` (in a temp dir) with `contents` and, when `script` is given, the fake
/// language server of that script on Markdown.
struct Editing {
    harness: Harness,
    _dir: tempfile::TempDir,
}

impl Editing {
    async fn new(contents: &str, server: Option<Script>) -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("notes.md");
        std::fs::write(&file, contents)?;
        let mut config = test_config();
        let mut builder = AppBuilder::new().with_file(&file, None);
        if let Some(script) = &server {
            let path = script.write(dir.path());
            config.editor.lsp.enable = true;
            builder = builder.with_lang_loader(test_syntax_loader(Some(fake_languages_toml(
                &path, "markdown",
            ))));
        }
        let mut harness = Harness::new(builder.with_config(config))?;
        // (a view that was never drawn has no room: `j` does not move in it)
        harness.app.resize_screen(100, 30);
        harness.pump_for(Duration::from_millis(50)).await;
        harness.keys("<esc>").await?;
        if server.is_some() {
            harness
                .until("the fake language server is initialized", |app| {
                    app.editor
                        .language_servers
                        .iter_clients()
                        .any(|client| client.is_initialized())
                })
                .await;
        }
        Ok(Self { harness, _dir: dir })
    }

    fn text(&self) -> String {
        doc!(self.harness.app.editor).text().to_string()
    }

    fn status(&self) -> Option<String> {
        self.harness
            .app
            .editor
            .get_status()
            .map(|(message, _)| message.to_string())
    }

    fn register(&mut self, name: char, value: &str) {
        self.harness
            .app
            .editor
            .registers
            .write(name, vec![value.to_string()])
            .unwrap();
    }

    async fn keys(&mut self, keys: &str) -> anyhow::Result<()> {
        self.harness.keys(keys).await
    }

    /// The rows of the screen with the menu of `space a`, once it is up (waits for `title`).
    async fn menu_rows(&mut self, title: &str) -> Vec<String> {
        let title = title.to_string();
        let start = std::time::Instant::now();
        loop {
            let rows = self.harness.rows();
            if rows.iter().any(|row| row.contains(&title)) {
                return rows;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "no menu with {title:?}:\n{}",
                rows.join("\n")
            );
            self.harness.pump_for(Duration::from_millis(50)).await;
        }
    }

    /// Whether the menu of `space a` is open (after pumping the editor for a moment).
    async fn menu_is_open(&mut self) -> bool {
        self.harness.pump_for(Duration::from_millis(300)).await;
        self.harness
            .rows()
            .iter()
            .any(|row| row.contains("built-in"))
    }

    async fn finish(self) -> anyhow::Result<()> {
        self.harness.finish().await
    }
}

fn row_with<'a>(rows: &'a [String], text: &str) -> (usize, &'a str) {
    rows.iter()
        .enumerate()
        .find(|(_, row)| row.contains(text))
        .map(|(y, row)| (y, row.as_str()))
        .unwrap_or_else(|| panic!("no row with {text:?}:\n{}", rows.join("\n")))
}

fn fake_server_script() -> Script {
    Script::new()
        .capabilities(serde_json::json!({"codeActionProvider": true}))
        .code_action(
            serde_json::json!({"uri_suffix": "notes.md"}),
            serde_json::json!([{"title": "Server action", "command": "fake.noop"}]),
        )
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_lists_built_in_and_server_actions_together() -> anyhow::Result<()> {
    let mut ed = Editing::new("- [ ] one\n", Some(fake_server_script())).await?;
    ed.keys("<space>a").await?;
    let rows = ed.menu_rows("Server action").await;
    let (toggle_y, toggle) = row_with(&rows, "Toggle task");
    let (server_y, server) = row_with(&rows, "Server action");
    assert!(toggle.contains("built-in"), "{toggle:?}");
    assert!(!toggle.contains("fake"), "{toggle:?}");
    assert!(server.contains("fake"), "{server:?}");
    assert!(!server.contains("built-in"), "{server:?}");
    // built-in actions first
    assert!(toggle_y < server_y, "{}", rows.join("\n"));
    // the first (the built-in) is pre-selected: Enter runs it
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), "- [x] one\n");
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_has_the_server_actions_when_no_built_in_applies() -> anyhow::Result<()> {
    let mut ed = Editing::new("plain text\n", Some(fake_server_script())).await?;
    ed.keys("<space>a").await?;
    let rows = ed.menu_rows("Server action").await;
    assert!(row_with(&rows, "Server action").1.contains("fake"));
    assert!(!rows.iter().any(|row| row.contains("Toggle task")));
    assert!(!rows.iter().any(|row| row.contains("built-in")));
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_lists_built_in_actions_alone_with_no_server() -> anyhow::Result<()> {
    let mut ed = Editing::new("- [ ] one\n", None).await?;
    ed.keys("<space>a").await?;
    let rows = ed.menu_rows("Toggle task").await;
    assert!(row_with(&rows, "Toggle task").1.contains("built-in"));
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn no_server_and_no_built_in_action_is_the_old_error() -> anyhow::Result<()> {
    let mut ed = Editing::new("plain text\n", None).await?;
    ed.keys("<space>a").await?;
    assert_eq!(
        ed.status().as_deref(),
        Some("No actions here: no language server offers any, nor Vortex")
    );
    assert!(!ed.menu_is_open().await);
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_flips_the_item_under_the_cursor() -> anyhow::Result<()> {
    let mut ed = Editing::new("- [ ] one\n- [ ] two\n- [x] three\n", None).await?;
    ed.keys("j<space>a").await?;
    ed.menu_rows("Toggle task").await;
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), "- [ ] one\n- [x] two\n- [x] three\n");
    // and back
    ed.keys("<space>a").await?;
    ed.menu_rows("Toggle task").await;
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), "- [ ] one\n- [ ] two\n- [x] three\n");
    // one undo step per toggle
    ed.keys("u").await?;
    assert_eq!(ed.text(), "- [ ] one\n- [x] two\n- [x] three\n");
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_flips_each_line_of_a_selection_on_its_own() -> anyhow::Result<()> {
    let mut ed = Editing::new(
        "- [ ] one\n- [x] two\nnot a task\n  - [ ] three\n* [X] four\n",
        None,
    )
    .await?;
    ed.keys("%<space>a").await?;
    ed.menu_rows("Toggle task").await;
    ed.keys("<ret>").await?;
    assert_eq!(
        ed.text(),
        "- [x] one\n- [ ] two\nnot a task\n  - [x] three\n* [ ] four\n"
    );
    // a single undo step
    ed.keys("u").await?;
    assert_eq!(
        ed.text(),
        "- [ ] one\n- [x] two\nnot a task\n  - [ ] three\n* [X] four\n"
    );
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_with_a_line_selection_of_two_lines() -> anyhow::Result<()> {
    let mut ed = Editing::new("- [ ] a\n- [ ] b\n- [ ] c\n", None).await?;
    ed.keys("xx<space>a").await?;
    ed.menu_rows("Toggle task").await;
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), "- [x] a\n- [x] b\n- [ ] c\n");
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_is_not_offered_without_a_task_line() -> anyhow::Result<()> {
    // a bullet that is not a task, with no server: the old error
    let mut ed = Editing::new("- one\n- [ ] two\n", None).await?;
    ed.keys("<space>a").await?;
    assert_eq!(
        ed.status().as_deref(),
        Some("No actions here: no language server offers any, nor Vortex")
    );
    assert!(!ed.menu_is_open().await);
    // with the cursor on the task line it is
    ed.keys("j<space>a").await?;
    ed.menu_rows("Toggle task").await;
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_is_not_offered_in_a_code_block() -> anyhow::Result<()> {
    let mut ed = Editing::new("```\n- [ ] one\n```\n", None).await?;
    ed.keys("j<space>a").await?;
    assert_eq!(
        ed.status().as_deref(),
        Some("No actions here: no language server offers any, nor Vortex")
    );
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_task_is_not_offered_in_other_buffers() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "- [ ] one\n")?;
    let mut harness = Harness::new(AppBuilder::new().with_file(&file, None))?;
    harness.keys("<space>a").await?;
    assert_eq!(
        harness
            .app
            .editor
            .get_status()
            .map(|(message, _)| message.to_string())
            .as_deref(),
        Some("No actions here: no language server offers any, nor Vortex")
    );
    harness.finish().await
}

const URL: &str = "https://example.com/page?a=b#c";

#[tokio::test(flavor = "multi_thread")]
async fn make_a_link_wraps_the_selection() -> anyhow::Result<()> {
    let mut ed = Editing::new("see the docs here\n", None).await?;
    ed.register('"', URL);
    // select "docs"
    ed.keys("%sdocs<ret><space>a").await?;
    let rows = ed.menu_rows("Make a link").await;
    assert!(row_with(&rows, "Make a link").1.contains("built-in"));
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), format!("see the [docs]({URL}) here\n"));
    // one undo step
    ed.keys("u").await?;
    assert_eq!(ed.text(), "see the docs here\n");
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn make_a_link_trims_the_selection_and_links_each_one() -> anyhow::Result<()> {
    let mut ed = Editing::new("one two three\n", None).await?;
    ed.register('"', "mailto:me@example.com");
    // select the words "one" and "two" with their spaces: `s` splits the selection of the line
    ed.keys("x_s\\w+<ret><space>a").await?;
    ed.menu_rows("Make a link").await;
    ed.keys("<ret>").await?;
    assert_eq!(
        ed.text(),
        "[one](mailto:me@example.com) [two](mailto:me@example.com) [three](mailto:me@example.com)\n"
    );
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn make_a_link_trims_whitespace_around_the_text() -> anyhow::Result<()> {
    let mut ed = Editing::new("a docs b\n", None).await?;
    ed.register('"', URL);
    // " docs " with its spaces: from the space after `a` to the one before `b`
    ed.keys("%s docs <ret><space>a").await?;
    ed.menu_rows("Make a link").await;
    ed.keys("<ret>").await?;
    assert_eq!(ed.text(), format!("a [docs]({URL}) b\n"));
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn make_a_link_takes_the_url_from_a_yank() -> anyhow::Result<()> {
    let mut ed = Editing::new("https://rust-lang.org\nthe language\n", None).await?;
    // yank the URL (the first line, without its end), then select "language"
    ed.keys("x_y").await?;
    // select "the language"
    ed.keys("jx_<space>a").await?;
    let rows = ed.menu_rows("Make a link").await;
    assert!(row_with(&rows, "Make a link").1.contains("built-in"));
    ed.keys("<ret>").await?;
    assert_eq!(
        ed.text(),
        "https://rust-lang.org\n[the language](https://rust-lang.org)\n"
    );
    ed.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn make_a_link_needs_a_selection_and_a_url() -> anyhow::Result<()> {
    // a URL but only a cursor (one character)
    let mut ed = Editing::new("some text here\n", None).await?;
    ed.register('"', URL);
    ed.keys("<space>a").await?;
    assert_eq!(
        ed.status().as_deref(),
        Some("No actions here: no language server offers any, nor Vortex")
    );
    assert!(!ed.menu_is_open().await);
    ed.finish().await?;

    // a selection but text that is not a URL
    for value in ["just some words", "example.com", "https://a.b c", ""] {
        let mut ed = Editing::new("some text here\n", None).await?;
        ed.register('"', value);
        ed.keys("e<space>a").await?;
        assert_eq!(
            ed.status().as_deref(),
            Some("No actions here: no language server offers any, nor Vortex"),
            "{value:?}"
        );
        assert!(!ed.menu_is_open().await, "{value:?}");
        ed.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn pasting_a_url_does_not_make_a_link() -> anyhow::Result<()> {
    let mut ed = Editing::new("some text\n", None).await?;
    ed.register('"', URL);
    // replace the selection "some" by the register (`R`): the text is replaced, not linked
    ed.keys("eR").await?;
    assert_eq!(ed.text(), format!("{URL} text\n"));
    ed.finish().await?;

    // `p` pastes it after the cursor as it is
    let mut ed = Editing::new("some text\n", None).await?;
    ed.register('"', URL);
    ed.keys("p").await?;
    assert_eq!(ed.text(), format!("s{URL}ome text\n"));
    ed.finish().await
}

// ---------------------------------------------------------------- format on save

const TABLE: &str = "|a|b|\n|-|-|\n|long cell|2|\n";
const ALIGNED: &str = "| a         | b   |\n| --------- | --- |\n| long cell | 2   |\n";

/// A language config for `name` with this formatter.
fn formatter(name: &str, command: &str, args: &[&str]) -> String {
    let args = args
        .iter()
        .map(|arg| format!("{arg:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[[language]]\nname = {name:?}\nformatter = {{ command = {command:?}, args = [{args}] }}\n"
    )
}

/// `notes.md` (or `file`) with `contents` and a language config; the real formatter is never
/// used.
async fn saving(
    file: &str,
    config: &str,
    contents: &str,
) -> anyhow::Result<(Harness, std::path::PathBuf, tempfile::TempDir)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(file);
    std::fs::write(&path, contents)?;
    let builder = AppBuilder::new()
        .with_file(&path, None)
        .with_lang_loader(test_syntax_loader(Some(config.to_string())));
    let mut harness = Harness::new(builder)?;
    // (the first key of a fresh harness is lost to `j`-like motions: start with a no-op)
    harness.keys("<esc>").await?;
    Ok((harness, path, dir))
}

async fn status_after(harness: &mut Harness, keys: &str, what: &str) -> String {
    harness.keys(keys).await.unwrap();
    harness
        .until(what, |app| {
            app.editor
                .get_status()
                .is_some_and(|(message, _)| message.contains(what))
        })
        .await;
    harness
        .app
        .editor
        .get_status()
        .map(|(message, _)| message.to_string())
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_formatter_is_used_when_it_works() -> anyhow::Result<()> {
    let config = formatter("markdown", "sh", &["-c", "tr a-z A-Z"]);
    let (mut harness, path, _dir) = saving("notes.md", &config, TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, TABLE.to_uppercase());
    // no note, and the tables are not aligned by the fallback
    assert!(!status.contains("tables aligned"), "{status}");
    assert!(!status.ends_with(')'), "{status}");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_formatter_aligns_the_tables() -> anyhow::Result<()> {
    let config = formatter("markdown", "vx-no-such-formatter", &[]);
    let (mut harness, path, _dir) = saving("notes.md", &config, TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, ALIGNED);
    assert!(
        status.ends_with("(vx-no-such-formatter not found: tables aligned)"),
        "{status}"
    );
    // the buffer has the aligned text too, and is not modified
    assert_eq!(doc!(harness.app.editor).text().to_string(), ALIGNED);
    assert!(!doc!(harness.app.editor).is_modified());
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_formatter_aligns_the_tables() -> anyhow::Result<()> {
    let config = formatter("markdown", "sh", &["-c", "exit 1"]);
    let (mut harness, path, _dir) = saving("notes.md", &config, TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, ALIGNED);
    assert!(status.ends_with("(sh failed: tables aligned)"), "{status}");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fallback_changes_nothing_but_the_tables() -> anyhow::Result<()> {
    let config = formatter("markdown", "vx-no-such-formatter", &[]);
    let contents = "# Title\n\n*  loose   spacing  \n\n|a|b|\n|-|-|\n|1|2|\n\n```\n|x|y|\n|-|-|\n```\n\ntrailing   \n";
    let (mut harness, path, _dir) = saving("notes.md", &config, contents).await?;
    status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(
        std::fs::read_to_string(&path)?,
        "# Title\n\n*  loose   spacing  \n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n\n```\n|x|y|\n|-|-|\n```\n\ntrailing   \n"
    );
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fallback_keeps_alignment_colons_and_measures_wide_characters() -> anyhow::Result<()> {
    let config = formatter("markdown", "vx-no-such-formatter", &[]);
    let contents = "|名前|n|\n|:-|-:|\n|ab|10|\n";
    let (mut harness, path, _dir) = saving("notes.md", &config, contents).await?;
    status_after(&mut harness, ":w<ret>", "written").await;
    let written = std::fs::read_to_string(&path)?;
    // the first column is as wide as the two wide characters (4), the delimiter row keeps its colons
    assert_eq!(written, "| 名前 |   n |\n| :--- | --: |\n| ab   |  10 |\n");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn no_format_skips_the_formatter_and_the_fallback() -> anyhow::Result<()> {
    for (command, args) in [
        ("vx-no-such-formatter", vec![]),
        ("sh", vec!["-c", "exit 1"]),
        ("sh", vec!["-c", "tr a-z A-Z"]),
    ] {
        let config = formatter("markdown", command, &args);
        let (mut harness, path, _dir) = saving("notes.md", &config, TABLE).await?;
        let status = status_after(&mut harness, ":w --no-format<ret>", "written").await;
        assert_eq!(std::fs::read_to_string(&path)?, TABLE, "{command} {args:?}");
        assert!(!status.contains("tables aligned"), "{status}");
        harness.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn other_languages_keep_their_behaviour() -> anyhow::Result<()> {
    // a failing formatter: the file is written unchanged, no table alignment
    let config = formatter("rust", "sh", &["-c", "exit 1"]);
    let (mut harness, path, _dir) = saving("notes.rs", &config, TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, TABLE);
    assert!(!status.contains("tables aligned"), "{status}");
    harness.finish().await?;

    // a missing one too
    let config = formatter("rust", "vx-no-such-formatter", &[]);
    let (mut harness, path, _dir) = saving("notes.rs", &config, TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, TABLE);
    assert!(!status.contains("tables aligned"), "{status}");
    harness.finish().await?;

    // and a plain text file with no formatter at all
    let (mut harness, path, _dir) = saving("notes.txt", "", TABLE).await?;
    let status = status_after(&mut harness, ":w<ret>", "written").await;
    assert_eq!(std::fs::read_to_string(&path)?, TABLE);
    assert!(!status.contains("tables aligned"), "{status}");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn format_without_a_formatter_aligns_the_tables() -> anyhow::Result<()> {
    let config = formatter("markdown", "vx-no-such-formatter", &[]);
    let (mut harness, path, _dir) = saving("notes.md", &config, TABLE).await?;
    let status = status_after(&mut harness, ":format<ret>", "tables aligned").await;
    assert_eq!(status, "vx-no-such-formatter not found: tables aligned");
    assert_eq!(doc!(harness.app.editor).text().to_string(), ALIGNED);
    // not saved by :format
    assert_eq!(std::fs::read_to_string(&path)?, TABLE);
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tables_align_before_saving_a_modified_buffer() -> anyhow::Result<()> {
    let config = formatter("markdown", "vx-no-such-formatter", &[]);
    let (mut harness, path, _dir) = saving("notes.md", &config, "|a|b|\n|-|-|\n").await?;
    harness.keys("<esc>jo|longer|2|<esc>:w<ret>").await?;
    harness
        .until("written", |app| {
            app.editor
                .get_status()
                .is_some_and(|(message, _)| message.contains("written"))
        })
        .await;
    assert_eq!(
        std::fs::read_to_string(&path)?,
        "| a      | b   |\n| ------ | --- |\n| longer | 2   |\n"
    );
    harness.finish().await
}
