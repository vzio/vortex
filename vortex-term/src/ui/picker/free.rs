//! Freeing the items of a picker on another thread: a million of them take a few frames.

use nucleo::{Injector, Nucleo};

/// From how many items they are freed in the background.
const MANY_ITEMS: u32 = 10_000;

/// Drops a matcher and its items, in the background if there are many.
pub(super) fn free<T: 'static + Send + Sync>(matcher: Nucleo<T>) {
    if matcher.snapshot().item_count() >= MANY_ITEMS {
        std::thread::spawn(move || drop(matcher));
    }
}

/// The items a matcher was restarted without. It drops them itself once it has new ones to show,
/// on the main thread, unless something else holds them until then.
pub(super) struct Retired<T>(Vec<Injector<T>>);

impl<T> Default for Retired<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: 'static + Send + Sync> Retired<T> {
    /// Holds the items of `matcher`, which is about to be restarted, if there are many.
    pub(super) fn hold(&mut self, matcher: &Nucleo<T>) {
        let items = matcher.injector();
        if items.injected_items() >= MANY_ITEMS {
            self.0.push(items);
        }
    }

    /// Frees in the background the items that `matcher` no longer shows. For after its tick, with
    /// which it takes the new ones.
    pub(super) fn free(&mut self, matcher: &Nucleo<T>) {
        if self.0.is_empty() {
            return;
        }
        let first = |item: Option<nucleo::Item<'_, T>>| item.map(|item| item.data as *const T);
        let shown = first(matcher.snapshot().get_item(0));
        let (held, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.0)
            .into_iter()
            .partition(|items| first(items.get(0)) == shown);
        self.0 = held;
        if !gone.is_empty() {
            std::thread::spawn(move || drop(gone));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Arc};
    use std::thread::{self, ThreadId};

    /// Says which thread dropped it.
    struct Item(Option<mpsc::Sender<ThreadId>>);

    impl Drop for Item {
        fn drop(&mut self) {
            if let Some(dropped) = self.0.take() {
                let _ = dropped.send(thread::current().id());
            }
        }
    }

    #[test]
    fn many_old_items_are_dropped_on_another_thread() {
        let mut matcher = Nucleo::new(nucleo::Config::DEFAULT, Arc::new(|| ()), None, 1);
        let mut retired = Retired::default();
        let (dropped, threads) = mpsc::channel();
        let fill = |matcher: &Nucleo<Item>, tell: bool| {
            let injector = matcher.injector();
            for _ in 0..MANY_ITEMS {
                let item = Item(tell.then(|| dropped.clone()));
                injector.push(item, |_, columns| columns[0] = "item".into());
            }
        };
        fill(&matcher, true);
        while matcher.tick(100).running {}
        retired.hold(&matcher);
        matcher.restart(false);
        retired.free(&matcher);
        assert!(threads.try_recv().is_err(), "they are still shown");
        fill(&matcher, false);
        while matcher.tick(100).running {
            retired.free(&matcher);
        }
        retired.free(&matcher);
        for _ in 0..MANY_ITEMS {
            assert_ne!(threads.recv().unwrap(), thread::current().id());
        }
    }
}
