//! The builder methods that set up a picker (callbacks, help, dividers, groups, modes...) and their accessors.

use crate::compositor::{self, Context};
use nucleo::Config;
use tui::buffer::Buffer as Surface;
use vortex_event::AsyncHook;

use std::{
    borrow::Cow,
    sync::atomic::{self},
};

use vortex_view::{editor::Action, graphics::Rect, input::KeyEvent, theme::Style, Editor};

use super::{
    handlers::{DynamicQueryChange, DynamicQueryHandler, PickerLookup, PreviewHighlightHandler},
    injector::Injector,
    preview::FileLocation,
    rows::Preferred,
    Dividers, DynQueryCallback, HelpGroup, Picker, PickerMode,
};

impl<T: 'static + Send + Sync, D: 'static + Send + Sync> Picker<T, D> {
    /// With a query, matches of the same score are listed by `rank`, the lowest first, before
    /// the matcher's own order (shorter first, then the order they were added). Items without a
    /// rank return `u32::MAX`.
    pub fn with_tie_rank(mut self, rank: impl Fn(&T) -> u32 + 'static) -> Self {
        self.tie_rank = Some(Box::new(rank));
        self
    }

    /// No header row with the names of the columns: the columns of the fork's lists are clear
    /// from what they show.
    pub fn without_header(mut self) -> Self {
        self.header = false;
        self
    }

    /// A short text on the prompt's row, before the count.
    pub fn with_info(mut self, info: impl Into<String>) -> Self {
        self.info = Some(info.into());
        self
    }

    /// Changes the text on the prompt's row (`None` removes it).
    pub fn set_info(&mut self, info: Option<String>) {
        self.info = info;
    }

    /// The text on the prompt's row.
    pub fn info(&self) -> Option<&str> {
        self.info.as_deref()
    }

    /// The picker's own keys for the key help overlay (`?` in normal mode, see
    /// [`Picker::with_modes`]), in groups, before the keys every list has.
    pub fn with_help(mut self, title: impl Into<String>, groups: Vec<HelpGroup>) -> Self {
        self.help = Some((title.into(), groups));
        self
    }

    /// Adds a key to the first group of the help given with [`Self::with_help`].
    pub fn with_help_key(mut self, keys: &'static str, does: &'static str) -> Self {
        if let Some((_, group)) = self
            .help
            .as_mut()
            .and_then(|(_, groups)| groups.first_mut())
        {
            group.push((keys, does));
        }
        self
    }

    /// The key help overlay of the picker: its own keys, then those of every list.
    pub fn key_help(&self) -> crate::ui::keyhelp::KeyHelp {
        let (title, mut groups) = self
            .help
            .clone()
            .unwrap_or_else(|| ("Keys".to_string(), Vec::new()));
        let mut list = vec![
            ("j k, ↓ ↑", "move"),
            ("C-d C-u", "a page down, up"),
            ("gg ge, G", "first, last"),
        ];
        if self.section_keys {
            list.push(("w b", "next, previous group"));
        }
        list.extend([
            ("s", "filter (Esc goes back)"),
            ("Esc", "clear the filter, else close"),
            ("q", "close"),
            ("?", "these keys"),
        ]);
        groups.push(("list", list));
        crate::ui::keyhelp::KeyHelp::new(title, &groups)
    }

    pub fn injector(&self) -> Injector<T, D> {
        Injector {
            dst: self.matcher.injector(),
            columns: self.columns.clone(),
            editor_data: self.editor_data.clone(),
            version: self.version.load(atomic::Ordering::Relaxed),
            picker_version: self.version.clone(),
            _redraw: vortex_event::RequestRedrawOnDrop,
        }
    }

    pub fn truncate_start(mut self, truncate_start: bool) -> Self {
        self.truncate_start = truncate_start;
        self
    }

    pub fn with_preview(
        mut self,
        preview_fn: impl for<'a> Fn(&'a Editor, &'a T) -> Option<FileLocation<'a>> + 'static,
    ) -> Self {
        self.file_fn = Some(Box::new(preview_fn));
        // assumption: if we have a preview we are matching paths... If this is ever
        // not true this could be a separate builder function
        self.matcher.update_config(Config::DEFAULT.match_paths());
        self
    }

    /// The preview of the selected item is drawn by `draw` inside the preview's frame (the area
    /// it gets is within the border and margins), instead of showing a file.
    pub fn with_drawn_preview(
        mut self,
        draw: impl Fn(&T, &D, &Editor, Rect, &mut Surface) + 'static,
    ) -> Self {
        self.draw_preview = Some(Box::new(draw));
        self
    }

    pub fn with_history_register(mut self, history_register: Option<char>) -> Self {
        self.prompt.with_history_register(history_register);
        self
    }

    pub fn with_initial_cursor(mut self, cursor: u32) -> Self {
        self.cursor = cursor;
        self
    }

    pub fn with_dynamic_query(
        mut self,
        callback: DynQueryCallback<T, D>,
        debounce_ms: Option<u64>,
    ) -> Self {
        let handler = DynamicQueryHandler::new(callback, debounce_ms).spawn();
        let event = DynamicQueryChange {
            query: self.primary_query(),
            // Treat the initial query as a paste.
            is_paste: true,
        };
        vortex_event::send_blocking(&handler, event);
        self.dynamic_query_handler = Some(handler);
        self
    }

    pub fn with_default_action(mut self, action: Action) -> Self {
        self.default_action = action;
        self
    }

    /// Lists the items for which `prefer` is true first, for the primary queries for which
    /// `applies` is true, even when they don't match the query otherwise; the other items that
    /// match follow in the usual order. The commit log uses it to list the commits whose hash
    /// starts with the query first.
    pub fn with_preferred(
        mut self,
        applies: fn(&str) -> bool,
        prefer: fn(&T, &str) -> bool,
    ) -> Self {
        self.preferred = Some(Preferred { applies, prefer });
        self
    }

    /// The owner of the picker filters and orders the items itself: editing the prompt doesn't
    /// filter or reorder them, whatever is typed shows every item in the order they were given.
    /// The owner reads the query with [`Picker::query_line`] and gives the items that match to
    /// [`Picker::replace_items`].
    pub fn with_external_filter(mut self) -> Self {
        self.external_filter = true;
        self
    }

    /// The picker is not overlaid on its own but inside another component: `lookup` finds it in
    /// the compositor, which the highlighting of the previews needs to give them their syntax.
    pub fn with_lookup(mut self, lookup: PickerLookup<T, D>) -> Self {
        self.preview_highlight_handler = PreviewHighlightHandler::new(lookup).spawn();
        self
    }

    /// Picking a result doesn't record a jump in history: the command palette, whose commands
    /// record their own.
    pub fn without_jumps(mut self) -> Self {
        self.records_jumps = false;
        self
    }

    /// The callbacks collected in `queue` while an item is picked run after the picker closes.
    pub fn with_after_close(
        mut self,
        queue: std::rc::Rc<std::cell::RefCell<Vec<compositor::Callback>>>,
    ) -> Self {
        self.after_close = Some(queue);
        self
    }

    /// Pressing `key` runs `handler` on the selected item and keeps the picker open, so that
    /// whatever `handler` pushes on top of it goes back to the picker when closed.
    pub fn with_stacked_key_handler(
        mut self,
        key: KeyEvent,
        handler: impl Fn(&mut Context, &T) + 'static,
    ) -> Self {
        self.key_handlers
            .push((key, Box::new(handler), false, false));
        self
    }

    /// Like [`Self::with_stacked_key_handler`], for a key of normal mode only (for
    /// [`Self::with_modes`]): in filter mode the key is typed.
    pub fn with_normal_key_handler(
        mut self,
        key: KeyEvent,
        handler: impl Fn(&mut Context, &T) + 'static,
    ) -> Self {
        self.key_handlers
            .push((key, Box::new(handler), false, true));
        self
    }

    /// Items for which `divider` returns a title are not entries but dividers between groups of
    /// entries: they are drawn as a full-width line with the title, the cursor never rests on
    /// one (movements skip them and `selection` is never one) and they don't count in the
    /// number of items. Give them empty column texts so that they match nothing while the
    /// picker is filtered.
    pub fn with_dividers(
        mut self,
        divider: impl for<'a> Fn(&'a T, &'a D) -> Option<Cow<'a, str>> + 'static,
    ) -> Self {
        self.dividers = Some(Dividers {
            title_fn: Box::new(divider),
            style_fn: None,
            groups: None,
            scanned: 0,
            count: 0,
        });
        self
    }

    /// A style for some dividers (see [`Picker::with_dividers`], which must be called first),
    /// patched over the dividers' own (`ui.picker.divider`): `style` returns it for a divider
    /// that has one, from the theme.
    pub fn with_divider_style(
        mut self,
        style: impl Fn(&T, &D, &vortex_view::Theme) -> Option<Style> + 'static,
    ) -> Self {
        if let Some(dividers) = &mut self.dividers {
            dividers.style_fn = Some(Box::new(style));
        }
        self
    }

    /// The dividers (see [`Picker::with_dividers`], which must be called first) head groups:
    /// the entries after each, up to the next divider. With a query, the rows stay in the order
    /// they were added instead of the matcher's, and a divider is listed while any entry of its
    /// group matches (its own text doesn't matter). A divider for which `is_entry` returns true
    /// is a group of its own, without entries: it is drawn as a divider, but the cursor stops on
    /// it, it is counted as an item and it matches the query by its own text.
    pub fn with_groups(mut self, is_entry: impl Fn(&T) -> bool + 'static) -> Self {
        if let Some(dividers) = &mut self.dividers {
            dividers.groups = Some(Box::new(is_entry));
        }
        self
    }

    /// In normal mode (see [`Picker::with_modes`]), `w` moves the cursor to the first entry of
    /// the next group of dividers and `b` to the first entry of the group it is in, or of the
    /// previous group when it is there already. They don't wrap around the ends of the list.
    pub fn with_section_keys(mut self) -> Self {
        self.section_keys = true;
        self
    }

    /// Items for which `marked` returns true are drawn with the `ui.selection` style, unless the
    /// cursor is on them. The picker doesn't act on them: this is for components that keep
    /// their own selection of several items, see [`Picker::cursor_index`] and [`Picker::item`].
    pub fn with_marked_rows(mut self, marked: impl Fn(&T) -> bool + 'static) -> Self {
        self.marked = Some(Box::new(marked));
        self
    }

    /// The picker has two modes instead of always sending the letters typed to its prompt, like
    /// the normal and insert modes of the editor. It opens in [`PickerMode::Normal`], where `j`
    /// and `k` move the cursor, `gg`/`ge`/`G` go to the start/end, `s` enters filter mode, `Esc`
    /// clears the query if there is one and closes the picker otherwise, `q` closes it, and the
    /// other letters do nothing (they are for the owner of the picker to use, see
    /// [`Picker::pending_key`]); pasting is ignored. The keys of pickers without modes work in
    /// both modes. In [`PickerMode::Filter`] everything works as in a picker without modes, and
    /// `Esc` goes back to normal mode, keeping the query. The cursor of the prompt is only shown
    /// in filter mode.
    pub fn with_modes(mut self) -> Self {
        self.mode = Some(PickerMode::Normal);
        self
    }

    /// The mode of the picker, always [`PickerMode::Filter`] if it has no modes.
    pub fn mode(&self) -> PickerMode {
        self.mode.unwrap_or(PickerMode::Filter)
    }

    /// Changes the mode of a picker that has modes, see [`Picker::with_modes`].
    pub fn set_mode(&mut self, mode: PickerMode) {
        if self.mode.is_some() {
            self.mode = Some(mode);
            self.goto = false;
        }
    }

    /// Whether the picker is in the middle of a command of several keys in normal mode (`g` was
    /// typed): the owner should give it the next key as it is.
    pub fn pending_key(&self) -> bool {
        self.goto
    }
}
