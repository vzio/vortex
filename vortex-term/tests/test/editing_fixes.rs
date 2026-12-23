//! Small rules of editing commands: smart case, reflow of comments and what a save reports.

use super::*;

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
