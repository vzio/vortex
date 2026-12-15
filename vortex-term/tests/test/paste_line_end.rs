//! A line break is a space you can see (this fork). Acting before it (`P`, `i`) works at the end
//! of the line's text; acting after it (`p`, `a`) works after a space at the end of the line.
//! Nothing lands at the start of the next line because the cursor was on a break. Linewise text
//! still goes on the next line.

use super::*;

use vortex_term::application::Application;

/// The text, whether the document is modified, and the primary cursor after `keys` on `start`.
async fn after(start: &str, keys: &str) -> anyhow::Result<(String, bool, usize)> {
    let mut app = AppBuilder::new().with_input_text(start).build()?;
    let seen = std::cell::RefCell::new(None);
    test_key_sequence(
        &mut app,
        Some(keys),
        Some(&|app| *seen.borrow_mut() = Some(state(app))),
        false,
    )
    .await?;
    Ok(seen.into_inner().expect("the keys ran"))
}

fn state(app: &Application) -> (String, bool, usize) {
    let (view, doc) = vortex_view::current_ref!(app.editor);
    let cursor = doc
        .selection(view.id)
        .primary()
        .cursor(doc.text().slice(..));
    (doc.text().to_string(), doc.is_modified(), cursor)
}

/// Like [`after`], on a file holding `content` (so the document starts unmodified, with no
/// history), the cursor at its start.
async fn after_in_file(content: &str, keys: &str) -> anyhow::Result<(String, bool, usize)> {
    let file = temp_file_with_contents(content)?;
    let mut app = AppBuilder::new().with_file(file.path(), None).build()?;
    let seen = std::cell::RefCell::new(None);
    test_key_sequence(
        &mut app,
        Some(keys),
        Some(&|app| *seen.borrow_mut() = Some(state(app))),
        false,
    )
    .await?;
    Ok(seen.into_inner().expect("the keys ran"))
}

async fn text_after(start: &str, keys: &str) -> anyhow::Result<String> {
    Ok(after(start, keys).await?.0)
}

#[tokio::test(flavor = "multi_thread")]
async fn charwise_after_a_line_break_goes_after_a_space() -> anyhow::Result<()> {
    // `gl` then `l`: the cursor on the line break; the pasted text is selected, not the space
    test(("#[ab|]#cd\nef\n", "ygllp", "abcd #[ab|]#\nef\n")).await?;
    // the last line of the file
    test(("#[ab|]#\ncd\n", "yjlp", "ab\ncd #[ab|]#\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn charwise_before_a_line_break_goes_right_before_it() -> anyhow::Result<()> {
    test(("#[ab|]#\ncd\n", "yjlP", "ab\ncd#[ab|]#\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn charwise_in_the_middle_of_a_line_is_unchanged() -> anyhow::Result<()> {
    test(("#[ab|]#cd\n", "yp", "ab#[ab|]#cd\n")).await?;
    test(("#[ab|]#cd\n", "ylp", "abc#[ab|]#d\n")).await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn on_an_empty_line_there_is_no_space() -> anyhow::Result<()> {
    test(("#[ab|]#\n\nz\n", "yjp", "ab\n#[ab|]#\nz\n")).await?;
    test(("#[ab|]#\n\nz\n", "yjP", "ab\n#[ab|]#\nz\n")).await?;
    assert_eq!(text_after("ab\n#[\n|]#z\n", "aX<esc>").await?, "ab\nX\nz\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn after_whitespace_there_is_no_second_space() -> anyhow::Result<()> {
    assert_eq!(text_after("#[ab|]# \ncd\n", "ygllp").await?, "ab ab\ncd\n");
    assert_eq!(
        text_after("#[ab|]#\t\ncd\n", "ygllp").await?,
        "ab\tab\ncd\n"
    );
    assert_eq!(text_after("ab #[\n|]#cd\n", "aX<esc>").await?, "ab X\ncd\n");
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
async fn every_cursor_acts_on_its_own_line() -> anyhow::Result<()> {
    test((
        "#[ab|]#\n#(cd|)#\nef\n",
        "ylp",
        "ab #[ab|]#\ncd #(cd|)#\nef\n",
    ))
    .await?;
    // on a break, on text, on an empty line, after whitespace
    assert_eq!(
        text_after("ab#[\n|]#cd#(e|)#f\n#(\n|)#g #(\n|)#", "aX<esc>").await?,
        "ab X\ncdeXf\nX\ng X\n"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_line_selected_with_x() -> anyhow::Result<()> {
    // `x` selects the line with its break: `p` and `a` act after a space at the end of the line
    assert_eq!(text_after("#[ab|]#\ncd\n", "yxp").await?, "ab ab\ncd\n");
    assert_eq!(text_after("#[ab|]#\ncd\n", "xaX<esc>").await?, "ab X\ncd\n");
    // several lines: the last one
    assert_eq!(
        text_after("#[ab|]#\ncd\nef\n", "yxxp").await?,
        "ab\ncd ab\nef\n"
    );
    assert_eq!(
        text_after("#[ab|]#\ncd\nef\n", "xxaX<esc>").await?,
        "ab\ncd X\nef\n"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn append_after_esc_keeps_typing_after_a_space() -> anyhow::Result<()> {
    // `A…<esc>` leaves the cursor on the break: `a` goes after a space, `i` right before it
    assert_eq!(
        text_after("#[\n|]#", "Afoo<esc>abar<esc>").await?,
        "foo bar\n"
    );
    assert_eq!(
        text_after("#[\n|]#", "Afoo<esc>ibar<esc>").await?,
        "foobar\n"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_space_becomes_real_only_once_text_follows() -> anyhow::Result<()> {
    // nothing typed: the line as it was, not modified, the cursor back on the break
    let (text, modified, cursor) = after_in_file("abcd\nef\n", "glla<esc>").await?;
    assert_eq!((text.as_str(), modified, cursor), ("abcd\nef\n", false, 4));
    // and no step in the history: undo has nothing to take back
    let (text, modified, _) = after_in_file("abcd\nef\n", "xdglla<esc>u").await?;
    assert_eq!((text.as_str(), modified), ("abcd\nef\n", false));
    // text typed then deleted: the space goes with it
    let (text, modified, _) =
        after_in_file("abcd\nef\n", "gllaxy<backspace><backspace><esc>").await?;
    assert_eq!((text.as_str(), modified), ("abcd\nef\n", false));
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_takes_back_the_space_and_the_text_in_one_step() -> anyhow::Result<()> {
    let (text, modified, _) = after_in_file("abcd\nef\n", "gllaxyz<esc>u").await?;
    assert_eq!((text.as_str(), modified), ("abcd\nef\n", false));
    // a register pasted in insert mode goes with the space too
    assert_eq!(
        text_after("#[ab|]#cd\nef\n", "yglla<C-r>\"<esc>").await?,
        "abcd ab\nef\n"
    );
    let (text, modified, _) = after_in_file("abcd\nef\n", "wbyglla<C-r>\"<esc>u").await?;
    assert_eq!((text.as_str(), modified), ("abcd\nef\n", false));
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn at_the_end_of_a_file_without_a_final_newline_append_is_unchanged() -> anyhow::Result<()> {
    // no break to stand on: `a` on the last character types after it
    assert_eq!(text_after("a#[b|]#", "aX<esc>").await?, "abX\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_clipboard_pastes_follow_the_same_rule() -> anyhow::Result<()> {
    test((
        "#[ab|]#cd\nef\n",
        "<space>ygll<space>p",
        "abcd #[ab|]#\nef\n",
    ))
    .await?;
    test((
        "#[ab|]#cd\nef\n",
        "<space>ygll<space>P",
        "abcd#[ab|]#\nef\n",
    ))
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_keeps_line_breaks() -> anyhow::Result<()> {
    // on a break: nothing to replace
    assert_eq!(text_after("#[ab|]#\ncd\n", "gllr-").await?, "ab\ncd\n");
    // over lines selected with `x`: every character but the breaks
    assert_eq!(
        text_after("#[ab|]#\ncd\nef\n", "xxr-").await?,
        "--\n--\nef\n"
    );
    // `r<ret>` still turns characters into breaks
    assert_eq!(text_after("#[ab|]#\ncd\n", "r<ret>").await?, "\n\n\ncd\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn surround_add_leaves_the_indentation_and_the_break_outside() -> anyhow::Result<()> {
    assert_eq!(
        text_after("#[ |]#   let a = 1;\nb\n", "xms(").await?,
        "    (let a = 1;)\nb\n"
    );
    // several lines: from the first line's text to the last line's text
    assert_eq!(
        text_after("#[ |]# a\n  b\nc\n", "xxms{").await?,
        "  {a\n  b}\nc\n"
    );
    // each cursor trims its own selection
    assert_eq!(
        text_after("#[  a\n|]##(  b\n|)#", "ms[").await?,
        "  [a]\n  [b]\n"
    );
    // a break inside a charwise selection stays inside
    assert_eq!(text_after("a#[b\nc|]#d\n", "ms(").await?, "a(b\nc)d\n");
    // only whitespace: wrapped whole, the break still outside; a lone break gets an empty pair
    assert_eq!(text_after("#[ |]#   \nb\n", "xms(").await?, "(    )\nb\n");
    assert_eq!(text_after("a\n#[\n|]#b\n", "ms(").await?, "a\n()\nb\n");
    // every pair, `ms<ret>` too
    assert_eq!(
        text_after("#[ |]# ab\nc\n", "xms<ret>").await?,
        "  \nab\n\nc\n"
    );
    assert_eq!(
        text_after("#[ |]# ab\nc\n", "xms\"").await?,
        "  \"ab\"\nc\n"
    );
    Ok(())
}
