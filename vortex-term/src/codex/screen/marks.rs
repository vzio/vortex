//! The Index's small marks, drawn over its items: which files have changes that aren't committed, and
//! the folders that hold them, as in the file tree. And what the info line says of a file no language
//! server answers for.

use std::path::Path;

use tui::buffer::Buffer as Surface;
use vortex_codex_layout::cards::CUT;
use vortex_codex_layout::graph::Kind;
use vortex_codex_layout::index::Role;
use vortex_loader::workspace_trust::TrustQuery;
use vortex_view::graphics::Rect;
use vortex_view::Editor;

use super::Codex;
use crate::codex::session::{self, Session};
use crate::ui::explorer::git_status::GitStatus;

/// The changes of the repository that aren't committed.
#[derive(Default)]
pub(super) struct Marks {
    git: GitStatus,
    /// The look at the disk ([`Session::looks`]) they were asked for.
    asked: Option<u64>,
}

impl Marks {
    /// Takes what git said since the last frame, and asks again in the background when the files on
    /// disk may have changed.
    pub(super) fn update(&mut self, root: &Path, looks: u64, editor: &Editor) {
        if self.asked.replace(looks) != Some(looks) {
            self.git.request(root, editor);
        }
        self.git.update(root, editor);
    }
}

impl Codex {
    /// Draws the mark of each file and folder shown at the end of its first row: a letter, and a
    /// dot on a folder.
    pub(super) fn paint_marks(
        &self,
        editor: &Editor,
        area: Rect,
        height: usize,
        surface: &mut Surface,
    ) {
        let Some((_, _, index)) = &self.index else {
            return;
        };
        let columns = index.columns.iter().filter(|c| c.role != Role::Crumbs);
        let marks = self.marks.git.marks();
        session::with(editor, |session| {
            let graph = &session.map.as_ref()?.graph;
            for column in columns {
                for entry in column.shown.clone() {
                    let (Some((_, id)), Some(rect)) = (column.item(entry), column.rect(entry))
                    else {
                        continue;
                    };
                    let is_folder = match graph.node(id).kind {
                        Kind::Folder => true,
                        Kind::File => false,
                        _ => continue,
                    };
                    let Some(mark) = marks.get(&self.root.join(graph.path(id))) else {
                        continue;
                    };
                    let (Ok(x), Ok(y), Ok(w)) = (
                        usize::try_from(rect.x),
                        usize::try_from(rect.y),
                        usize::try_from(rect.w),
                    ) else {
                        continue;
                    };
                    let end = (x + w).min(area.width as usize);
                    if w < 6 || end < x + w || y >= height {
                        continue;
                    }
                    let at = |x: usize| (area.x + x as u16, area.y + 1 + y as u16);
                    let blank = |x: usize| matches!(&*surface[at(x)].symbol, " " | "─");
                    // inside a card's border
                    let boxed = matches!(&*surface[at(end - 1)].symbol, "┐" | "┤");
                    let last = if boxed { end - 3 } else { end - 1 };
                    let cut = !(blank(last) && blank(last - 1));
                    if boxed {
                        surface[at(last + 1)].set_symbol(" ");
                    }
                    surface[at(last - 1)].set_symbol(" ");
                    if cut {
                        surface[at(last - 2)].set_char(CUT);
                    }
                    let symbol = if is_folder { "●" } else { mark.letter() };
                    surface[at(last)]
                        .set_symbol(symbol)
                        .set_style(mark.style(&editor.theme));
                }
            }
            Some(())
        });
    }
}

/// What to run when the sections of the file at `path` are empty for want of a language server; none
/// when one runs or may still start, or when none is wanted.
pub(super) fn missing_server(editor: &Editor, session: &Session, path: &Path) -> Option<String> {
    let started = session.servers_started;
    if !editor.config().lsp.enable || session::is_starting(editor, started, path) {
        return None;
    }
    let loader = editor.syn_loader.load();
    let config = loader
        .language(loader.language_for_filename(path)?)
        .config();
    let lang = &config.language_id;
    if config.language_servers.is_empty() {
        return Some(format!("no {lang} server configured: vx --health {lang}"));
    }
    if !session::is_down(editor, path) {
        return None;
    }
    // one that isn't trusted is not for the health check to find: its sections say what to do
    let workspace = vortex_loader::find_workspace_in(path.parent()?).0;
    let trust = editor.workspace_trust.query(&workspace, TrustQuery::Lsp);
    (trust.is_trusted()).then(|| format!("no {lang} server: vx --health {lang}"))
}
