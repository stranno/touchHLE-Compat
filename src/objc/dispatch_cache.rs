/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Bounded, positive-only method lookup cache. No references into runtime
//! hash maps, and no caching of receivers, initialization, or failed lookups.
//! Kept independent of the runtime so the cache can be tested on a CI host.

const SLOTS: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    pub class: u32,
    pub selector: u32,
    pub super_call: bool,
}

impl Key {
    #[inline]
    fn index(self) -> usize {
        // Guest pointers are often aligned or nearby. Mix both addresses before
        // masking; the full key is still checked, even on a hash collision.
        let h = self.class.wrapping_mul(0x9e3779b1)
            ^ self.selector.rotate_left(13).wrapping_mul(0x85ebca6b)
            ^ if self.super_call { 0x94d049bb } else { 0 };
        let h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
        ((h ^ (h >> 15)) as usize) & (SLOTS - 1)
    }
}

#[derive(Clone, Copy)]
struct Entry<T> {
    key: Key,
    value: T,
}

pub(crate) struct Cache<T: Copy> {
    // Allocate only on the first successful lookup when explicitly enabled.
    entries: Vec<Option<Entry<T>>>,
}

impl<T: Copy> Cache<T> {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    #[inline]
    pub(crate) fn get(&self, key: Key) -> Option<T> {
        let entry = self.entries.get(key.index())?.as_ref()?;
        (entry.key == key).then_some(entry.value)
    }

    #[inline]
    pub(crate) fn insert(&mut self, key: Key, value: T) {
        if self.entries.is_empty() {
            self.entries.resize(SLOTS, None);
        }
        self.entries[key.index()] = Some(Entry { key, value });
    }

    /// A mutation to any class can change inherited lookups in any subclass.
    /// Drop every entry; class mutations are rare compared to message dispatch.
    pub(crate) fn invalidate(&mut self) {
        self.entries.fill(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(class: u32, selector: u32, super_call: bool) -> Key {
        Key {
            class,
            selector,
            super_call,
        }
    }

    #[test]
    fn disabled_cache_does_not_allocate() {
        let mut cache = Cache::<u32>::new();
        assert_eq!(cache.get(key(4, 8, false)), None);
        cache.invalidate();
        assert_eq!(cache.entries.capacity(), 0);
    }

    #[test]
    fn dispatch_key_distinguishes_class_selector_and_super() {
        let mut cache = Cache::new();
        let base = key(4, 8, false);
        cache.insert(base, 123);
        assert_eq!(cache.get(base), Some(123));
        assert_eq!(cache.get(key(12, 8, false)), None);
        assert_eq!(cache.get(key(4, 12, false)), None);
        assert_eq!(cache.get(key(4, 8, true)), None);
    }

    #[test]
    fn collisions_never_dispatch_to_wrong_method() {
        let first = key(4, 8, false);
        let other = (9..100_000)
            .map(|selector| key(4, selector, false))
            .find(|k| k.index() == first.index())
            .expect("test collision");
        let mut cache = Cache::new();
        cache.insert(first, 1);
        assert_eq!(cache.get(other), None);
        cache.insert(other, 2);
        assert_eq!(cache.get(first), None);
        assert_eq!(cache.get(other), Some(2));
        assert_eq!(cache.entries.len(), SLOTS);
    }

    #[test]
    fn superclass_mutation_invalidates_inherited_lookups() {
        let mut cache = Cache::new();
        let parent = key(4, 8, false);
        let child = key(12, 8, false);
        cache.insert(parent, 1);
        cache.insert(child, 1);
        cache.invalidate();
        assert_eq!(cache.get(parent), None);
        assert_eq!(cache.get(child), None);
        cache.insert(child, 2);
        assert_eq!(cache.get(child), Some(2));
    }
}
