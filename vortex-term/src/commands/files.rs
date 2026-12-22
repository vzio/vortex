//! File pickers and explorers, the buffer picker and the changed-file picker.

use super::*;

pub(super) fn file_picker(cx: &mut Context) {
    let root = find_workspace().0;
    if !root.exists() {
        cx.editor.set_error("Workspace directory does not exist");
        return;
    }
    let picker = ui::file_picker(cx.editor, root);
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(super) fn file_picker_in_current_buffer_directory(cx: &mut Context) {
    let doc_dir = doc!(cx.editor)
        .path()
        .and_then(|path| path.parent().map(|path| path.to_path_buf()));

    let path = match doc_dir {
        Some(path) => path,
        None => {
            let cwd = vortex_stdx::env::current_working_dir();
            if !cwd.exists() {
                cx.editor.set_error(
                    "Current buffer has no parent and current working directory does not exist",
                );
                return;
            }
            cx.editor.set_error(
                "Current buffer has no parent, opening file picker in current working directory",
            );
            cwd
        }
    };

    let picker = ui::file_picker(cx.editor, path);
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(super) fn file_picker_in_current_directory(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }
    let picker = ui::file_picker(cx.editor, cwd);
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(super) fn file_explorer(cx: &mut Context) {
    let root = find_workspace().0;
    if !root.exists() {
        cx.editor.set_error("Workspace directory does not exist");
        return;
    }

    if let Ok(picker) = ui::file_explorer(root, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

pub(super) fn file_explorer_in_current_buffer_directory(cx: &mut Context) {
    let doc_dir = doc!(cx.editor)
        .path()
        .and_then(|path| path.parent().map(|path| path.to_path_buf()));

    let path = match doc_dir {
        Some(path) => path,
        None => {
            let cwd = vortex_stdx::env::current_working_dir();
            if !cwd.exists() {
                cx.editor.set_error(
                    "Current buffer has no parent and current working directory does not exist",
                );
                return;
            }
            cx.editor.set_error(
                "Current buffer has no parent, opening file explorer in current working directory",
            );
            cwd
        }
    };

    if let Ok(picker) = ui::file_explorer(path, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

pub(super) fn file_explorer_in_current_directory(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }

    if let Ok(picker) = ui::file_explorer(cwd, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

pub(super) struct PathStyleConfig {
    directory_style: Style,
    number_style: Style,
    colon_style: Style,
}

impl PathStyleConfig {
    pub(super) fn new(theme: &vortex_view::Theme) -> Self {
        Self {
            directory_style: theme.get("ui.text.directory"),
            number_style: theme.get("constant.numeric.integer"),
            colon_style: theme.get("punctuation"),
        }
    }

    pub(super) fn stylize<'a>(&self, path: Option<&'a Path>, line: Option<usize>) -> Cell<'a> {
        let mut spans = Vec::new();
        if let Some(path) = path {
            let directories = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| format!("{}{}", p.display(), std::path::MAIN_SEPARATOR))
                .unwrap_or_default();
            spans.push(Span::styled(directories, self.directory_style));
        }
        let filename = path.as_ref().map_or(SCRATCH_BUFFER_NAME.into(), |path| {
            path.file_name()
                .expect("all document names are normalized (can't end in `..`)")
                .to_string_lossy()
        });
        spans.push(Span::raw(filename));
        if let Some(line) = line {
            spans.extend([
                Span::styled(":", self.colon_style),
                Span::styled((line + 1).to_string(), self.number_style),
            ]);
        }

        Cell::from(Spans::from(spans))
    }
}

pub(super) fn buffer_picker(cx: &mut Context) {
    let current = view!(cx.editor).doc;
    let focused_screen = cx.editor.tree.focused_screen();

    /// A buffer, or a screen open in a window (this fork: shown or hidden), named by its kind.
    enum Item {
        Text(DocumentId),
        Screen(vortex_view::screen::ScreenId),
    }

    struct BufferMeta<'a> {
        item: Item,
        /// The document's id, or the screen's kind.
        id: String,
        path: Option<Cow<'a, Path>>,
        /// A screen's name.
        name: Option<String>,
        is_modified: bool,
        is_current: bool,
        focused_at: Option<std::time::Instant>,
    }

    let new_meta = |doc: &Document| BufferMeta {
        item: Item::Text(doc.id()),
        id: doc.id().to_string(),
        path: doc
            .path()
            .map(ToOwned::to_owned)
            .map(vortex_stdx::path::get_relative_path),
        // a past version (this fork) has no path: its name, `src/main.rs @ a1b2c3d`
        name: doc.past().map(|past| past.name.clone()),
        is_modified: doc.is_modified(),
        is_current: doc.id() == current && focused_screen.is_none(),
        focused_at: Some(doc.focused_at),
    };

    // the buffers, not the lines of a screen (a terminal's in view mode)
    let mut items = cx
        .editor
        .documents
        .values()
        .filter(|doc| doc.lines_of().is_none())
        .map(new_meta)
        .collect::<Vec<BufferMeta>>();

    // mru
    items.sort_unstable_by_key(|item| std::cmp::Reverse(item.focused_at));
    // then the screens open in windows, by kind
    items.extend(cx.editor.screens.iter().map(|screen| BufferMeta {
        item: Item::Screen(screen.id()),
        id: screen.kind.label().to_string(),
        path: None,
        name: Some(screen.name.clone()),
        is_modified: false,
        is_current: Some(screen.id()) == focused_screen,
        focused_at: None,
    }));

    let columns = [
        PickerColumn::new("id", |meta: &BufferMeta, _| meta.id.as_str().into()),
        PickerColumn::new("flags", |meta: &BufferMeta, _| {
            let mut flags = String::new();
            if meta.is_modified {
                flags.push('+');
            }
            if meta.is_current {
                flags.push('*');
            }
            flags.into()
        }),
        PickerColumn::new(
            "path",
            |meta: &BufferMeta, config: &PathStyleConfig| match &meta.name {
                Some(name) => name.as_str().into(),
                None => config.stylize(meta.path.as_deref(), None),
            },
        ),
    ];

    let initial_cursor = if cx
        .editor
        .config()
        .buffer_picker
        .start_position
        .is_previous()
        && !items.is_empty()
    {
        1
    } else {
        0
    };

    let picker = Picker::new(
        columns,
        2,
        items,
        PathStyleConfig::new(&cx.editor.theme),
        |cx, meta, action| match meta.item {
            Item::Text(id) => cx.editor.switch(id, action),
            // a screen goes to its window, or back where it was
            Item::Screen(id) => {
                cx.editor.show_screen(id);
            }
        },
    )
    .with_initial_cursor(initial_cursor)
    .with_preview(|editor, meta| {
        let Item::Text(id) = meta.item else {
            return None;
        };
        let doc = &editor.documents.get(&id)?;
        let lines = doc.selections().values().next().map(|selection| {
            let cursor_line = selection.primary().cursor_line(doc.text().slice(..));
            (cursor_line, cursor_line)
        });
        Some((id.into(), lines))
    });
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(crate) struct FileChangeData {
    cwd: PathBuf,
    style_untracked: Style,
    style_modified: Style,
    style_conflict: Style,
    style_deleted: Style,
    style_renamed: Style,
}

impl FileChangeData {
    pub(crate) fn new(editor: &Editor, cwd: PathBuf) -> Self {
        Self {
            cwd,
            style_untracked: editor.theme.get("diff.plus"),
            style_modified: editor.theme.get("diff.delta"),
            style_conflict: editor.theme.get("diff.delta.conflict"),
            style_deleted: editor.theme.get("diff.minus"),
            style_renamed: editor.theme.get("diff.delta.moved"),
        }
    }

    /// The text of the "change" column, and its style.
    pub(crate) fn label(&self, change: &FileChange) -> (&'static str, Style) {
        match change {
            FileChange::Untracked { .. } => ("+ untracked", self.style_untracked),
            FileChange::Added { .. } => ("+ added", self.style_untracked),
            FileChange::Modified { .. } => ("~ modified", self.style_modified),
            FileChange::Conflict { .. } => ("x conflict", self.style_conflict),
            FileChange::Deleted { .. } => ("- deleted", self.style_deleted),
            FileChange::Renamed { .. } => ("> renamed", self.style_renamed),
        }
    }

    /// The text of the "path" column: the path relative to the working directory, both paths
    /// of a rename.
    pub(crate) fn path(&self, change: &FileChange) -> String {
        let display_path = |path: &Path| {
            path.strip_prefix(&self.cwd)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        match change {
            FileChange::Renamed { from_path, to_path } => {
                format!("{} -> {}", display_path(from_path), display_path(to_path))
            }
            change => display_path(change.path()),
        }
    }
}

/// The "change" and "path" columns of a picker of changed files, and their data.
pub(crate) fn file_change_columns(
    editor: &Editor,
    cwd: PathBuf,
) -> (
    [PickerColumn<FileChange, FileChangeData>; 2],
    FileChangeData,
) {
    let columns = [
        PickerColumn::new("change", |change: &FileChange, data: &FileChangeData| {
            let (label, style) = data.label(change);
            Span::styled(label, style).into()
        }),
        PickerColumn::new("path", |change: &FileChange, data: &FileChangeData| {
            data.path(change).into()
        }),
    ];
    (columns, FileChangeData::new(editor, cwd))
}

pub(super) fn changed_file_picker(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }

    let (columns, data) = file_change_columns(cx.editor, cwd.clone());
    let picker = Picker::new(
        columns,
        1, // path
        [],
        data,
        |cx, meta: &FileChange, action| {
            let path_to_open = meta.path();
            if let Err(e) = cx.editor.open(path_to_open, action) {
                let err = if let Some(err) = e.source() {
                    format!("{}", err)
                } else {
                    format!("unable to open \"{}\"", path_to_open.display())
                };
                cx.editor.set_error(err);
            }
        },
    )
    .with_preview(|_editor, meta| Some((meta.path().into(), None)))
    .with_stacked_key_handler(crate::ctrl!('g'), diff_view::open_from_picker);
    let injector = picker.injector();

    let trust_full = cx
        .editor
        .workspace_trust
        .query(
            &vortex_loader::find_workspace_in(&cwd).0,
            vortex_loader::workspace_trust::TrustQuery::Git,
        )
        .is_trusted();
    cx.editor
        .diff_providers
        .clone()
        .for_each_changed_file(cwd, trust_full, move |change| match change {
            Ok(change) => injector.push(change).is_ok(),
            Err(err) => {
                status::report_blocking(err);
                true
            }
        });
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(super) fn toggle_explorer(cx: &mut Context) {
    ui::explorer::open(cx, true);
}

pub(super) fn toggle_explorer_root(cx: &mut Context) {
    ui::explorer::open(cx, false);
}
