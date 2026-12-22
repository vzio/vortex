//! The command palette, the recent commands it remembers and the last picker.

use super::*;

/// The most recent commands kept for the palette.
pub const RECENT_COMMANDS: usize = 50;

/// The commands run from the command palette or the command line this session, the most recent
/// first: the palette lists them first. Kept in the editor's extensions, in memory only.
#[derive(Default)]
pub(super) struct RecentCommands(Vec<String>);

/// The commands run from the command palette or the command line this session, the most recent
/// first.
pub fn recent_commands(editor: &Editor) -> &[String] {
    editor
        .extensions
        .get::<RecentCommands>()
        .map_or(&[], |recent| &recent.0)
}

/// Remembers that the command `name` ran from the palette or the command line (typed commands
/// as `:name`), for the palette to list it first.
pub fn remember_command(editor: &mut Editor, name: &str) {
    let recent = &mut editor.extensions.get_or_default::<RecentCommands>().0;
    recent.retain(|recent| recent != name);
    recent.insert(0, name.to_string());
    recent.truncate(RECENT_COMMANDS);
}

/// How the palette remembers a command it ran (this fork): `:name` for a typed command.
pub(crate) fn palette_key(command: &MappableCommand) -> String {
    match command {
        MappableCommand::Typable { name, .. } => format!(":{name}"),
        command => command.name().to_string(),
    }
}

pub fn command_palette(cx: &mut Context) {
    let register = cx.register;
    let count = cx.count;

    cx.callback.push(Box::new(
        move |compositor: &mut Compositor, cx: &mut compositor::Context| {
            let keymap = compositor.find::<ui::EditorView>().unwrap().keymaps.map()
                [&cx.editor.mode]
                .reverse_map();

            let commands = MappableCommand::STATIC_COMMAND_LIST.iter().cloned().chain(
                typed::TYPABLE_COMMAND_LIST
                    .iter()
                    .filter(|cmd| !typed::HIDDEN_COMMANDS.contains(&cmd.name))
                    .map(|cmd| MappableCommand::Typable {
                        name: cmd.name.to_owned(),
                        args: String::new(),
                        doc: cmd.doc.to_owned(),
                    }),
            );
            // the commands run this session first, the most recent first (this fork); with a
            // query, they win ties
            let recent: HashMap<String, u32> = recent_commands(cx.editor)
                .iter()
                .enumerate()
                .map(|(rank, name)| (name.clone(), rank as u32))
                .collect();
            let mut commands: Vec<MappableCommand> = commands.collect();
            commands.sort_by_key(|command| {
                recent
                    .get(&palette_key(command))
                    .copied()
                    .unwrap_or(u32::MAX)
            });

            let columns = [
                ui::PickerColumn::new("name", |item, _| match item {
                    MappableCommand::Typable { name, .. } => format!(":{name}").into(),
                    MappableCommand::Static { name, .. } => (*name).into(),
                    MappableCommand::Macro { .. } => {
                        unreachable!("macros aren't included in the command palette")
                    }
                }),
                ui::PickerColumn::new(
                    "bindings",
                    |item: &MappableCommand, keymap: &crate::keymap::ReverseKeymap| {
                        keymap
                            .get(item.name())
                            .map(|bindings| {
                                bindings.iter().fold(String::new(), |mut acc, bind| {
                                    if !acc.is_empty() {
                                        acc.push(' ');
                                    }
                                    for key in bind {
                                        acc.push_str(&key.key_sequence_format());
                                    }
                                    acc
                                })
                            })
                            .unwrap_or_default()
                            .into()
                    },
                ),
                ui::PickerColumn::new("doc", |item: &MappableCommand, _| item.doc().into()),
            ];

            // what the command asks of the compositor (a picker to open, a step through history)
            // runs once the palette has closed
            let pending: std::rc::Rc<std::cell::RefCell<Vec<compositor::Callback>>> =
                Default::default();
            let queue = pending.clone();
            let picker = Picker::new(columns, 0, commands, keymap, move |cx, command, _action| {
                let mut ctx = Context {
                    register,
                    count,
                    editor: cx.editor,
                    callback: Vec::new(),
                    on_next_key_callback: None,
                    jobs: cx.jobs,
                };
                let focus = view!(ctx.editor).id;

                remember_command(ctx.editor, &palette_key(command));
                command.execute(&mut ctx);
                queue.borrow_mut().append(&mut ctx.callback);

                if ctx.editor.tree.contains(focus) {
                    let config = ctx.editor.config();
                    let mode = ctx.editor.mode();
                    let view = view_mut!(ctx.editor, focus);
                    let doc = doc_mut!(ctx.editor, &view.doc);

                    view.ensure_cursor_in_view(doc, config.scrolloff);

                    if mode != Mode::Insert {
                        doc.append_changes_to_history(view);
                    }
                }
            })
            // its commands record their own jumps (this fork: history)
            .without_jumps()
            .with_after_close(pending)
            .with_tie_rank(move |command| {
                recent
                    .get(&palette_key(command))
                    .copied()
                    .unwrap_or(u32::MAX)
            });
            compositor.push(Box::new(overlaid(picker)));
        },
    ));
}

pub(super) fn last_picker(cx: &mut Context) {
    // TODO: last picker does not seem to work well with buffer_picker
    cx.callback.push(Box::new(|compositor, cx| {
        if let Some(picker) = compositor.last_picker.take() {
            compositor.push(picker);
        } else {
            cx.editor.set_error("no last picker")
        }
    }));
}
