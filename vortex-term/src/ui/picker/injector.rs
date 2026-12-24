//! Feeding items to a picker from any thread (the injector) and the columns that format them.

use thiserror::Error;
use tui::widgets::Cell;

use std::{
    borrow::Cow,
    sync::{
        atomic::{self, AtomicUsize},
        Arc,
    },
};

/// How many threads match the items of a picker, or find them. A core is left for the editor:
/// matching hundreds of thousands of items would otherwise hold it up at every key.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get().max(2) - 1)
}

/// What the matcher calls from its own threads when it has new results.
pub(super) fn redraw_notifier() -> Arc<dyn Fn() + Sync + Send> {
    // With the `integration` feature the event system keeps one set of globals for each Tokio
    // runtime (one for each application of the tests), and panics on a thread that isn't in one.
    #[cfg(feature = "integration")]
    {
        let runtime = tokio::runtime::Handle::try_current().ok();
        Arc::new(move || {
            let _guard = runtime.as_ref().map(|runtime| runtime.enter());
            vortex_event::request_redraw()
        })
    }
    #[cfg(not(feature = "integration"))]
    Arc::new(vortex_event::request_redraw)
}

pub(super) fn inject_nucleo_item<T, D>(
    injector: &nucleo::Injector<T>,
    columns: &[Column<T, D>],
    item: T,
    editor_data: &D,
) {
    injector.push(item, |item, dst| {
        for (column, text) in columns.iter().filter(|column| column.filter).zip(dst) {
            *text = column.format_text(item, editor_data).into()
        }
    });
}

pub struct Injector<T, D> {
    pub(super) dst: nucleo::Injector<T>,
    pub(super) columns: Arc<[Column<T, D>]>,
    pub(super) editor_data: Arc<D>,
    pub(super) version: usize,
    pub(super) picker_version: Arc<AtomicUsize>,
    /// A marker that requests a redraw when the injector drops.
    /// This marker causes the "running" indicator to disappear when a background job
    /// providing items is finished and drops. This could be wrapped in an [Arc] to ensure
    /// that the redraw is only requested when all Injectors drop for a Picker (which removes
    /// the "running" indicator) but the redraw handle is debounced so this is unnecessary.
    pub(super) _redraw: vortex_event::RequestRedrawOnDrop,
}

impl<I, D> Clone for Injector<I, D> {
    fn clone(&self) -> Self {
        Injector {
            dst: self.dst.clone(),
            columns: self.columns.clone(),
            editor_data: self.editor_data.clone(),
            version: self.version,
            picker_version: self.picker_version.clone(),
            _redraw: vortex_event::RequestRedrawOnDrop,
        }
    }
}

/// Makes the items of a picker on any thread, for [`super::Picker::show`]: what
/// [`super::Picker::replace_items`] does at once, when there are too many for a frame.
pub struct Filler<T, D> {
    pub(super) columns: Arc<[Column<T, D>]>,
    pub(super) editor_data: Arc<D>,
}

/// Items ready to be shown in a picker, see [`Filler`].
pub struct Filled<T: Send + Sync + 'static>(pub(super) nucleo::Nucleo<T>);

impl<T: Send + Sync + 'static, D> Filler<T, D> {
    pub fn fill(&self, items: impl IntoIterator<Item = T>) -> Filled<T> {
        let columns = self.columns.iter().filter(|column| column.filter).count();
        let config = nucleo::Config::DEFAULT;
        let mut matcher =
            nucleo::Nucleo::new(config, redraw_notifier(), Some(threads()), columns as u32);
        let injector = matcher.injector();
        for item in items {
            inject_nucleo_item(&injector, &self.columns, item, &self.editor_data);
        }
        while matcher.tick(100).running {}
        Filled(matcher)
    }
}

#[derive(Error, Debug)]
#[error("picker has been shut down")]
pub struct InjectorShutdown;

impl<T, D> Injector<T, D> {
    pub fn push(&self, item: T) -> Result<(), InjectorShutdown> {
        if self.version != self.picker_version.load(atomic::Ordering::Relaxed) {
            return Err(InjectorShutdown);
        }

        inject_nucleo_item(&self.dst, &self.columns, item, &self.editor_data);
        Ok(())
    }
    /// Whether the picker was closed (or its items replaced): what is pushed is dropped. A
    /// background job that finds items rarely checks it to stop early.
    pub fn is_shut_down(&self) -> bool {
        self.version != self.picker_version.load(atomic::Ordering::Relaxed)
    }

    /// Tells the same without being an injector. An injector that is kept makes the picker say
    /// that it is still being filled.
    pub fn watch(&self) -> ShutdownWatch {
        ShutdownWatch {
            version: self.version,
            picker_version: self.picker_version.clone(),
        }
    }
}

/// See [`Injector::watch`].
pub struct ShutdownWatch {
    version: usize,
    picker_version: Arc<AtomicUsize>,
}

impl ShutdownWatch {
    pub fn is_shut_down(&self) -> bool {
        self.version != self.picker_version.load(atomic::Ordering::Relaxed)
    }
}

type ColumnFormatFn<T, D> = for<'a> fn(&'a T, &'a D) -> Cell<'a>;

pub struct Column<T, D> {
    pub(super) name: Arc<str>,
    pub(super) format: ColumnFormatFn<T, D>,
    /// Whether the column should be passed to nucleo for matching and filtering.
    /// `DynamicPicker` uses this so that the dynamic column (for example regex in
    /// global search) is not used for filtering twice.
    pub(super) filter: bool,
    pub(super) hidden: bool,
}

impl<T, D> Column<T, D> {
    pub fn new(name: impl Into<Arc<str>>, format: ColumnFormatFn<T, D>) -> Self {
        Self {
            name: name.into(),
            format,
            filter: true,
            hidden: false,
        }
    }

    /// A column which does not display any contents
    pub fn hidden(name: impl Into<Arc<str>>) -> Self {
        let format = |_: &T, _: &D| unreachable!();

        Self {
            name: name.into(),
            format,
            filter: false,
            hidden: true,
        }
    }

    pub fn without_filtering(mut self) -> Self {
        self.filter = false;
        self
    }

    pub(super) fn format<'a>(&self, item: &'a T, data: &'a D) -> Cell<'a> {
        (self.format)(item, data)
    }

    fn format_text<'a>(&self, item: &'a T, data: &'a D) -> Cow<'a, str> {
        let text: String = self.format(item, data).content.into();
        text.into()
    }
}
