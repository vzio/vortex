//! Following a link: `gd` on a link in a Markdown buffer, `Enter` on a link in the render mode.
//! Both resolve with [`super::resolve`]; a wiki link that names several files offers them in a
//! picker, the closest first. A web link is yanked, never opened.

use std::path::{Path, PathBuf};

use vortex_core::Selection;
use vortex_view::{editor::Action, history::Jump, Align, Editor};

use super::{
    parse::{self, Kind, Link},
    resolve::{self, Cache, NameSource, Resolved},
};
use crate::{
    commands::Context,
    compositor::Compositor,
    job,
    markdown_view::is_markdown,
    ui::{overlay::overlaid, Picker, PickerColumn},
};

/// A wiki link whose name isn't found when following it lists the work tree's names again, if
/// they are older than this.
const STALE_NAMES: std::time::Duration = std::time::Duration::from_secs(1);

/// The link under the primary cursor of the focused buffer, if it is Markdown.
pub fn link_at_cursor(editor: &Editor) -> Option<Link> {
    let (view, doc) = vortex_view::current_ref!(editor);
    if !is_markdown(doc) {
        return None;
    }
    let text = doc.text().slice(..);
    let cursor = text.char_to_byte(doc.selection(view.id).primary().cursor(text));
    parse::links(&text.to_string())
        .into_iter()
        .find(|link| link.span.contains(&cursor))
}

/// `gd` on a link of a Markdown buffer: opens what it goes to, at the heading for an anchor, and
/// returns `true`; `false` when the cursor isn't on a link (`gd` asks the language servers).
pub fn goto_definition(cx: &mut Context) -> bool {
    let Some(link) = link_at_cursor(cx.editor) else {
        return false;
    };
    let from = vortex_view::doc!(cx.editor).path().map(Path::to_path_buf);
    follow(cx, link, from, Opener::Editor);
    true
}

/// How a resolved link is opened.
#[derive(Debug, Clone, Copy)]
pub enum Opener {
    /// In the editor, as text, at the heading or line (`gd`).
    Editor,
    /// From the render mode: a Markdown file rendered, at its heading (`Enter`).
    Page,
}

/// Follows `link` of the file `from`: resolves it on a background thread (a wiki link may list
/// the work tree's names), then opens it, or offers the files of a wiki link's name.
pub fn follow(cx: &mut Context, link: Link, from: Option<PathBuf>, opener: Opener) {
    if link.kind == Kind::Web {
        // never opened: no network
        crate::yank_place::yank(cx.editor, vec![link.target]);
        return;
    }
    let cache = Cache::of(cx.editor);
    cx.jobs.callback(async move {
        let resolved = tokio::task::spawn_blocking(move || {
            let (_, root) = resolve::base(from.as_deref());
            let names = NameSource {
                root: &root,
                stale_after: STALE_NAMES,
                cache: &cache,
            };
            let resolved = resolve::resolve(&link, from.as_deref(), &names);
            (link, resolved)
        })
        .await?;
        let call: job::Callback = job::Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                let (link, resolved) = resolved;
                show(editor, compositor, &link, resolved, opener);
            },
        ));
        Ok(call)
    });
}

fn show(
    editor: &mut Editor,
    compositor: &mut Compositor,
    link: &Link,
    resolved: Resolved,
    opener: Opener,
) {
    match resolved {
        Resolved::Web(address) => crate::yank_place::yank(editor, vec![address]),
        Resolved::Missing => editor.set_error(match link.kind {
            Kind::Wiki => format!("No file named {}", link.target),
            _ => format!("No file {}", link.target),
        }),
        Resolved::File { path, anchor } => open(editor, compositor, path, anchor, opener),
        Resolved::Several { paths, anchor } => {
            pick(editor, compositor, link, paths, anchor, opener)
        }
    }
}

/// Opens `path` at `anchor` (a heading of a Markdown file, `L12` of another), recording the jump.
pub fn open(
    editor: &mut Editor,
    compositor: &mut Compositor,
    path: PathBuf,
    anchor: Option<String>,
    opener: Opener,
) {
    if path.is_dir() {
        editor.set_error(format!("{} is a folder", relative(&path)));
        return;
    }
    if let Opener::Page = opener {
        crate::markdown_view::open_link(compositor, editor, path, anchor);
        return;
    }
    let from = editor.place();
    let opened = editor.without_history(|editor| editor.open(&path, Action::Replace));
    if let Err(err) = opened {
        editor.set_error(format!("Failed to open {}: {err}", path.display()));
        return;
    }
    let mut missing = None;
    let line = anchor
        .filter(|anchor| !anchor.is_empty())
        .and_then(|anchor| {
            let doc = vortex_view::doc!(editor);
            let text = doc.text().slice(..);
            let line = if resolve::is_markdown_path(&path) || is_markdown(doc) {
                let source = text.to_string();
                parse::find_heading(&parse::headings(&source), &anchor)
                    .map(|heading| text.byte_to_line(heading.start))
            } else {
                crate::markdown_view::fragment_line(&anchor).map(|line| line - 1)
            };
            if line.is_none() {
                missing = Some(anchor);
            }
            line
        });
    let (view, doc) = vortex_view::current!(editor);
    let text = doc.text().slice(..);
    let line = line.unwrap_or(0).min(text.len_lines().saturating_sub(1));
    doc.set_selection(view.id, Selection::point(text.line_to_char(line)));
    vortex_view::align_view(doc, view, Align::Center);
    editor.record_jump(Jump::Goto, from);
    if let Some(anchor) = missing {
        missing_heading(editor, &anchor, &path);
    }
}

/// Says that the file at `path` has no heading `anchor`.
pub(crate) fn missing_heading(editor: &mut Editor, anchor: &str, path: &Path) {
    editor.set_error(format!("No heading #{anchor} in {}", relative(path)));
}

/// The files of a wiki link's name, closest first: `Enter` opens one.
fn pick(
    editor: &mut Editor,
    compositor: &mut Compositor,
    link: &Link,
    paths: Vec<PathBuf>,
    anchor: Option<String>,
    opener: Opener,
) {
    #[derive(Clone)]
    struct Row {
        path: PathBuf,
        anchor: Option<String>,
        opener: Opener,
    }
    let rows: Vec<Row> = paths
        .into_iter()
        .map(|path| Row {
            path,
            anchor: anchor.clone(),
            opener,
        })
        .collect();
    let info = format!("{} files named {}", rows.len(), link.target);
    let columns = [PickerColumn::new("file", |row: &Row, _| {
        relative(&row.path).into()
    })];
    let picker = Picker::new(columns, 0, rows, (), |cx, row: &Row, _action| {
        let row = row.clone();
        cx.jobs.callback(async move {
            let call: job::Callback = job::Callback::EditorCompositor(Box::new(
                move |editor: &mut Editor, compositor: &mut Compositor| {
                    open(editor, compositor, row.path, row.anchor, row.opener);
                },
            ));
            Ok(call)
        });
    })
    .with_modes()
    .without_header()
    .with_info(info)
    .with_help(
        "Files of a link",
        vec![("link", vec![("Enter", "open it"), ("Esc", "close")])],
    )
    .with_preview(|_editor, row: &Row| Some((row.path.as_path().into(), None)));
    let _ = editor;
    compositor.push(Box::new(overlaid(picker)));
}

/// `path` relative to the working directory, for messages and rows.
pub fn relative(path: &Path) -> String {
    vortex_stdx::path::get_relative_path(path)
        .display()
        .to_string()
}
