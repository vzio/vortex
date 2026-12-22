//! What the crates above keep in the editor, each thing under its own type: the state of a
//! feature lives as long as the editor whose session it is about, and two editors in one process
//! never share it.

use std::{
    any::{Any, TypeId},
    collections::HashMap,
};

/// Values by their type, at most one of each.
#[derive(Default)]
pub struct Extensions(HashMap<TypeId, Box<dyn Any>>);

impl Extensions {
    pub fn has<T: Any>(&self) -> bool {
        self.0.contains_key(&TypeId::of::<T>())
    }

    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn get_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.0.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }

    /// The `T`, made now if there is none yet.
    pub fn get_or_default<T: Any + Default>(&mut self) -> &mut T {
        self.0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::<T>::default())
            .downcast_mut()
            .expect("kept under its own type")
    }

    /// Keeps `value`, in place of the `T` there was, which it returns.
    pub fn insert<T: Any>(&mut self, value: T) -> Option<T> {
        let old = self.0.insert(TypeId::of::<T>(), Box::new(value))?;
        old.downcast().ok().map(|old| *old)
    }

    /// Takes the `T` out: its state ends, or is used with the editor at hand and given back with
    /// [`Self::insert`].
    pub fn remove<T: Any>(&mut self) -> Option<T> {
        let value = self.0.remove(&TypeId::of::<T>())?;
        value.downcast().ok().map(|value| *value)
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
}
