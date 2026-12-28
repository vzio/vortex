//! `Enter` in the Index: where an item leads.

use std::path::PathBuf;

use vortex_codex::lsp::Ask;
use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::sections::SectionKind;
use vortex_view::Editor;

use super::super::{available, Codex, KeyResult, Place};
use crate::codex::session;

impl Codex {
    /// `Enter`: on an entry of the Bibliography, to that node among its siblings (a dependency:
    /// into it); on a reference, the editor at the first reference inside the entry; on a used
    /// part of a package, its documentation; on a file or a symbol, the editor at its line; on
    /// a folder, as `l`.
    pub(super) fn enter_item(&mut self, cx: &mut crate::commands::Context) -> KeyResult {
        enum Enter {
            Open(PathBuf, Option<usize>),
            Go(Place),
            /// Offered by a package, its source not found.
            Unplaced(String),
            Docs(NodeId),
            Down,
        }
        if self.is_on_life() {
            return self.enter_row();
        }
        if self.is_on_steps() {
            return self.enter_step();
        }
        if self.text.is_some() && self.section_kind(self.place.section) == Some(SectionKind::Named)
        {
            self.down(cx.editor);
            return KeyResult::Consumed;
        }
        if self.text.is_some() {
            // a Folio document: opened, at its first mention of the focus
            let opened = session::with(cx.editor, |session| {
                let (docs, map, model) = (
                    session.folio_docs.as_ref()?,
                    session.map.as_ref()?,
                    session.model.as_ref()?,
                );
                let entry = &docs.entries[self.document(docs, map)?];
                let line = match self.place.focus == Model::ROOT {
                    true => None,
                    false => entry.first_mention(&map.graph.path(Self::index_id(
                        map,
                        model,
                        self.place.focus,
                    ))),
                };
                Some((entry.path.clone(), line))
            })
            .flatten();
            return match opened {
                Some((path, line)) => KeyResult::Open(path, line),
                None => KeyResult::Consumed,
            };
        }
        let kind = self.section_kind(self.place.section);
        let focus = self.place.focus;
        let entered = session::with(cx.editor, |session| {
            let model = session.model.as_ref()?;
            let cursor = Self::alive(model, self.place.cursor);
            let node = model.node(cursor);
            if cursor == focus {
                return None;
            }
            let into = Place {
                focus: cursor,
                cursor,
                section: 0,
                camera: None,
            };
            match kind {
                Some(SectionKind::References) => {
                    let place = model.reference_in(focus, cursor)?;
                    return Some(Enter::Open(place.path.clone(), Some(place.at.0 as usize)));
                }
                Some(SectionKind::Dependencies) => return Some(Enter::Go(into)),
                Some(SectionKind::Used) => return Some(Enter::Docs(cursor)),
                Some(SectionKind::Available | SectionKind::Members)
                    if model.offered(cursor).is_some() =>
                {
                    return Some(match available::source(model, cursor) {
                        Some(place) => Enter::Open(place.path, Some(place.at.0 as usize)),
                        None => Enter::Unplaced(node.name.clone()),
                    });
                }
                Some(kind) if kind.is_relation() => {
                    if matches!(node.kind, NodeKind::Dependency) {
                        return Some(Enter::Go(into));
                    }
                    let parent = node.parent.unwrap_or(Model::ROOT);
                    return Some(Enter::Go(Place {
                        focus: parent,
                        cursor,
                        section: 0,
                        camera: None,
                    }));
                }
                _ => {}
            }
            let path = model.root.join(model.path(cursor));
            let found = self.found_line(model.file_of(cursor), node.name_at.map(|at| at.0));
            let line = found.or(node.span.map(|span| span.start.0));
            let line = line.map(|line| line as usize);
            match node.kind {
                NodeKind::File { .. } | NodeKind::Type | NodeKind::Member { .. } => {
                    Some(Enter::Open(path, line))
                }
                _ => Some(Enter::Down),
            }
        })
        .flatten();
        match entered {
            Some(Enter::Open(path, line)) => KeyResult::Open(path, line),
            Some(Enter::Go(place)) => {
                self.follow(place);
                KeyResult::Consumed
            }
            Some(Enter::Docs(part)) => {
                self.show_docs(part, cx);
                KeyResult::Consumed
            }
            Some(Enter::Unplaced(name)) => {
                cx.editor
                    .set_error(format!("{name}: its place in the package isn't known"));
                KeyResult::Consumed
            }
            Some(Enter::Down) | None => {
                self.down(cx.editor);
                KeyResult::Consumed
            }
        }
    }

    /// The documentation of the used part `part` of a package, in a popup: the server's hover
    /// at a place of the repository that uses it, else at its definition in the package.
    fn show_docs(&self, part: NodeId, cx: &mut crate::commands::Context) {
        let editor = &*cx.editor;
        let asked = session::with(editor, |session| {
            let model = session.model.as_ref()?;
            let place = model.part_place(part)?;
            let place = place
                .site
                .clone()
                .unwrap_or_else(|| place.definition.clone());
            let client = session::client_for(editor, &place.path, Ask::Hover)?;
            Some((place, client))
        })
        .flatten();
        let Some((place, client)) = asked else {
            let message = session::with(editor, |session| {
                let model = session.model.as_ref()?;
                let place = model.part_place(part)?;
                let path = place
                    .site
                    .as_ref()
                    .unwrap_or(&place.definition)
                    .path
                    .clone();
                Some(vortex_codex_layout::index::one_line(&session::no_server(
                    editor,
                    session.servers_started,
                    &path,
                    "documentation",
                )))
            })
            .flatten()
            .unwrap_or_else(|| "no server for documentation".to_string());
            cx.editor.set_error(message);
            return;
        };
        let open = cx
            .editor
            .document_by_path(&place.path)
            .map(|doc| doc.text().to_string());
        let hidden = cx.editor.language_servers.hidden_documents.clone();
        let language = {
            let loader = cx.editor.syn_loader.load();
            vortex_codex::documents::language_id(&loader, &place.path).unwrap_or_default()
        };
        cx.jobs.callback(async move {
            let uri = vortex_lsp::lsp::Url::from_file_path(&place.path)
                .map_err(|_| anyhow::anyhow!("not a file"))?;
            // the editor's buffer is open on the server already; a file is opened for the
            // time of the request
            let _document = match open {
                Some(_) => None,
                None => {
                    let text = tokio::fs::read_to_string(&place.path).await?;
                    Some(vortex_codex::documents::TempDocument::open(
                        &client,
                        &hidden,
                        uri.clone(),
                        language,
                        &text,
                    ))
                }
            };
            let hover = vortex_codex::lsp::hover(&client, &uri, place.at).await?;
            let name = client.name().to_string();
            let call =
                move |editor: &mut Editor, compositor: &mut crate::compositor::Compositor| {
                    let Some(hover) = hover else {
                        editor.set_status("no documentation");
                        return;
                    };
                    use crate::ui::{lsp::hover::Hover, Popup};
                    let contents = Hover::new(vec![(name, hover)], editor.syn_loader.clone());
                    let popup = Popup::new(Hover::ID, contents).auto_close(true);
                    compositor.replace_or_push(Hover::ID, popup);
                };
            Ok(crate::job::Callback::EditorCompositor(Box::new(call)))
        });
    }
}
