//! An ordered collection with stable handles, copied on write.
//!
//! Each item has a handle. A handle stays valid when other items are added,
//! removed or reordered, and in clones of the map. Once its item is removed, a
//! handle never resolves again, even if its slot is reused.
//!
//! A handle records which collection issued it, and a clone of the collection
//! counts as the same one. Used on another map's collection, it names nothing,
//! like a handle to a removed item.
//!
//! Clones count as the same collection, and slot versions only count up within
//! one copy. Once a collection and its clone both change, a handle added to
//! one may name a different item in the other. Going back to a clone to undo
//! is such a case: drop handles created after the clone was taken.
//!
//! Cloning is cheap: clones share every item. The first change to a shared
//! collection copies its index, and changing an item copies only that item.

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use slotmap::SlotMap;

use crate::{Error, Refused, Result};
use sealed::RawHandle as _;

slotmap::new_key_type! {
    /// A slot in one collection.
    struct Slot;
}

/// Which collection issued a handle. Clones of a collection share it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
struct Origin(u32);

impl Origin {
    /// Unique in this process. The counter starts at a random point, so an
    /// origin read back with serde collides with a new one only by chance.
    fn new() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: OnceLock<AtomicU32> = OnceLock::new();
        let next = NEXT.get_or_init(|| {
            use std::hash::BuildHasher as _;
            #[expect(clippy::cast_possible_truncation, reason = "any 32 bits will do")]
            AtomicU32::new(std::hash::RandomState::new().hash_one(0_u8) as u32)
        });
        Self(next.fetch_add(1, Ordering::Relaxed))
    }
}

/// What a handle holds: the collection that issued it and the slot there.
/// Every set uses this key type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Key {
    origin: Origin,
    slot: Slot,
}

/// The traits behind [`Handle`] and [`Kind`]. They are public so they can
/// appear in public signatures, but other crates cannot name them, so cannot
/// implement them or call their methods.
pub(crate) mod sealed {
    use super::Key;

    /// What makes a type a [`super::Handle`].
    pub trait RawHandle: Copy {
        /// What the set stores.
        type Item: Clone;

        /// What a lookup returns.
        type Target;

        /// What a lookup to change returns.
        type Mut<'a>;

        fn from_key(key: Key) -> Self;

        fn key(self) -> Key;

        /// `None` if the item is of a kind this handle cannot name.
        fn narrow(item: &Self::Item) -> Option<&Self::Target>;

        /// As [`Self::narrow`], to change.
        fn narrow_mut(item: &mut Self::Item) -> Option<Self::Mut<'_>>;
    }

    /// What makes a type a [`super::Kind`].
    pub trait RawKind: Sized + 'static {
        /// The handle to an item of this kind.
        type Id: RawHandle<Target = Self>;

        fn into_item(self) -> <Self::Id as RawHandle>::Item;

        fn from_item(item: <Self::Id as RawHandle>::Item) -> Option<Self>;
    }
}

/// A handle to a color, symbol, part or object.
///
/// A handle has three associated types:
///
/// - `Item`: what its set stores, such as [`crate::symbols::Symbol`].
/// - `Target`: what a lookup returns. A [`crate::symbols::LineSymbolId`]
///   returns a [`crate::symbols::LineSymbol`].
/// - `Mut`: what a lookup to change returns. For a handle to several kinds,
///   this is a view such as [`crate::symbols::SymbolMut`] that cannot change
///   the kind.
///
/// Write a bound as `I: Handle<Item = Symbol>`. Only this crate implements
/// `Handle`:
///
/// ```compile_fail
/// // Does not compile
/// #[derive(Clone, Copy)]
/// struct Forged;
/// impl omap::Handle for Forged {}
/// ```
pub trait Handle: sealed::RawHandle {}

impl<T: sealed::RawHandle> Handle for T {}

/// An item type, with `Id` as its handle: [`crate::symbols::LineSymbol`] has
/// [`crate::symbols::LineSymbolId`]. Only this crate implements `Kind`.
pub trait Kind: sealed::RawKind {}

impl<T: sealed::RawKind> Kind for T {}

/// Implements [`Handle`] and [`Kind`] for a handle whose item has one kind.
macro_rules! plain_handle {
    ($handle:ty => $item:ty) => {
        impl $crate::collection::sealed::RawHandle for $handle {
            type Item = $item;
            type Target = $item;
            type Mut<'a> = &'a mut $item;

            fn from_key(key: $crate::collection::Key) -> Self {
                Self(key)
            }

            fn key(self) -> $crate::collection::Key {
                self.0
            }

            fn narrow(item: &$item) -> Option<&$item> {
                Some(item)
            }

            fn narrow_mut(item: &mut $item) -> Option<&mut $item> {
                Some(item)
            }
        }

        impl $crate::collection::sealed::RawKind for $item {
            type Id = $handle;

            fn into_item(self) -> $item {
                self
            }

            fn from_item(item: $item) -> Option<Self> {
                Some(item)
            }
        }
    };
}
pub(crate) use plain_handle;

/// An item and its handle, as returned by lookups and iteration.
///
/// Dereferences to the item. Take the handle with [`Entry::id`] before you
/// change the set.
#[derive(Debug)]
pub struct Entry<'a, Id, T> {
    id: Id,
    value: &'a T,
}

impl<Id: Copy, T> Clone for Entry<'_, Id, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<Id: Copy, T> Copy for Entry<'_, Id, T> {}

impl<'a, Id: Copy, T> Entry<'a, Id, T> {
    pub(crate) fn new(id: Id, value: &'a T) -> Self {
        Self { id, value }
    }

    /// The item's handle.
    pub fn id(self) -> Id {
        self.id
    }

    /// The item, borrowed for as long as the collection is.
    pub fn value(self) -> &'a T {
        self.value
    }
}

impl<Id: Handle> Entry<'_, Id, Id::Item> {
    /// The item's handle as type `I`, or `None` if `I` cannot name this kind.
    ///
    /// ```
    /// # use omap::{Code, symbols::{LinePathSymbolId, LineSymbol, PointSymbolId, SymbolSet}};
    /// let mut symbol_set = SymbolSet::new("Custom");
    /// let _ = symbol_set.add(LineSymbol::new(Code::new(101, 0, 0), "Contour")).expect("adds");
    /// let contour = symbol_set.find_by_code(Code::new(101, 0, 0)).expect("was added");
    /// assert!(contour.narrow::<LinePathSymbolId>().is_some());
    /// assert!(contour.narrow::<PointSymbolId>().is_none());
    /// ```
    pub fn narrow<I: Handle<Item = Id::Item>>(self) -> Option<I> {
        I::narrow(self.value)?;
        Some(I::from_key(self.id.key()))
    }
}

impl<Id, T> Deref for Entry<'_, Id, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

/// An ordered collection with stable handles. See the [module docs](self).
pub(crate) struct Collection<Id: Handle> {
    origin: Origin,
    inner: Arc<Inner<Id::Item>>,
}

#[derive(Clone)]
struct Inner<T> {
    /// The position in `items` of each live handle's item.
    slots: SlotMap<Slot, usize>,
    items: Vec<(Slot, Arc<T>)>,
}

impl<T> Inner<T> {
    /// Updates the slots of the items from position `from` on.
    fn reindex(&mut self, from: usize) {
        let Self { slots, items } = self;
        for (position, (key, _)) in items.iter().enumerate().skip(from) {
            if let Some(slot) = slots.get_mut(*key) {
                *slot = position;
            }
        }
    }
}

/// What changed in a set since an earlier clone of it.
///
/// An item counts as changed once it was taken to change, even if it ends
/// up equal.
/// The clone is the base: if it was itself changed after cloning, an item
/// both copies added may count as changed rather than added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes<Id> {
    /// Items added since, in their order here.
    pub added: Vec<Id>,
    /// Items in both whose value was changed here.
    pub changed: Vec<Id>,
    /// Items removed since, in their order in the clone.
    pub removed: Vec<Id>,
    /// Whether the items in both are in another order here.
    pub reordered: bool,
}

impl<Id> Default for Changes<Id> {
    fn default() -> Self {
        Self {
            added: Vec::new(),
            changed: Vec::new(),
            removed: Vec::new(),
            reordered: false,
        }
    }
}

impl<Id> Changes<Id> {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.changed.is_empty()
            && self.removed.is_empty()
            && !self.reordered
    }
}

impl<Id: Handle> Clone for Collection<Id> {
    fn clone(&self) -> Self {
        Self {
            origin: self.origin,
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<Id: Handle> Default for Collection<Id> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Id: Handle> std::fmt::Debug for Collection<Id>
where
    Id::Item: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.values()).finish()
    }
}

impl<Id: Handle> Collection<Id> {
    /// An empty collection.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            origin: Origin::new(),
            inner: Arc::new(Inner {
                slots: SlotMap::with_capacity_and_key(capacity),
                items: Vec::with_capacity(capacity),
            }),
        }
    }

    /// The slot `key` names here, or `None` if another collection issued it.
    fn slot(&self, key: Key) -> Option<Slot> {
        (key.origin == self.origin).then_some(key.slot)
    }

    /// The handle to `slot` here.
    fn id<I: Handle>(&self, slot: Slot) -> I {
        I::from_key(Key {
            origin: self.origin,
            slot,
        })
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        self.inner.items.len()
    }

    /// Whether there are no items.
    pub fn is_empty(&self) -> bool {
        self.inner.items.is_empty()
    }

    /// The position of `id`'s item. `None` if it was removed or is of
    /// another kind.
    pub fn position<I: Handle<Item = Id::Item>>(&self, id: I) -> Option<usize> {
        let position = *self.inner.slots.get(self.slot(id.key())?)?;
        I::narrow(&self.inner.items[position].1)?;
        Some(position)
    }

    /// What changed here since `base`, an earlier clone of this collection.
    pub fn changes_since(&self, base: &Self) -> Changes<Id> {
        let mut changes = Changes::default();
        if Arc::ptr_eq(&self.inner, &base.inner) {
            return changes;
        }
        let related = self.origin == base.origin;
        let mut kept = Vec::new();
        for (slot, item) in &self.inner.items {
            match base.inner.slots.get(*slot).filter(|_| related) {
                None => changes.added.push(self.id(*slot)),
                Some(&position) => {
                    kept.push(*slot);
                    if !Arc::ptr_eq(item, &base.inner.items[position].1) {
                        changes.changed.push(self.id(*slot));
                    }
                }
            }
        }
        let mut kept_in_base = Vec::with_capacity(kept.len());
        for (slot, _) in &base.inner.items {
            if related && self.inner.slots.contains_key(*slot) {
                kept_in_base.push(*slot);
            } else {
                changes.removed.push(base.id(*slot));
            }
        }
        changes.reordered = kept != kept_in_base;
        changes
    }

    /// Whether this collection, or one it was cloned from, issued `id`. The
    /// item may since have been removed.
    pub fn issued<I: Handle<Item = Id::Item>>(&self, id: I) -> bool {
        id.key().origin == self.origin
    }

    /// Whether `id` names an item here of its kind.
    pub fn contains<I: Handle<Item = Id::Item>>(&self, id: I) -> bool {
        self.get(id).is_some()
    }

    /// The item `id` names. `None` if it was removed or is of another kind.
    pub fn get<I: Handle<Item = Id::Item>>(&self, id: I) -> Option<&I::Target> {
        let position = *self.inner.slots.get(self.slot(id.key())?)?;
        I::narrow(&self.inner.items[position].1)
    }

    /// `id` as a handle of type `I`. `None` if its item was removed or is of a
    /// kind `I` cannot name.
    pub fn narrow<I: Handle<Item = Id::Item>>(
        &self,
        id: impl Handle<Item = Id::Item>,
    ) -> Option<I> {
        let candidate = I::from_key(id.key());
        self.get(candidate)?;
        Some(candidate)
    }

    /// The item at `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, Id, Id::Item>> {
        let (slot, value) = self.inner.items.get(position)?;
        Some(Entry::new(self.id(*slot), value))
    }

    /// The `Arc` of `id`'s item, so tests can check sharing.
    #[cfg(test)]
    fn get_arc(&self, id: Id) -> Option<&Arc<Id::Item>> {
        let (_, item) = self.inner.items.get(self.position(id)?)?;
        Some(item)
    }

    /// The index to change, copied first if a clone shares it.
    fn inner_mut(&mut self) -> &mut Inner<Id::Item> {
        Arc::make_mut(&mut self.inner)
    }

    /// Adds `item` at the end.
    pub fn push_item(&mut self, item: Id::Item) -> Id {
        let inner = self.inner_mut();
        let slot = inner.slots.insert(inner.items.len());
        inner.items.push((slot, Arc::new(item)));
        self.id(slot)
    }

    /// Adds `value` at the end and returns its typed handle.
    pub fn push<K: Kind>(&mut self, value: K) -> K::Id
    where
        K::Id: Handle<Item = Id::Item>,
    {
        K::Id::from_key(self.push_item(value.into_item()).key())
    }

    /// Inserts `value` at `position`.
    ///
    /// # Errors
    ///
    /// Returns `value` in an [`Refused`] if `position > self.len()`.
    pub fn insert<K: Kind>(&mut self, position: usize, value: K) -> Result<K::Id, Refused<K>>
    where
        K::Id: Handle<Item = Id::Item>,
    {
        let len = self.len();
        if position > len {
            return Err(Refused::new(
                value,
                Error::PositionOutOfRange { position, len },
            ));
        }
        let inner = self.inner_mut();
        let slot = inner.slots.insert(position);
        inner
            .items
            .insert(position, (slot, Arc::new(value.into_item())));
        inner.reindex(position + 1);
        Ok(self.id(slot))
    }

    /// Swaps the items at two positions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if either position is past the
    /// end.
    pub fn swap(&mut self, first: usize, second: usize) -> Result<()> {
        let len = self.len();
        if let Some(position) = [first, second].into_iter().find(|&p| p >= len) {
            return Err(Error::PositionOutOfRange { position, len });
        }
        let inner = self.inner_mut();
        inner.items.swap(first, second);
        for position in [first, second] {
            let key = inner.items[position].0;
            if let Some(slot) = inner.slots.get_mut(key) {
                *slot = position;
            }
        }
        Ok(())
    }

    /// Sorts the items by `key`. The sort is stable.
    pub fn sort_by_key<S: Ord>(&mut self, mut key: impl FnMut(&Id::Item) -> S) {
        let inner = self.inner_mut();
        inner.items.sort_by_key(|(_, item)| key(item));
        inner.reindex(0);
    }

    /// Every item with its handle.
    pub fn iter(&self) -> Iter<'_, Id> {
        Iter {
            origin: self.origin,
            items: self.inner.items.iter(),
            id: std::marker::PhantomData,
        }
    }

    /// Every item of kind `K` with its typed handle.
    pub fn iter_of<K: Kind>(&self) -> impl Iterator<Item = Entry<'_, K::Id, K>>
    where
        K::Id: Handle<Item = Id::Item>,
    {
        self.inner
            .items
            .iter()
            .filter_map(|(slot, item)| Some(Entry::new(self.id(*slot), K::Id::narrow(item)?)))
    }

    /// Every item.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Id::Item> + ExactSizeIterator + Clone {
        self.inner.items.iter().map(|(_, item)| item.as_ref())
    }

    /// Removes every item. Their handles never resolve again.
    pub fn clear(&mut self) {
        let inner = self.inner_mut();
        inner.slots.clear();
        inner.items.clear();
    }

    /// Removes and returns `id`'s item. The item is cloned if a clone of the
    /// collection shares it.
    pub fn remove<I: Handle<Item = Id::Item>>(&mut self, id: I) -> Option<Id::Item> {
        let position = self.position(id)?;
        self.remove_at(position)
    }

    /// Removes and returns the item at `position`.
    pub fn remove_at(&mut self, position: usize) -> Option<Id::Item> {
        if position >= self.len() {
            return None;
        }
        let inner = self.inner_mut();
        let (key, value) = inner.items.remove(position);
        inner.slots.remove(key);
        inner.reindex(position);
        Some(Arc::unwrap_or_clone(value))
    }

    /// Removes and returns every item that `matches`.
    pub fn remove_where(&mut self, matches: impl Fn(&Id::Item) -> bool) -> Vec<Id::Item> {
        let Some(first) = self.values().position(&matches) else {
            return Vec::new();
        };
        let inner = self.inner_mut();
        let Inner { slots, items } = &mut *inner;
        let removed = items
            .extract_if(first.., |(_, item)| matches(item))
            .map(|(key, value)| {
                slots.remove(key);
                Arc::unwrap_or_clone(value)
            })
            .collect();
        inner.reindex(first);
        removed
    }

    /// `id`'s item, to change. Copied first if a clone shares it.
    pub fn get_mut<I: Handle<Item = Id::Item>>(&mut self, id: I) -> Option<I::Mut<'_>> {
        I::narrow_mut(self.item_mut(id)?)
    }

    /// `id`'s item, to change, whatever its kind. Copied first if a clone
    /// shares it.
    pub(crate) fn item_mut<I: Handle<Item = Id::Item>>(&mut self, id: I) -> Option<&mut Id::Item> {
        let position = self.position(id)?;
        let (_, item) = &mut self.inner_mut().items[position];
        Some(Arc::make_mut(item))
    }

    /// Replaces `id`'s item with one of the same kind and returns the old one.
    ///
    /// # Errors
    ///
    /// Returns `value` with [`Error::NotFound`] if `id` names no item.
    pub fn replace<K: Kind>(&mut self, id: K::Id, value: K) -> Result<K, Refused<K>>
    where
        K::Id: Handle<Item = Id::Item>,
    {
        let Some(position) = self.position(id) else {
            return Err(Refused::new(value, Error::NotFound));
        };
        let (_, slot) = &mut self.inner_mut().items[position];
        let old = std::mem::replace(slot, Arc::new(value.into_item()));
        match K::from_item(Arc::unwrap_or_clone(old)) {
            Some(old) => Ok(old),
            None => unreachable!("`position` checked the kind"),
        }
    }

    /// The item at `position`, to change. Copied first if a clone shares it.
    pub fn at_mut(&mut self, position: usize) -> Option<&mut Id::Item> {
        if position >= self.len() {
            return None;
        }
        let (_, item) = &mut self.inner_mut().items[position];
        Some(Arc::make_mut(item))
    }

    /// Every item, to change. Each is copied first if a clone shares it.
    pub fn values_mut(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = &mut Id::Item> + ExactSizeIterator {
        self.inner_mut()
            .items
            .iter_mut()
            .map(|(_, item)| Arc::make_mut(item))
    }

    /// Every item that `matches`, to change. Only matching items are copied.
    pub fn values_mut_where(
        &mut self,
        matches: impl Fn(&Id::Item) -> bool,
    ) -> impl Iterator<Item = &mut Id::Item> {
        let items = if self.values().any(&matches) {
            self.inner_mut().items.iter_mut()
        } else {
            [].iter_mut()
        };
        items
            .filter(move |(_, item)| matches(item))
            .map(|(_, item)| Arc::make_mut(item))
    }
}

/// An iterator over items and their handles.
#[derive(Clone)]
pub struct Iter<'a, Id: Handle> {
    origin: Origin,
    items: std::slice::Iter<'a, (Slot, Arc<Id::Item>)>,
    id: std::marker::PhantomData<Id>,
}

impl<'a, Id: Handle> Iter<'a, Id> {
    fn entry(&self, (slot, value): &'a (Slot, Arc<Id::Item>)) -> Entry<'a, Id, Id::Item> {
        let key = Key {
            origin: self.origin,
            slot: *slot,
        };
        Entry::new(Id::from_key(key), value)
    }
}

impl<Id: Handle> std::fmt::Debug for Iter<'_, Id> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Iter")
            .field("remaining", &self.items.len())
            .finish()
    }
}

impl<'a, Id: Handle> Iterator for Iter<'a, Id> {
    type Item = Entry<'a, Id, Id::Item>;

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.items.next()?;
        Some(self.entry(item))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.items.size_hint()
    }
}

impl<Id: Handle> DoubleEndedIterator for Iter<'_, Id> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let item = self.items.next_back()?;
        Some(self.entry(item))
    }
}

impl<Id: Handle> ExactSizeIterator for Iter<'_, Id> {}

impl<Id: Handle> std::iter::FusedIterator for Iter<'_, Id> {}

impl<Id: Handle> FromIterator<Id::Item> for Collection<Id> {
    fn from_iter<I: IntoIterator<Item = Id::Item>>(iter: I) -> Self {
        let iter = iter.into_iter();
        let mut collection = Self::with_capacity(iter.size_hint().0);
        for value in iter {
            let _id = collection.push_item(value);
        }
        collection
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Serialize)]
#[serde(bound(serialize = "T: serde::Serialize"))]
struct ReprRef<'a, T> {
    origin: Origin,
    slots: &'a SlotMap<Slot, usize>,
    items: &'a [(Slot, Arc<T>)],
}

/// Keeps the origin, so handles saved with the collection still resolve.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(bound(deserialize = "T: serde::Deserialize<'de>"))]
struct Repr<T> {
    origin: Origin,
    slots: SlotMap<Slot, usize>,
    items: Vec<(Slot, Arc<T>)>,
}

#[cfg(feature = "serde")]
impl<Id: Handle> serde::Serialize for Collection<Id>
where
    Id::Item: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ReprRef {
            origin: self.origin,
            slots: &self.inner.slots,
            items: &self.inner.items,
        }
        .serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de, Id: Handle> serde::Deserialize<'de> for Collection<Id>
where
    Id::Item: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let Repr {
            origin,
            slots,
            items,
        } = Repr::<Id::Item>::deserialize(deserializer)?;

        if items.len() != slots.len() {
            return Err(D::Error::custom("collection items do not cover every slot"));
        }
        for (position, (key, _)) in items.iter().enumerate() {
            if slots.get(*key) != Some(&position) {
                return Err(D::Error::custom(
                    "collection slot does not point at its item's position",
                ));
            }
        }

        Ok(Self {
            origin,
            inner: Arc::new(Inner { slots, items }),
        })
    }
}

#[expect(clippy::unwrap_used, reason = "tests assert on known-live handles")]
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Collection, Key};
    use slotmap::Key as _;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    pub struct TestId(Key);

    super::plain_handle!(TestId => String);

    type Strings = Collection<TestId>;

    fn collection_of(values: &[&str]) -> Strings {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn order(collection: &Strings) -> Vec<&str> {
        collection.values().map(String::as_str).collect()
    }

    fn id_at(collection: &Strings, position: usize) -> TestId {
        collection.at(position).unwrap().id()
    }

    fn ids(collection: &Strings) -> Vec<TestId> {
        collection.iter().map(|entry| entry.id()).collect()
    }

    fn value(collection: &Strings, id: TestId) -> Option<&str> {
        collection.get(id).map(String::as_str)
    }

    /// The slot a key names, independent of its generation.
    fn slot(id: TestId) -> u64 {
        id.0.slot.data().as_ffi() & 0xffff_ffff
    }

    fn assert_consistent(collection: &Strings) {
        for (position, entry) in collection.iter().enumerate() {
            let id = entry.id();
            assert_eq!(
                collection.position(id),
                Some(position),
                "position disagrees"
            );
            assert_eq!(id_at(collection, position), id, "at disagrees");
            assert_eq!(
                value(collection, id),
                Some(entry.as_str()),
                "handle resolves elsewhere"
            );
        }
        assert_eq!(collection.iter().count(), collection.len());
    }

    #[test]
    fn insert_past_the_end_hands_the_value_back() {
        let mut collection = collection_of(&["a", "b"]);

        let error = collection.insert(5, "c".to_owned()).unwrap_err();

        assert!(matches!(
            error.reason(),
            crate::Error::PositionOutOfRange {
                position: 5,
                len: 2
            }
        ));
        assert_eq!(error.into_value(), "c");
        assert_eq!(order(&collection), ["a", "b"]);
    }

    #[test]
    fn a_removed_handle_never_resolves_again() {
        let mut collection = collection_of(&["a", "b", "c"]);
        let b = id_at(&collection, 1);

        assert_eq!(collection.remove(b).as_deref(), Some("b"));
        assert!(collection.get(b).is_none());

        let added = collection.push("d".to_owned());
        assert_eq!(slot(added), slot(b), "the freed slot is reused");
        assert_ne!(added, b, "under a new version");
        assert!(collection.get(b).is_none());
        assert_consistent(&collection);
    }

    #[test]
    fn inserting_shifts_positions_and_keeps_handles() {
        let mut collection = collection_of(&["a", "c"]);
        let c = id_at(&collection, 1);

        let b = collection.insert(1, "b".to_owned()).unwrap();

        assert_eq!(order(&collection), ["a", "b", "c"]);
        assert_eq!(collection.position(b), Some(1));
        assert_eq!(collection.position(c), Some(2));
        assert_consistent(&collection);

        let front = collection.insert(0, "z".to_owned()).unwrap();
        assert_eq!(order(&collection), ["z", "a", "b", "c"]);
        assert_eq!(collection.position(front), Some(0));
        assert_eq!(collection.position(c), Some(3));
        assert_consistent(&collection);
    }

    #[test]
    fn swapping_exchanges_positions() {
        let mut collection = collection_of(&["a", "b", "c"]);
        let a = id_at(&collection, 0);
        let c = id_at(&collection, 2);

        collection.swap(0, 2).unwrap();

        assert_eq!(order(&collection), ["c", "b", "a"]);
        assert_eq!(collection.position(a), Some(2));
        assert_eq!(collection.position(c), Some(0));
        assert_consistent(&collection);

        assert!(collection.swap(0, 3).is_err());
        assert_eq!(order(&collection), ["c", "b", "a"]);
    }

    #[test]
    fn sorting_reorders_values_without_invalidating_handles() {
        let mut collection = collection_of(&["c", "a", "d", "b"]);
        let ids = ids(&collection);

        collection.sort_by_key(Clone::clone);

        assert_eq!(order(&collection), ["a", "b", "c", "d"]);
        assert_eq!(value(&collection, ids[0]), Some("c"));
        assert_eq!(value(&collection, ids[1]), Some("a"));
        assert_eq!(value(&collection, ids[2]), Some("d"));
        assert_eq!(value(&collection, ids[3]), Some("b"));
        assert_eq!(collection.position(ids[0]), Some(2));
        assert_eq!(collection.position(ids[1]), Some(0));
        assert_consistent(&collection);
    }

    #[test]
    fn changes_since_a_clone_name_each_kind_of_edit() {
        let base = collection_of(&["a", "b", "c", "d"]);
        let ids = ids(&base);
        let mut edited = base.clone();
        assert!(edited.changes_since(&base).is_empty());

        edited.get_mut(ids[0]).unwrap().push('!');
        let _removed = edited.remove(ids[1]);
        let added = edited.push_item("e".to_owned());
        let changes = edited.changes_since(&base);

        assert_eq!(changes.added, [added]);
        assert_eq!(changes.changed, [ids[0]]);
        assert_eq!(changes.removed, [ids[1]]);
        assert!(!changes.reordered, "removing and adding keep the order");

        edited.swap(1, 2).unwrap();
        assert!(edited.changes_since(&base).reordered);
    }

    #[test]
    fn nothing_is_shared_with_another_collection() {
        let base = collection_of(&["a", "b"]);
        let other = collection_of(&["a", "b"]);

        let changes = other.changes_since(&base);

        assert_eq!(changes.added, ids(&other));
        assert_eq!(changes.removed, ids(&base));
        assert!(changes.changed.is_empty());
    }

    #[test]
    fn an_item_in_a_reused_slot_is_added_not_changed() {
        let base = collection_of(&["a", "b"]);
        let ids = ids(&base);
        let mut edited = base.clone();
        let _removed = edited.remove(ids[0]);
        let added = edited.push_item("c".to_owned());
        assert_eq!(slot(added), slot(ids[0]), "the test needs the slot reused");

        let changes = edited.changes_since(&base);

        assert_eq!(changes.added, [added]);
        assert_eq!(changes.removed, [ids[0]]);
        assert!(changes.changed.is_empty());
    }

    #[test]
    fn a_clone_is_isolated_from_changes_to_the_original() {
        let mut collection = collection_of(&["a", "b", "c"]);
        let ids = ids(&collection);
        let snapshot = collection.clone();

        collection.get_mut(ids[0]).unwrap().push('!');
        let _removed = collection.remove(ids[1]);
        let _added = collection.push("d".to_owned());
        collection.swap(0, 1).unwrap();

        assert_eq!(order(&snapshot), ["a", "b", "c"]);
        assert_eq!(value(&snapshot, ids[1]), Some("b"));
        assert_eq!(order(&collection), ["c", "a!", "d"]);
        assert_consistent(&snapshot);
        assert_consistent(&collection);
    }

    #[test]
    fn a_handle_from_another_collection_names_nothing() {
        let first = collection_of(&["a", "b"]);
        let second = collection_of(&["a", "b"]);
        let from_first = ids(&first);

        assert_eq!(
            from_first.iter().map(|id| slot(*id)).collect::<Vec<_>>(),
            ids(&second).iter().map(|id| slot(*id)).collect::<Vec<_>>(),
            "the same slots"
        );
        for id in from_first {
            assert_eq!(value(&second, id), None);
            assert_eq!(second.position(id), None);
            assert_eq!(second.narrow::<TestId>(id), None);
        }
    }

    #[test]
    fn a_clone_resolves_the_original_s_handles() {
        let original = collection_of(&["a", "b"]);
        let mut clone = original.clone();
        let added = clone.push("c".to_owned());

        for (id, expected) in ids(&original).into_iter().zip(["a", "b"]) {
            assert_eq!(value(&clone, id), Some(expected));
        }
        assert_eq!(value(&original, added), None, "added after the clone");
    }

    #[test]
    fn no_item_added_after_clearing_takes_a_cleared_handle() {
        let mut collection = collection_of(&["a", "b"]);
        let ids = ids(&collection);
        let snapshot = collection.clone();

        collection.clear();
        assert!(collection.is_empty());
        let added = collection.push("c".to_owned());

        assert!(
            ids.iter().any(|id| slot(*id) == slot(added)),
            "a freed slot is reused"
        );
        assert!(!ids.contains(&added));
        assert_eq!(value(&collection, ids[0]), None);
        assert_eq!(value(&collection, ids[1]), None);
        assert_eq!(order(&snapshot), ["a", "b"], "a clone keeps its items");
        assert_consistent(&collection);
    }

    #[test]
    fn an_edit_copies_only_the_item_it_touches() {
        let mut collection = collection_of(&["a", "b", "c"]);
        let ids = ids(&collection);
        let snapshot = collection.clone();

        collection.get_mut(ids[1]).unwrap().push('!');

        for &id in &ids {
            let shared = Arc::ptr_eq(
                collection.get_arc(id).unwrap(),
                snapshot.get_arc(id).unwrap(),
            );
            assert_eq!(shared, id != ids[1], "only the edited item is copied");
        }
    }

    #[test]
    fn replacing_hands_back_the_item_it_displaced() {
        let mut collection = collection_of(&["a", "b"]);
        let a = id_at(&collection, 0);

        let old = collection.replace(a, "z".to_owned());

        assert_eq!(old.expect("`a` is here"), "a");
        assert_eq!(order(&collection), ["z", "b"]);
        let _removed = collection.remove(a);
        let refused = collection
            .replace(a, "y".to_owned())
            .expect_err("`a` was removed");
        assert!(matches!(refused.reason(), crate::Error::NotFound));
        assert_eq!(refused.into_value(), "y");
        assert_eq!(order(&collection), ["b"]);
    }

    #[test]
    fn removing_where_takes_the_matches_and_keeps_the_rest_in_order() {
        let mut collection = collection_of(&["a1", "b1", "a2", "b2", "a3"]);
        let ids = ids(&collection);

        let removed = collection.remove_where(|value| value.starts_with('b'));

        assert_eq!(removed, ["b1", "b2"]);
        assert_eq!(order(&collection), ["a1", "a2", "a3"]);
        assert_eq!(collection.position(ids[4]), Some(2));
        assert!(!collection.contains(ids[1]));
        assert!(!collection.contains(ids[3]));
        assert_consistent(&collection);
        assert!(collection.remove_where(|value| value == "z").is_empty());
    }

    #[test]
    fn mutating_where_copies_only_the_matches_out_of_a_shared_collection() {
        let mut collection = collection_of(&["a1", "b1", "a2"]);
        let ids = ids(&collection);
        let snapshot = collection.clone();

        for value in collection.values_mut_where(|value| value.starts_with('a')) {
            value.push('!');
        }

        assert_eq!(order(&collection), ["a1!", "b1", "a2!"]);
        assert_eq!(order(&snapshot), ["a1", "b1", "a2"]);
        for (i, &id) in ids.iter().enumerate() {
            let shared = Arc::ptr_eq(
                collection.get_arc(id).unwrap(),
                snapshot.get_arc(id).unwrap(),
            );
            assert_eq!(shared, i == 1);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn a_collection_round_trips_through_serde() {
        let mut collection = collection_of(&["c", "a", "d", "b"]);
        let doomed = id_at(&collection, 2);
        let _removed = collection.remove(doomed);
        let added = collection.push("e".to_owned());
        collection.sort_by_key(Clone::clone);

        let before: Vec<(TestId, String, usize)> = collection
            .iter()
            .map(|entry| {
                let position = collection.position(entry.id()).unwrap();
                (entry.id(), entry.value().clone(), position)
            })
            .collect();

        let json = serde_json::to_string(&collection).unwrap();
        let mut restored: Strings = serde_json::from_str(&json).unwrap();

        assert_consistent(&restored);
        assert_eq!(order(&restored), order(&collection));
        for (id, expected, position) in before {
            assert_eq!(value(&restored, id), Some(expected.as_str()));
            assert_eq!(restored.position(id), Some(position));
        }
        assert!(restored.get(doomed).is_none(), "a removed value stays gone");
        assert_eq!(value(&restored, added), Some("e"));
        let after = restored.push("f".to_owned());
        assert_ne!(after, doomed, "slot versions survive the round trip");
        assert!(restored.get(doomed).is_none());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn a_broken_order_is_rejected() {
        let collection = collection_of(&["a", "b", "c"]);
        let json = serde_json::to_string(&collection).unwrap();
        let repr: serde_json::Value = serde_json::from_str(&json).unwrap();

        let mut short = repr.clone();
        short["items"].as_array_mut().unwrap().pop();
        assert!(
            serde_json::from_value::<Strings>(short).is_err(),
            "items that miss a slot must be rejected"
        );

        let mut duplicated = repr.clone();
        let first = duplicated["items"][0][0].clone();
        duplicated["items"][1][0] = first;
        assert!(
            serde_json::from_value::<Strings>(duplicated).is_err(),
            "items that name a key twice must be rejected"
        );

        let mut swapped = repr.clone();
        swapped["items"].as_array_mut().unwrap().swap(0, 2);
        assert!(
            serde_json::from_value::<Strings>(swapped).is_err(),
            "a slot pointing at another item's position must be rejected"
        );

        let mut missing = repr;
        missing["slots"].as_array_mut().unwrap().pop();
        assert!(
            serde_json::from_value::<Strings>(missing).is_err(),
            "an item naming a missing slot must be rejected"
        );
    }
}
