//! Values in an order of their own, each with a key that is never used again.

use indexmap::IndexMap;

/// The values by key, in order.
#[derive(Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "Entries<T>"))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "T: serde::Serialize",
        deserialize = "T: serde::Deserialize<'de>"
    ))
)]
pub(crate) struct Arena<T> {
    /// The key the next value gets.
    next: u32,
    // As a list, as a format may not keep the order of a map.
    #[cfg_attr(feature = "serde", serde(with = "indexmap::map::serde_seq"))]
    values: IndexMap<u32, T>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self {
            next: 0,
            values: IndexMap::new(),
        }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Arena<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.values()).finish()
    }
}

impl<T> Arena<T> {
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub(crate) fn position(&self, id: u32) -> Option<usize> {
        self.values.get_index_of(&id)
    }

    pub(crate) fn contains(&self, id: u32) -> bool {
        self.values.contains_key(&id)
    }

    pub(crate) fn get(&self, id: u32) -> Option<&T> {
        self.values.get(&id)
    }

    pub(crate) fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        self.values.get_mut(&id)
    }

    /// The value at `position`, with its key.
    pub(crate) fn get_at(&self, position: usize) -> Option<(u32, &T)> {
        let (id, value) = self.values.get_index(position)?;
        Some((*id, value))
    }

    pub(crate) fn get_at_mut(&mut self, position: usize) -> Option<&mut T> {
        Some(self.values.get_index_mut(position)?.1)
    }

    pub(crate) fn push(&mut self, value: T) -> u32 {
        self.insert(self.len(), value)
    }

    /// # Panics
    ///
    /// Panics if `position > self.len()`.
    pub(crate) fn insert(&mut self, position: usize, value: T) -> u32 {
        let id = self.next;
        self.next += 1;
        let _none = self.values.shift_insert(position, id, value);
        id
    }

    pub(crate) fn remove(&mut self, id: u32) -> Option<T> {
        self.values.shift_remove(&id)
    }

    pub(crate) fn remove_at(&mut self, position: usize) -> Option<T> {
        Some(self.values.shift_remove_index(position)?.1)
    }

    /// # Panics
    ///
    /// Panics if either position is out of bounds.
    pub(crate) fn swap(&mut self, first: usize, second: usize) {
        self.values.swap_indices(first, second);
    }

    pub(crate) fn sort_by_key<S: Ord>(&mut self, key: impl Fn(&T) -> S) {
        self.values.sort_by(|_, a, _, b| key(a).cmp(&key(b)));
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.values.iter().map(|(id, value)| (*id, value))
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> {
        self.values.values()
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.values.values_mut()
    }
}

impl<T> FromIterator<T> for Arena<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let mut arena = Self::default();
        for value in values {
            arena.push(value);
        }
        arena
    }
}

/// An [`Arena`] as it is serialized.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(bound(deserialize = "T: serde::Deserialize<'de>"))]
struct Entries<T> {
    next: u32,
    #[serde(with = "indexmap::map::serde_seq")]
    values: IndexMap<u32, T>,
}

#[cfg(feature = "serde")]
impl<T> From<Entries<T>> for Arena<T> {
    fn from(Entries { next, values }: Entries<T>) -> Self {
        let after_all = values.keys().max().map_or(0, |id| id.saturating_add(1));
        Self {
            // No key may be given twice, whatever the data says.
            next: next.max(after_all),
            values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Arena;

    fn arena() -> Arena<&'static str> {
        ["c", "a", "b"].into_iter().collect()
    }

    fn order<'a>(arena: &Arena<&'a str>) -> Vec<&'a str> {
        arena.values().copied().collect()
    }

    #[test]
    fn a_removed_key_never_resolves_again() {
        let mut arena = arena();
        assert_eq!(arena.remove(2), Some("b"));
        let new = arena.push("d");
        assert_eq!((arena.get(2), arena.position(2)), (None, None));
        assert_eq!(arena.get(new), Some(&"d"));
    }

    #[test]
    fn keys_follow_their_values_when_the_order_changes() {
        let mut arena = arena();
        let z = arena.insert(1, "z");
        assert_eq!(order(&arena), ["c", "z", "a", "b"]);
        arena.sort_by_key(|value| *value);
        assert_eq!(order(&arena), ["a", "b", "c", "z"]);
        arena.swap(0, 3);
        assert_eq!(order(&arena), ["z", "b", "c", "a"]);
        assert_eq!((arena.position(z), arena.get(z)), (Some(0), Some(&"z")));
        assert_eq!((arena.position(0), arena.get(0)), (Some(2), Some(&"c")));
        let changed: Vec<_> = arena.values_mut().map(|value| *value).collect();
        assert_eq!(changed, order(&arena), "also when they are changed");
    }

    /// Even if the order is not that of the keys, and the data gives a next key
    /// that is taken.
    #[cfg(feature = "serde")]
    #[test]
    fn serializing_keeps_keys_and_order() {
        let mut arena: Arena<String> = arena().values().map(|&value| value.to_owned()).collect();
        arena.sort_by_key(Clone::clone);
        let mut json = serde_json::to_value(&arena).expect("serializes");
        json["next"] = 0.into();
        let mut restored: Arena<String> = serde_json::from_value(json).expect("deserializes");
        assert!(restored.iter().eq(arena.iter()));
        assert_eq!(restored.push("d".to_owned()), 3);
    }
}
