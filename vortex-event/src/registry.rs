//! The registry of the events and of the hooks on each. An event is known by its type (its
//! `'static` version: an event may borrow what it is about), and its hooks run in the order they
//! were registered.

use std::any::TypeId;

use anyhow::Result;
use hashbrown::hash_map::Entry;
use hashbrown::HashMap;
use parking_lot::RwLock;

use crate::hook::ErasedHook;
use crate::runtime_local;

pub struct Registry {
    hooks: HashMap<TypeId, Vec<ErasedHook>, foldhash::fast::FixedState>,
}

impl Registry {
    pub fn register_event<E: Event + 'static>(&mut self) {
        let ty = TypeId::of::<E>();
        assert_eq!(ty, TypeId::of::<E::Static>());
        match self.hooks.entry(ty) {
            Entry::Occupied(_) => {
                // don't warn during tests to avoid log spam
                #[cfg(not(feature = "integration_test"))]
                panic!("Event {} was registered multiple times", E::ID);
            }
            Entry::Vacant(entry) => {
                entry.insert(Vec::new());
            }
        }
    }

    /// # Safety
    ///
    /// `hook` must be totally generic over all lifetime parameters of `E`. For
    /// example if `E` was a known type `Foo<'a, 'b> then the correct trait bound
    /// would be `F: for<'a, 'b, 'c> Fn(&'a mut Foo<'b, 'c>)` but there is no way to
    /// express that kind of constraint for a generic type with the rust type system
    /// right now.
    pub unsafe fn register_hook<E: Event>(
        &mut self,
        hook: impl Fn(&mut E) -> Result<()> + 'static + Send + Sync,
    ) {
        let Some(hooks) = self.hooks.get_mut(&TypeId::of::<E::Static>()) else {
            panic!("Tried to register handler for unknown event {}", E::ID);
        };
        hooks.push(ErasedHook::new(hook));
    }

    pub fn dispatch<E: Event>(&self, event: &mut E) {
        let Some(hooks) = self.hooks.get(&TypeId::of::<E::Static>()) else {
            log::error!("Dispatched unknown event {}", E::ID);
            return;
        };
        for hook in hooks {
            // safety: the hooks of a type were registered for it
            if let Err(err) = unsafe { hook.call(event) } {
                log::error!("{} hook failed: {err:#?}", E::ID);
                crate::status::report_blocking(err);
            }
        }
    }
}

// Process-wide: the hooks are code, registered once; what they work on comes with the event.
runtime_local! {
    static REGISTRY: RwLock<Registry> = RwLock::new(Registry {
        // hardcoded random number is good enough here we don't care about DOS resistance
        // and avoids the additional complexity of `Option<Registry>`
        hooks: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(72536814787)),
    });
}

pub(crate) fn with<T>(f: impl FnOnce(&Registry) -> T) -> T {
    // a hook may dispatch another event: that read must not wait for a writer that waits for
    // this one
    f(&REGISTRY.read_recursive())
}

pub(crate) fn with_mut<T>(f: impl FnOnce(&mut Registry) -> T) -> T {
    f(&mut REGISTRY.write())
}

/// How many times a hook with a condition ran, for the tests of what an idle feature costs.
#[cfg(feature = "integration_test")]
pub mod runs {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Process-wide: for the tests, which each have a runtime.
    crate::runtime_local! {
        static RUNS: AtomicUsize = AtomicUsize::new(0);
    }

    pub fn count() -> usize {
        RUNS.load(Ordering::Relaxed)
    }

    pub fn add() {
        RUNS.fetch_add(1, Ordering::Relaxed);
    }
}

/// # Safety
/// The number of specified lifetimes and the static type *must* be correct.
/// This is ensured automatically by the [`events`](crate::events)
/// macro.
pub unsafe trait Event: Sized {
    /// Its type's name, for messages.
    const ID: &'static str;
    const LIFETIMES: usize;
    type Static: Event + 'static;
}
