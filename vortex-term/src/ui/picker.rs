mod free;
mod handlers;
mod injector;
mod options;
mod preview;
mod query;
mod render;
mod rows;
#[cfg(test)]
mod tests;

use crate::{
    alt,
    compositor::{self, Component, Compositor, Context, Event, EventResult},
    ctrl, key, shift,
    ui::{self, picker::query::PickerQuery},
};
use futures_util::future::BoxFuture;
use nucleo::pattern::{CaseMatching, Normalization};
use nucleo::{Config, Nucleo};
use tokio::sync::mpsc::Sender;
use tui::{buffer::Buffer as Surface, layout::Constraint, widgets::Block};
use vortex_event::AsyncHook;

use std::{
    borrow::Cow,
    mem::ManuallyDrop,
    path::Path,
    sync::{
        atomic::{self, AtomicUsize},
        Arc,
    },
};

use crate::ui::{Prompt, PromptEvent};
use vortex_core::{movement::Direction, Position};
use vortex_view::{
    editor::Action,
    graphics::{CursorKind, Rect},
    input::KeyEvent,
    theme::Style,
    Editor,
};

use self::free::{free, Retired};
pub use self::handlers::PickerLookup;
use self::handlers::{DynamicQueryChange, PreviewHighlightHandler};
pub use self::injector::threads;
use self::injector::{inject_nucleo_item, redraw_notifier};
pub use self::injector::{Column, Filled, Filler, Injector, InjectorShutdown, ShutdownWatch};
pub use self::preview::{CachedPreview, FileLocation, PathOrId, Preview};
use self::preview::{PreviewCache, PreviewReader};
use self::rows::{ListedRow, Preferred};

/// The mode of a picker that has modes, see [`Picker::with_modes`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickerMode {
    /// Letters are keys: they move in the list or are left to the owner of the picker.
    Normal,
    /// Letters are typed in the prompt, as in every other picker.
    Filter,
}

pub const ID: &str = "picker";

pub const MIN_AREA_WIDTH_FOR_PREVIEW: u16 = 72;
/// Biggest file size to preview in bytes
pub const MAX_FILE_SIZE_FOR_PREVIEW: u64 = 10 * 1024 * 1024;

type FileCallback<T> = Box<dyn for<'a> Fn(&'a Editor, &'a T) -> Option<FileLocation<'a>>>;
/// Draws the preview of an item inside the preview's frame, see [`Picker::with_drawn_preview`].
type DrawPreview<T, D> = Box<dyn Fn(&T, &D, &Editor, Rect, &mut Surface)>;

/// Returns a new list of options to replace the contents of the picker
/// when called with the current picker query,
type DynQueryCallback<T, D> =
    fn(&str, &mut Editor, Arc<D>, &Injector<T, D>) -> BoxFuture<'static, anyhow::Result<()>>;

pub struct Picker<T: 'static + Send + Sync, D: 'static> {
    columns: Arc<[Column<T, D>]>,
    primary_column: usize,
    editor_data: Arc<D>,
    version: Arc<AtomicUsize>,
    /// Dropped by [`Drop`], in the background if it has many items.
    matcher: ManuallyDrop<Nucleo<T>>,
    /// The items it was restarted without.
    retired: Retired<T>,

    /// Current height of the completions box
    completion_height: u16,

    cursor: u32,
    prompt: Prompt,
    query: PickerQuery,

    /// Whether to show the preview panel (default true)
    show_preview: bool,
    /// Constraints for tabular formatting
    widths: Vec<Constraint>,

    callback_fn: PickerCallback<T>,
    /// Whether picking a result records a jump in history; not for the command palette.
    records_jumps: bool,
    /// Callbacks for the compositor that the picked item left behind, run once the picker is
    /// closed: the command palette's (a command that opens or steps through something).
    after_close: Option<std::rc::Rc<std::cell::RefCell<Vec<compositor::Callback>>>>,
    default_action: Action,

    pub truncate_start: bool,
    /// Caches paths to documents
    preview_cache: PreviewCache,
    preview_reader: PreviewReader,
    /// Given an item in the picker, return the file path and line number to display.
    file_fn: Option<FileCallback<T>>,
    /// Draws the preview instead of showing a file, see [`Picker::with_drawn_preview`].
    draw_preview: Option<DrawPreview<T, D>>,
    /// An event handler for syntax highlighting the currently previewed file.
    preview_highlight_handler: Sender<Arc<Path>>,
    dynamic_query_handler: Option<Sender<DynamicQueryChange>>,
    /// Whether the owner of the picker filters and orders the items itself, from the query it
    /// reads with [`Picker::query_line`]: the prompt then doesn't filter them.
    external_filter: bool,
    /// Extra keys that run a handler on the selected item and close the picker.
    /// Extra keys, the handler to run on the selected item, and whether to close the picker.
    /// The key, its handler, whether it closes the picker, and whether it is a key of normal mode
    /// only (in filter mode it is typed).
    key_handlers: Vec<(KeyEvent, PickerKeyHandler<T>, bool, bool)>,
    /// Rows that are section dividers, see [`Picker::with_dividers`].
    dividers: Option<Dividers<T, D>>,
    /// Rows that are drawn as marked, see [`Picker::with_marked_rows`].
    marked: Option<PickerMarked<T>>,
    /// The mode of the picker, if it has modes, see [`Picker::with_modes`].
    mode: Option<PickerMode>,
    /// `g` was typed in normal mode, the next key completes the command (`gg`, `ge`).
    goto: bool,
    /// Items listed before the others for some queries, see [`Picker::with_preferred`].
    preferred: Option<Preferred<T>>,
    /// The rows when they aren't the matcher's: with preferred items, or with a query in a
    /// picker with groups (see [`Picker::with_groups`]).
    order: Option<Vec<ListedRow>>,
    /// `w`/`b` in normal mode move between the groups of dividers, see
    /// [`Picker::with_section_keys`].
    section_keys: bool,
    /// The table has a header row with the names of the columns; the fork's lists don't, see
    /// [`Picker::without_header`].
    header: bool,
    /// A short text on the prompt's row, before the count: the totals of a list, a range, what is
    /// being loaded. Not the status line's.
    info: Option<String>,
    /// The title and the picker's own keys in the key help overlay, `?` in normal mode (see
    /// [`Picker::with_help`]).
    help: Option<(String, Vec<HelpGroup>)>,
    /// Breaks ties between matches of the same score: the lower rank first (recent commands in the
    /// palette), see [`Picker::with_tie_rank`].
    tie_rank: Option<TieRank<T>>,
}

/// The rank of an item among matches of the same score, see [`Picker::with_tie_rank`].
type TieRank<T> = Box<dyn Fn(&T) -> u32>;

/// A group of keys in a picker's key help: its label, and the keys with what they do.
pub type HelpGroup = (&'static str, crate::ui::keyhelp::Keys);

impl<T: 'static + Send + Sync, D: 'static + Send + Sync> Picker<T, D> {
    /// The columns the prompt keeps beyond what is typed in it, before the info on its row takes
    /// the rest.
    const PROMPT_ROOM: u16 = 16;

    pub fn stream(
        columns: impl IntoIterator<Item = Column<T, D>>,
        editor_data: D,
    ) -> (Nucleo<T>, Injector<T, D>) {
        let columns: Arc<[_]> = columns.into_iter().collect();
        let matcher_columns = columns.iter().filter(|col| col.filter).count() as u32;
        assert!(matcher_columns > 0);
        let matcher = Nucleo::new(
            Config::DEFAULT,
            redraw_notifier(),
            Some(threads()),
            matcher_columns,
        );
        let streamer = Injector {
            dst: matcher.injector(),
            columns,
            editor_data: Arc::new(editor_data),
            version: 0,
            picker_version: Arc::new(AtomicUsize::new(0)),
            _redraw: vortex_event::RequestRedrawOnDrop,
        };
        (matcher, streamer)
    }

    pub fn new<C, O, F>(
        columns: C,
        primary_column: usize,
        options: O,
        editor_data: D,
        callback_fn: F,
    ) -> Self
    where
        C: IntoIterator<Item = Column<T, D>>,
        O: IntoIterator<Item = T>,
        F: Fn(&mut Context, &T, Action) + 'static,
    {
        let columns: Arc<[_]> = columns.into_iter().collect();
        let matcher_columns = columns
            .iter()
            .filter(|col: &&Column<T, D>| col.filter)
            .count() as u32;
        assert!(matcher_columns > 0);
        let matcher = Nucleo::new(
            Config::DEFAULT,
            redraw_notifier(),
            Some(threads()),
            matcher_columns,
        );
        let injector = matcher.injector();
        for item in options {
            inject_nucleo_item(&injector, &columns, item, &editor_data);
        }
        Self::with(
            matcher,
            columns,
            primary_column,
            Arc::new(editor_data),
            Arc::new(AtomicUsize::new(0)),
            callback_fn,
        )
    }

    fn with(
        matcher: Nucleo<T>,
        columns: Arc<[Column<T, D>]>,
        default_column: usize,
        editor_data: Arc<D>,
        version: Arc<AtomicUsize>,
        callback_fn: impl Fn(&mut Context, &T, Action) + 'static,
    ) -> Self {
        assert!(!columns.is_empty());

        let prompt = Prompt::new(
            "".into(),
            None,
            ui::completers::none,
            |_editor: &mut Context, _pattern: &str, _event: PromptEvent| {},
        );

        let widths = columns
            .iter()
            .map(|column| Constraint::Length(column.name.chars().count() as u16))
            .collect();

        let query = PickerQuery::new(columns.iter().map(|col| &col.name).cloned(), default_column);

        Self {
            columns,
            primary_column: default_column,
            matcher: ManuallyDrop::new(matcher),
            retired: Retired::default(),
            editor_data,
            version,
            cursor: 0,
            prompt,
            query,
            truncate_start: true,
            show_preview: true,
            callback_fn: Box::new(callback_fn),
            records_jumps: true,
            after_close: None,
            default_action: Action::Replace,
            completion_height: 0,
            widths,
            preview_cache: PreviewCache::default(),
            preview_reader: PreviewReader::default(),
            file_fn: None,
            draw_preview: None,
            preview_highlight_handler: PreviewHighlightHandler::<T, D>::default().spawn(),
            dynamic_query_handler: None,
            external_filter: false,
            key_handlers: Vec::new(),
            dividers: None,
            marked: None,
            mode: None,
            goto: false,
            preferred: None,
            order: None,
            section_keys: false,
            header: true,
            info: None,
            help: None,
            tie_rank: None,
        }
    }

    /// What is typed in the prompt.
    pub fn query_line(&self) -> &str {
        self.prompt.line()
    }

    /// Replaces the contents of the prompt, as if the new text was typed.
    pub fn set_query_line(&mut self, line: String, editor: &Editor) {
        self.prompt.set_line(line, editor);
        self.handle_prompt_change(false);
    }

    /// Replaces every item with `items`, in this order if the picker has an external filter, and
    /// selects the one at index `selected` (or the last one if there are fewer). The new items
    /// are ready to show when this returns, unless there are so many that matching takes longer
    /// than a frame.
    pub fn replace_items(&mut self, items: impl IntoIterator<Item = T>, selected: u32) {
        // Not clearing the snapshot here would keep the old items on screen until the matcher ran.
        self.retired.hold(&self.matcher);
        self.matcher.restart(true);
        if let Some(dividers) = &mut self.dividers {
            dividers.scanned = 0;
            dividers.count = 0;
        }
        let injector = self.matcher.injector();
        let mut count = 0u32;
        for item in items {
            inject_nucleo_item(&injector, &self.columns, item, &self.editor_data);
            count += 1;
        }
        self.cursor = selected.min(count.saturating_sub(1));
        self.matcher.tick(10);
        self.retired.free(&self.matcher);
        // the rows of the new items, for the owner looking for one of them right away
        self.update_order();
    }

    /// What makes many items on another thread, for [`Self::show`].
    pub fn filler(&self) -> Filler<T, D> {
        Filler {
            columns: self.columns.clone(),
            editor_data: self.editor_data.clone(),
        }
    }

    /// Like [`Self::replace_items`], with items that a [`Filler`] made.
    pub fn show(&mut self, Filled(matcher): Filled<T>, selected: u32) {
        if let Some(dividers) = &mut self.dividers {
            dividers.scanned = 0;
            dividers.count = 0;
        }
        self.cursor = selected.min(matcher.snapshot().item_count().saturating_sub(1));
        free(std::mem::replace(&mut *self.matcher, matcher));
        self.update_order();
    }

    /// Runs the callback on a picked result: a jump in history when it lands somewhere else.
    fn pick(&self, ctx: &mut Context, option: &T, action: Action) {
        if !self.records_jumps {
            return (self.callback_fn)(ctx, option, action);
        }
        let from = ctx.editor.place();
        (self.callback_fn)(ctx, option, action);
        ctx.editor
            .record_jump(vortex_view::history::Jump::Pick, from);
    }

    fn primary_query(&self) -> Arc<str> {
        self.query
            .get(&self.columns[self.primary_column].name)
            .cloned()
            .unwrap_or_else(|| "".into())
    }

    fn header_height(&self) -> u16 {
        if self.header && self.columns.len() > 1 {
            1
        } else {
            0
        }
    }

    pub fn toggle_preview(&mut self) {
        self.show_preview = !self.show_preview;
    }

    fn prompt_handle_event(&mut self, event: &Event, cx: &mut Context) -> EventResult {
        if let EventResult::Consumed(_) = self.prompt.handle_event(event, cx) {
            self.handle_prompt_change(matches!(event, Event::Paste(_)));
        }
        EventResult::Consumed(None)
    }

    fn handle_prompt_change(&mut self, is_paste: bool) {
        if self.external_filter {
            return;
        }
        // TODO: better track how the pattern has changed
        let line = self.prompt.line();
        let old_query = self.query.parse(line);
        if self.query == old_query {
            return;
        }
        // If the query has meaningfully changed, reset the cursor to the top of the results.
        self.cursor = 0;
        // Have nucleo reparse each changed column.
        for (i, column) in self
            .columns
            .iter()
            .filter(|column| column.filter)
            .enumerate()
        {
            let pattern = self
                .query
                .get(&column.name)
                .map(|f| &**f)
                .unwrap_or_default();
            let old_pattern = old_query
                .get(&column.name)
                .map(|f| &**f)
                .unwrap_or_default();
            // Fastlane: most columns will remain unchanged after each edit.
            if pattern == old_pattern {
                continue;
            }
            let is_append = pattern.starts_with(old_pattern);
            self.matcher.pattern.reparse(
                i,
                pattern,
                CaseMatching::Smart,
                Normalization::Smart,
                is_append,
            );
        }
        // If this is a dynamic picker, notify the query hook that the primary
        // query might have been updated.
        if let Some(handler) = &self.dynamic_query_handler {
            let event = DynamicQueryChange {
                query: self.primary_query(),
                is_paste,
            };
            vortex_event::send_blocking(handler, event);
        }
    }
}

impl<I: 'static + Send + Sync, D: 'static + Send + Sync> Component for Picker<I, D> {
    fn render(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        // +---------+ +---------+
        // |prompt   | |preview  |
        // +---------+ |         |
        // |picker   | |         |
        // |         | |         |
        // +---------+ +---------+

        let render_preview = self.show_preview
            && (self.file_fn.is_some() || self.draw_preview.is_some())
            && area.width > MIN_AREA_WIDTH_FOR_PREVIEW;

        let picker_width = if render_preview {
            area.width / 2
        } else {
            area.width
        };

        let picker_area = area.with_width(picker_width);
        self.render_picker(picker_area, surface, cx);

        if render_preview {
            let preview_area = area.clip_left(picker_width);
            self.render_preview(preview_area, surface, cx);
        }
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut Context) -> EventResult {
        // TODO: keybinds for scrolling preview

        let key_event = match event {
            Event::Key(event) if self.mode.is_some() => {
                // A terminal may send `G` with shift, which no key of the picker has.
                let mut event = *event;
                ui::editor::canonicalize_key(&mut event);
                event
            }
            Event::Key(event) => *event,
            // There is no prompt to paste into in normal mode.
            Event::Paste(..) if self.mode == Some(PickerMode::Normal) => {
                return EventResult::Consumed(None)
            }
            Event::Paste(..) => return self.prompt_handle_event(event, ctx),
            Event::Resize(..) => return EventResult::Consumed(None),
            // Picker is a modal and should consume mouse events so clicks don't fall
            // through to the editor underneath
            Event::Mouse(_) => return EventResult::Consumed(None),
            _ => return EventResult::Ignored(None),
        };

        let close_fn = |picker: &mut Self| {
            // Stop streaming in new items in the background: really we should be restarting the
            // stream somehow once the picker gets reopened instead (like for an FS crawl) but
            // that is pretty tricky.
            picker.version.fetch_add(1, atomic::Ordering::Relaxed);
            let callback: compositor::Callback = Box::new(|compositor: &mut Compositor, _ctx| {
                // remove the layer, and keep it for `last_picker`, whatever its size: the next
                // picker takes its place
                compositor.last_picker = compositor.pop();
            });
            let Some(queue) = picker.after_close.clone() else {
                return EventResult::Consumed(Some(callback));
            };
            let callback: compositor::Callback = Box::new(move |compositor, ctx| {
                callback(compositor, ctx);
                for after in queue.take() {
                    after(compositor, ctx);
                }
            });
            EventResult::Consumed(Some(callback))
        };

        let normal = self.mode == Some(PickerMode::Normal);
        // The key after `g` completes `gg`/`ge`, whatever it is.
        if normal && std::mem::take(&mut self.goto) {
            match key_event {
                key!('g') => self.to_start(),
                key!('e') => self.to_end(),
                _ => {}
            }
            return EventResult::Consumed(None);
        }

        if let Some((_, handler, close, _)) = self
            .key_handlers
            .iter()
            .find(|(key, _, _, normal_only)| *key == key_event && (normal || !normal_only))
        {
            if let Some(option) = self.selection() {
                handler(ctx, option);
            }
            if !close {
                return EventResult::Consumed(None);
            }
            return close_fn(self);
        }

        match key_event {
            key!(Esc) if self.mode == Some(PickerMode::Filter) => {
                self.mode = Some(PickerMode::Normal);
            }
            key!('j') if normal => self.move_by(1, Direction::Forward),
            key!('k') if normal => self.move_by(1, Direction::Backward),
            key!('g') if normal => self.goto = true,
            key!('G') if normal => self.to_end(),
            key!('s') if normal => self.mode = Some(PickerMode::Filter),
            // the key help overlay; in filter mode `?` is typed
            key!('?') if normal => return EventResult::Consumed(Some(self.key_help().push())),
            key!('w') if normal && self.section_keys => self.move_to_section(Direction::Forward),
            key!('b') if normal && self.section_keys => self.move_to_section(Direction::Backward),
            key!(Esc) if normal && !self.prompt.line().is_empty() => {
                self.set_query_line(String::new(), ctx.editor);
            }
            key!(Esc) | key!('q') if normal => return close_fn(self),
            shift!(Tab) | key!(Up) | ctrl!('p') => {
                self.move_by(1, Direction::Backward);
            }
            key!(Tab) | key!(Down) | ctrl!('n') => {
                self.move_by(1, Direction::Forward);
            }
            key!(PageDown) | ctrl!('d') => {
                self.page_down();
            }
            key!(PageUp) | ctrl!('u') => {
                self.page_up();
            }
            key!(Home) => {
                self.to_start();
            }
            key!(End) => {
                self.to_end();
            }
            key!(Esc) | ctrl!('c') => return close_fn(self),
            alt!(Enter) => {
                if let Some(option) = self.selection() {
                    self.pick(ctx, option, self.default_action);
                }
            }
            key!(Enter) => {
                // If the prompt has a history completion and is empty, use enter to accept
                // that completion
                if let Some(completion) = self
                    .prompt
                    .first_history_completion(ctx.editor)
                    .filter(|_| self.prompt.line().is_empty())
                {
                    // The percent character is used by the query language and needs to be
                    // escaped with a backslash.
                    let completion = if completion.contains('%') {
                        completion.replace('%', "\\%")
                    } else {
                        completion.into_owned()
                    };
                    self.prompt.set_line(completion, ctx.editor);

                    // Inserting from the history register is a paste.
                    self.handle_prompt_change(true);
                } else {
                    if let Some(option) = self.selection() {
                        self.pick(ctx, option, self.default_action);
                    }
                    if let Some(history_register) = self.prompt.history_register() {
                        if let Err(err) = ctx
                            .editor
                            .registers
                            .push(history_register, self.primary_query().to_string())
                        {
                            ctx.editor.set_error(err.to_string());
                        }
                    }
                    return close_fn(self);
                }
            }
            ctrl!('s') => {
                if let Some(option) = self.selection() {
                    self.pick(ctx, option, Action::HorizontalSplit);
                }
                return close_fn(self);
            }
            ctrl!('v') => {
                if let Some(option) = self.selection() {
                    self.pick(ctx, option, Action::VerticalSplit);
                }
                return close_fn(self);
            }
            ctrl!('t') => {
                self.toggle_preview();
            }
            _ if normal => {}
            _ => {
                self.prompt_handle_event(event, ctx);
            }
        }

        EventResult::Consumed(None)
    }

    fn cursor(&self, area: Rect, editor: &Editor) -> (Option<Position>, CursorKind) {
        if self.mode == Some(PickerMode::Normal) {
            return (None, CursorKind::Hidden);
        }
        let block = Block::bordered();
        // calculate the inner area inside the box
        let inner = block.inner(area);

        // prompt area
        let render_preview =
            self.show_preview && self.file_fn.is_some() && area.width > MIN_AREA_WIDTH_FOR_PREVIEW;

        let picker_width = if render_preview {
            area.width / 2
        } else {
            area.width
        };
        let area = inner.clip_left(1).with_height(1).with_width(picker_width);

        self.prompt.cursor(area, editor)
    }

    fn required_size(&mut self, (width, height): (u16, u16)) -> Option<(u16, u16)> {
        self.completion_height = height.saturating_sub(4 + self.header_height());
        Some((width, height))
    }

    fn id(&self) -> Option<&'static str> {
        Some(ID)
    }
}

impl<T: 'static + Send + Sync, D> Drop for Picker<T, D> {
    fn drop(&mut self) {
        // ensure we cancel any ongoing background threads streaming into the picker
        self.version.fetch_add(1, atomic::Ordering::Relaxed);
        // SAFETY: the matcher isn't used after this, the picker is being dropped.
        free(unsafe { ManuallyDrop::take(&mut self.matcher) });
    }
}

/// The dividers of a picker, see [`Picker::with_dividers`].
struct Dividers<T, D> {
    title_fn: DividerTitle<T, D>,
    /// A style of its own for a divider, see [`Picker::with_divider_style`].
    style_fn: Option<DividerStyle<T, D>>,
    /// Whether a divider is an entry, when the dividers head groups (see
    /// [`Picker::with_groups`]).
    groups: Option<IsEntry<T>>,
    /// How many items (in the order they were added) are counted in `count` already.
    scanned: u32,
    /// How many of them are dividers.
    count: u32,
}

impl<T, D> Dividers<T, D> {
    /// The title of `item` if it is a divider.
    fn title<'a>(&self, item: &'a T, data: &'a D) -> Option<Cow<'a, str>> {
        (self.title_fn)(item, data)
    }

    /// Whether `item` is a divider that the cursor skips: not an entry.
    fn skips(&self, item: &T, data: &D) -> bool {
        self.title(item, data).is_some()
            && !self.groups.as_ref().is_some_and(|is_entry| is_entry(item))
    }
}

type PickerCallback<T> = Box<dyn Fn(&mut Context, &T, Action)>;
type PickerKeyHandler<T> = Box<dyn Fn(&mut Context, &T)>;
type PickerMarked<T> = Box<dyn Fn(&T) -> bool>;
type IsEntry<T> = Box<dyn Fn(&T) -> bool>;
type DividerTitle<T, D> = Box<dyn for<'a> Fn(&'a T, &'a D) -> Option<Cow<'a, str>>>;
type DividerStyle<T, D> = Box<dyn Fn(&T, &D, &vortex_view::Theme) -> Option<Style>>;
