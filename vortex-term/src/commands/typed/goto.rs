//! `:goto` with the preview of the line number while it is typed.

use super::*;
use vortex_core::command_line::Args;

/// The primary Selection prior to starting a goto_line_number preview. This is restored when
/// the preview is aborted, or added to the jumplist when it is confirmed.
#[derive(Default)]
struct GotoPreview {
    last_selection: Option<Selection>,
}

fn abort_goto_line_number_preview(cx: &mut compositor::Context) {
    let last_selection = cx
        .editor
        .extensions
        .get_or_default::<GotoPreview>()
        .last_selection
        .take();
    if let Some(last_selection) = last_selection {
        let scrolloff = cx.editor.config().scrolloff;

        let (view, doc) = current!(cx.editor);
        doc.set_selection(view.id, last_selection);
        view.ensure_cursor_in_view(doc, scrolloff);
    }
}

fn update_goto_line_number_preview(cx: &mut compositor::Context, args: Args) -> anyhow::Result<()> {
    let previewing = cx
        .editor
        .extensions
        .get::<GotoPreview>()
        .is_some_and(|preview| preview.last_selection.is_some());
    if !previewing {
        let (view, doc) = current!(cx.editor);
        let selection = doc.selection(view.id).clone();
        cx.editor
            .extensions
            .get_or_default::<GotoPreview>()
            .last_selection = Some(selection);
    }

    let scrolloff = cx.editor.config().scrolloff;
    let line = args[0].parse::<usize>()?;
    goto_line_without_jumplist(
        cx.editor,
        NonZeroUsize::new(line),
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    );

    let (view, doc) = current!(cx.editor);
    view.ensure_cursor_in_view(doc, scrolloff);

    Ok(())
}

pub(in crate::commands) fn goto_line_number(
    cx: &mut compositor::Context,
    args: Args,
    event: PromptEvent,
) -> anyhow::Result<()> {
    // a place in a screen's file: in the hex view, an offset
    if let Some((_, file)) = crate::screens::file(cx.editor) {
        if event == PromptEvent::Validate {
            file.goto(cx.editor, &args[0])?;
        }
        return Ok(());
    }
    match event {
        PromptEvent::Abort => abort_goto_line_number_preview(cx),
        PromptEvent::Validate => {
            // If we are invoked directly via a keybinding, Validate is
            // sent without any prior Update events. Ensure the cursor
            // is moved to the appropriate location.
            update_goto_line_number_preview(cx, args)?;

            let last_selection = cx
                .editor
                .extensions
                .get_or_default::<GotoPreview>()
                .last_selection
                .take()
                .expect("update_goto_line_number_preview should always set last_selection");

            let from = vortex_view::history::Place::Text {
                doc: doc!(cx.editor).id(),
                selection: last_selection,
            };
            cx.editor
                .record_jump(vortex_view::history::Jump::Line, from);
        }

        // When a user hits backspace and there are no numbers left,
        // we can bring them back to their original selection. If they
        // begin typing numbers again, we'll start a new preview session.
        PromptEvent::Update if args.is_empty() => abort_goto_line_number_preview(cx),
        PromptEvent::Update => update_goto_line_number_preview(cx, args)?,
    }

    Ok(())
}
