//! `p` pastes charwise text right after the cursor's visible character, even when the cursor sits
//! on a line's end (its line break): at the end of that line, not at the start of the next one.
//! Linewise text still goes on the next line.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn charwise_at_the_end_of_a_line_goes_before_the_line_break() -> anyhow::Result<()> {
    // `gl` then `l`: the cursor on the line break
    test(("#[ab|]#cd\nef\n", "ygllp", "abcd#[ab|]#\nef\n")).await?;
    // the last line of the file
    test(("#[ab|]#\ncd\n", "yjlp", "ab\ncd#[ab|]#\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn charwise_in_the_middle_of_a_line_is_unchanged() -> anyhow::Result<()> {
    test(("#[ab|]#cd\n", "yp", "ab#[ab|]#cd\n")).await?;
    test(("#[ab|]#cd\n", "ylp", "abc#[ab|]#d\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn charwise_on_an_empty_line_stays_on_it() -> anyhow::Result<()> {
    test(("#[ab|]#\n\nz\n", "yjp", "ab\n#[ab|]#\nz\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn linewise_still_goes_on_the_next_line() -> anyhow::Result<()> {
    test(("#[a|]#b\ncd\n", "xyp", "ab\n#[ab\n|]#cd\n")).await?;
    // from the line break too
    test(("#[a|]#b\ncd\n", "xyglp", "ab\n#[ab\n|]#cd\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn every_cursor_pastes_at_its_own_line_end() -> anyhow::Result<()> {
    test((
        "#[ab|]#\n#(cd|)#\nef\n",
        "ylp",
        "ab#[ab|]#\ncd#(cd|)#\nef\n",
    ))
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn paste_before_is_unchanged() -> anyhow::Result<()> {
    test(("#[ab|]#\ncd\n", "yjlP", "ab\ncd#[ab|]#\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_clipboard_paste_after_does_the_same() -> anyhow::Result<()> {
    test((
        "#[ab|]#cd\nef\n",
        "<space>ygll<space>p",
        "abcd#[ab|]#\nef\n",
    ))
    .await?;
    Ok(())
}
