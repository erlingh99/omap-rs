use super::{MapObject, ObjectId};
use crate::collection::Entry;
use crate::parts::{MapPartId, MapParts};
use crate::references::{Live, References as _};
use crate::symbols::SymbolId;
use crate::{Changes, Collection, Error, Refused, Result};

/// An object and its part. Public because [`crate::Handle`] needs it, but
/// other crates cannot name it.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Placed {
    pub(crate) part: MapPartId,
    pub(crate) object: MapObject,
}

/// The map's objects. Each object is in one of the map's parts.
///
/// Add objects with [`crate::Omap::add_object`] and move them with
/// [`crate::Omap::move_object`], which check that the part is in the map.
///
/// An object keeps its handle when it moves to another part. Objects keep the
/// order they were added in, so a read and write keeps the file's order.
///
/// An object in a part that is not in the map fails [`crate::Omap::validate`]
/// and is removed by [`crate::Omap::prune_dangling_references`]. Empty line
/// and area objects are kept, but not written.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct MapObjects {
    objects: Collection<ObjectId>,
}

impl MapObjects {
    /// No objects.
    pub(crate) fn new() -> Self {
        Self {
            objects: Collection::new(),
        }
    }

    /// The number of objects.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Whether there are no objects.
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Whether `id` names an object here.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.objects.contains(id)
    }

    /// The object `id` names, or `None` if it was removed.
    pub fn get(&self, id: ObjectId) -> Option<&MapObject> {
        self.objects.get(id)
    }

    /// The object `id` names, to change.
    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut MapObject> {
        self.objects.get_mut(id)
    }

    /// The part of `id`'s object, or `None` if it was removed.
    pub fn part_of(&self, id: ObjectId) -> Option<MapPartId> {
        let position = self.objects.position(id)?;
        Some(self.objects.at(position)?.part)
    }

    /// Adds an object to `part`, which the caller has checked is in the map.
    /// See [`crate::Omap::add_object`].
    pub(crate) fn add(&mut self, part: MapPartId, object: impl Into<MapObject>) -> ObjectId {
        self.objects.push_item(Placed {
            part,
            object: object.into(),
        })
    }

    /// Replaces `id`'s object and returns the old one. The kind may change.
    ///
    /// # Errors
    ///
    /// Returns `object` with [`Error::NotFound`] if `id` names no object.
    pub fn replace(
        &mut self,
        id: ObjectId,
        object: impl Into<MapObject>,
    ) -> Result<MapObject, Refused<MapObject>> {
        let object = object.into();
        match self.objects.get_mut(id) {
            Some(slot) => Ok(std::mem::replace(slot, object)),
            None => Err(Refused::new(object, Error::NotFound)),
        }
    }

    /// Moves `id`'s object to `part`, which the caller has checked is in the
    /// map. See [`crate::Omap::move_object`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `id` names no object here.
    pub(crate) fn move_to(&mut self, id: ObjectId, part: MapPartId) -> Result<()> {
        self.objects.item_mut(id).ok_or(Error::NotFound)?.part = part;
        Ok(())
    }

    /// Removes and returns `id`'s object.
    pub fn remove(&mut self, id: ObjectId) -> Option<MapObject> {
        Some(self.objects.remove(id)?.object)
    }

    /// Removes every object. Their handles never resolve again.
    pub fn clear(&mut self) {
        self.objects.clear();
    }

    /// Removes and returns every object that `matches`.
    pub fn remove_where(&mut self, matches: impl Fn(&MapObject) -> bool) -> Vec<MapObject> {
        self.objects
            .remove_where(|placed| matches(&placed.object))
            .into_iter()
            .map(|placed| placed.object)
            .collect()
    }

    /// Removes and returns every object drawn with `symbol`.
    pub fn remove_by_symbol(&mut self, symbol: SymbolId) -> Vec<MapObject> {
        self.remove_where(|object| object.symbol() == Some(symbol))
    }

    /// Every object with its handle.
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = Entry<'_, ObjectId, MapObject>> + ExactSizeIterator {
        self.objects
            .iter()
            .map(|entry| Entry::new(entry.id(), &entry.value().object))
    }

    /// What changed here since `base`, an earlier clone of these objects. See
    /// [`Changes`]. An object moved to another part counts as changed.
    pub fn changes_since(&self, base: &Self) -> Changes<ObjectId> {
        self.objects.changes_since(&base.objects)
    }

    /// Every object in `part` with its handle.
    pub fn iter_in(
        &self,
        part: MapPartId,
    ) -> impl DoubleEndedIterator<Item = Entry<'_, ObjectId, MapObject>> {
        self.objects
            .iter()
            .filter(move |entry| entry.part == part)
            .map(|entry| Entry::new(entry.id(), &entry.value().object))
    }

    /// Every object.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &MapObject> + ExactSizeIterator {
        self.objects.values().map(|placed| &placed.object)
    }

    /// Every object, to change.
    pub fn values_mut(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = &mut MapObject> + ExactSizeIterator {
        self.objects.values_mut().map(|placed| &mut placed.object)
    }

    /// Every object that `matches`, to change.
    pub fn filter_mut(
        &mut self,
        matches: impl Fn(&MapObject) -> bool,
    ) -> impl Iterator<Item = &mut MapObject> {
        self.objects
            .values_mut_where(move |placed| matches(&placed.object))
            .map(|placed| &mut placed.object)
    }

    /// The objects drawn with `symbol`.
    pub fn by_symbol(&self, symbol: SymbolId) -> impl Iterator<Item = &MapObject> {
        self.values()
            .filter(move |object| object.symbol() == Some(symbol))
    }

    /// The objects drawn with `symbol`, to change.
    pub fn by_symbol_mut(&mut self, symbol: SymbolId) -> impl Iterator<Item = &mut MapObject> {
        self.filter_mut(move |object| object.symbol() == Some(symbol))
    }
}

impl MapObjects {
    /// Every object with its part.
    pub(crate) fn placed(&self) -> impl Iterator<Item = &Placed> {
        self.objects.values()
    }

    /// Moves every object of `from` to `into`.
    pub(crate) fn move_all(&mut self, from: MapPartId, into: MapPartId) {
        for placed in self.objects.values_mut_where(|placed| placed.part == from) {
            placed.part = into;
        }
    }

    /// Removes and returns every object of `part`.
    pub(crate) fn remove_in(&mut self, part: MapPartId) -> Vec<MapObject> {
        self.objects
            .remove_where(|placed| placed.part == part)
            .into_iter()
            .map(|placed| placed.object)
            .collect()
    }

    /// Removes every object whose part is not in `parts`.
    pub(crate) fn remove_outside(&mut self, parts: &MapParts) {
        let _dropped = self
            .objects
            .remove_where(|placed| !parts.contains(placed.part));
    }

    /// Removes references to missing symbols.
    pub(crate) fn prune(&mut self, live: &Live) {
        for placed in self
            .objects
            .values_mut_where(|placed| placed.object.dangles(live))
        {
            placed.object.prune(live);
        }
    }
}
