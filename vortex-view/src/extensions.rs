//! What the crates above keep in the editor or in a document, each thing under its own type: the
//! state of a feature lives as long as the editor (or the document) it is about, and two editors
//! in one process never share it.
//!
//! - [`Extensions::get_or_default`] and its like: a feature's own state, used where the editor is
//!   at hand.
//! - [`Extensions::shared`]: state reached from `&Editor`, or held on to by something that
//!   outlives the borrow (a screen's lease on the Codex session, the reader of a cache).
//!
//! A hook on an event without the editor (a document's change) gets its state another way: the
//! feature makes a handle when its hooks are registered (`handlers::setup`), keeps one clone in
//! the hook and puts the other in [`crate::handlers::Handlers::extensions`], which the editor
//! takes over as its own.

use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
};

/// Values by their type, at most one of each.
#[derive(Default)]
pub struct Extensions {
    own: HashMap<TypeId, Box<dyn Any>>,
    shared: RefCell<HashMap<TypeId, Rc<dyn Any>>>,
}

impl Extensions {
    pub fn has<T: Any>(&self) -> bool {
        self.own.contains_key(&TypeId::of::<T>())
    }

    pub fn get<T: Any>(&self) -> Option<&T> {
        self.own.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn get_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.own.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }

    /// The `T`, made now if there is none yet.
    pub fn get_or_default<T: Any + Default>(&mut self) -> &mut T {
        self.own
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::<T>::default())
            .downcast_mut()
            .expect("kept under its own type")
    }

    /// Keeps `value`, in place of the `T` there was, which it returns.
    pub fn insert<T: Any>(&mut self, value: T) -> Option<T> {
        let old = self.own.insert(TypeId::of::<T>(), Box::new(value))?;
        old.downcast().ok().map(|old| *old)
    }

    /// Takes the `T` out: its state ends, or is used with the editor at hand and given back with
    /// [`Self::insert`].
    pub fn remove<T: Any>(&mut self) -> Option<T> {
        let value = self.own.remove(&TypeId::of::<T>())?;
        value.downcast().ok().map(|value| *value)
    }

    /// The shared `T`, made now if there is none yet: it changes behind its own cell or lock.
    pub fn shared<T: Any + Default>(&self) -> Rc<T> {
        self.shared
            .borrow_mut()
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Rc::<T>::default())
            .clone()
            .downcast()
            .expect("kept under its own type")
    }

    /// The shared `T` if something made it: asking costs a feature not in use nothing.
    pub fn shared_if_made<T: Any>(&self) -> Option<Rc<T>> {
        let shared = self.shared.borrow();
        shared.get(&TypeId::of::<T>())?.clone().downcast().ok()
    }
}

#[cfg(test)]
mod test {
    use super::Extensions;

    #[test]
    fn one_of_each_type() {
        let mut extensions = Extensions::default();
        assert_eq!(extensions.get::<u8>(), None);
        assert_eq!(extensions.insert(1u8), None);
        assert_eq!(extensions.insert("one"), None);
        assert_eq!(extensions.insert(2u8), Some(1));
        assert_eq!(extensions.get(), Some(&2u8));
        assert!(extensions.has::<u8>() && !extensions.has::<u16>());
        *extensions.get_or_default::<u16>() += 3;
        *extensions.get_or_default::<u16>() += 4;
        assert_eq!(extensions.get_mut::<u16>(), Some(&mut 7));
        assert_eq!(extensions.remove::<&str>(), Some("one"));
        assert_eq!(extensions.get::<&str>(), None);
    }
    #[test]
    fn a_shared_one_is_the_same_for_all() {
        use std::cell::Cell;
        let extensions = Extensions::default();
        assert!(extensions.shared_if_made::<Cell<u8>>().is_none());
        let held = extensions.shared::<Cell<u8>>();
        extensions.shared::<Cell<u8>>().set(3);
        assert_eq!(held.get(), 3);
        assert!(!extensions.has::<Cell<u8>>());
        let weak = std::rc::Rc::downgrade(&held);
        drop((held, extensions));
        assert!(weak.upgrade().is_none());
    }
}
