//! Guard for "a line break is a space you can see": every command that inserts or replaces text,
//! run with the cursor on a line break, on text, on an empty line and on the break of a line that
//! ends in whitespace. Nothing may land at the start of the next line (`cd` below), except where a
//! row says otherwise. Run with `--nocapture` to see the table.
//!
//! Registers: the app is built first and the registers `"` and `+` are filled directly
//! (`app.editor.registers.write`) before any key is sent, so the cursor and the markup of the
//! start text stay exactly as written. The register holds `ZZ`.

use super::*;

const PLACES: [(&str, &str); 4] = [
    ("break", "ab#[\n|]#cd\n"),
    ("text", "a#[b|]#\ncd\n"),
    ("empty", "ab\n#[\n|]#cd\n"),
    ("ws-break", "ab #[\n|]#cd\n"),
];

/// (name, keys, [result at break, text, empty line, ws-break]).
/// Left as they are, pending the owner's decision (recorded, not endorsed): `c` and `R` on a
/// break replace the break itself, so the lines are joined (`R` also on an empty line and after
/// whitespace, `c` after whitespace); see `known` below. `ms(` on a lone break puts an empty
/// pair before it.
#[rustfmt::skip]
const ROWS: &[(&str, &str, [&str; 4])] = &[
    ("p",       "p",             ["ab ZZ\ncd\n", "abZZ\ncd\n", "ab\nZZ\ncd\n", "ab ZZ\ncd\n"]),
    ("P",       "P",             ["abZZ\ncd\n", "aZZb\ncd\n", "ab\nZZ\ncd\n", "ab ZZ\ncd\n"]),
    ("a X",     "aX<esc>",       ["ab X\ncd\n", "abX\ncd\n", "ab\nX\ncd\n", "ab X\ncd\n"]),
    ("i X",     "iX<esc>",       ["abX\ncd\n", "aXb\ncd\n", "ab\nX\ncd\n", "ab X\ncd\n"]),
    ("R",       "R",             ["abZZcd\n", "aZZ\ncd\n", "ab\nZZcd\n", "ab ZZcd\n"]),
    ("c X",     "cX<esc>",       ["abXcd\n", "aX\ncd\n", "ab\nX\ncd\n", "ab Xcd\n"]),
    ("r-",      "r-",            ["ab\ncd\n", "a-\ncd\n", "ab\n\ncd\n", "ab \ncd\n"]),
    ("ms(",     "ms(",           ["ab()\ncd\n", "a(b)\ncd\n", "ab\n()\ncd\n", "ab ()\ncd\n"]),
    ("space p", "<space>p",      ["ab ZZ\ncd\n", "abZZ\ncd\n", "ab\nZZ\ncd\n", "ab ZZ\ncd\n"]),
    ("space P", "<space>P",      ["abZZ\ncd\n", "aZZb\ncd\n", "ab\nZZ\ncd\n", "ab ZZ\ncd\n"]),
    ("a C-r",   "a<C-r>\"<esc>", ["ab ZZ\ncd\n", "abZZ\ncd\n", "ab\nZZ\ncd\n", "ab ZZ\ncd\n"]),
];

async fn run(start: &str, keys: &str) -> anyhow::Result<String> {
    let mut app = AppBuilder::new().with_input_text(start).build()?;
    for name in ['"', '+'] {
        let _ = app.editor.registers.write(name, vec!["ZZ".to_string()]);
    }
    let seen = std::cell::RefCell::new(None);
    test_key_sequence(
        &mut app,
        Some(keys),
        Some(&|app| {
            let (_, doc) = vortex_view::current_ref!(app.editor);
            *seen.borrow_mut() = Some(doc.text().to_string());
        }),
        false,
    )
    .await?;
    Ok(seen.into_inner().expect("the keys ran"))
}

#[tokio::test(flavor = "multi_thread")]
async fn no_command_puts_text_at_the_start_of_the_next_line() -> anyhow::Result<()> {
    let mut failures = Vec::new();
    println!("{:<8} {:<9} result", "command", "place");
    for (name, keys, expected) in ROWS {
        for (i, (place, start)) in PLACES.iter().enumerate() {
            let got = run(start, keys).await?;
            println!("{name:<8} {place:<9} {got:?}");
            if got != expected[i] {
                failures.push(format!("{name} @ {place}: {got:?} != {:?}", expected[i]));
            }
            // recorded behaviour that touches the next line (see ROWS), not asserted as good
            let known = matches!((*name, i), ("c X", 0 | 3) | ("R", 0 | 2 | 3));
            if !known && !got.contains("\ncd\n") {
                failures.push(format!("{name} @ {place}: next line changed: {got:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
