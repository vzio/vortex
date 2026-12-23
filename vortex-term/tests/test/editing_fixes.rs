//! Small rules of editing commands: smart case, reflow of comments and what a save reports.

use super::*;

use vortex_view::doc;

#[tokio::test(flavor = "multi_thread")]
async fn smart_case_leaves_out_the_letters_of_escapes() -> anyhow::Result<()> {
    test((
        "#[x|]#\nFOO.\nfoo.\n",
        "/foo\\W<ret>",
        "x\n#[FOO.|]#\nfoo.\n",
    ))
    .await?;
    Ok(())
}

/// The buffer's text after `keys`, typed into `text`.
async fn text_after(text: &str, keys: &str, expected: &'static str) -> anyhow::Result<()> {
    test_key_sequence(
        &mut AppBuilder::new().with_input_text(text).build()?,
        Some(keys),
        Some(&|app| assert_eq!(doc!(app.editor).text().to_string(), expected)),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn reflow_keeps_the_marker_of_a_one_line_comment() -> anyhow::Result<()> {
    text_after(
        "#[|    // one two three four five six]#\n",
        ":lang rust<ret>:reflow 20<ret>",
        "    // one two three\n    // four five six\n",
    )
    .await?;
    text_after(
        "#[|/// one two three four five six]#\n",
        ":lang rust<ret>:reflow 20<ret>",
        "/// one two three\n/// four five six\n",
    )
    .await?;
    // the selection begins at the marker, the line is indented
    text_after(
        "    #[|// one two three four five six]#\n",
        ":lang rust<ret>:reflow 20<ret>",
        "    // one two three\n    // four five six\n",
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn write_counts_the_lines_of_the_file() -> anyhow::Result<()> {
    for (text, count) in [("a\nb\nc\n", "3L"), ("a\nb", "2L"), ("x\n", "1L")] {
        let file = temp_file_with_contents(text)?;
        test_key_sequence(
            &mut AppBuilder::new().with_file(file.path(), None).build()?,
            Some(":w<ret>"),
            Some(&|app| {
                let (status, _) = app.editor.get_status().unwrap();
                assert!(status.contains(&format!("written, {count} ")), "{status}");
            }),
            false,
        )
        .await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_clipboard_reads_the_primary_selection() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = |name: &str| dir.path().join(name).display().to_string();
    let (system, primary) = (file("system"), file("primary"));
    std::fs::write(&system, "system")?;
    std::fs::write(&primary, "selected")?;

    let config = |primary_commands: &str| -> anyhow::Result<_> {
        let mut config = test_config();
        config.editor.clipboard_provider = toml::from_str::<Holder>(&format!(
            r#"
            [clipboard-provider.custom]
            yank = {{ command = "cat", args = [{system:?}] }}
            paste = {{ command = "tee", args = [{system:?}] }}
            {primary_commands}
            "#
        ))?
        .clipboard_provider;
        Ok(config)
    };

    // its own `yank-primary` is what `"*` reads
    let own = config(&format!(
        r#"yank-primary = {{ command = "cat", args = [{primary:?}] }}"#
    ))?;
    test_with_config(
        AppBuilder::new().with_config(own),
        ("#[\n|]#", "\"*P", "#[selected|]#\n"),
    )
    .await?;

    // without one, `"*` holds what was yanked to it
    test_with_config(
        AppBuilder::new().with_config(config("")?),
        ("#[ab|]#\n", "\"*y;\"*p", "ab#[ab|]#\n"),
    )
    .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Holder {
    clipboard_provider: vortex_view::clipboard::ClipboardProvider,
}

#[tokio::test(flavor = "multi_thread")]
async fn the_symbol_picker_lists_methods() -> anyhow::Result<()> {
    let file = tempfile::Builder::new().suffix(".go").tempfile()?;
    std::fs::write(
        file.path(),
        "package p\n\ntype T struct{}\n\nfunc (t T) Shout() {}\n",
    )?;
    test_key_sequence(
        &mut AppBuilder::new().with_file(file.path(), None).build()?,
        Some("<space>s"),
        Some(&|app| {
            let rows = super::git_log::screen_rows(app);
            assert!(
                rows.iter()
                    .any(|row| row.contains("method") && row.contains("Shout")),
                "{rows:#?}"
            );
        }),
        false,
    )
    .await
}
