use crate::collection::{handles, kinds, resolves_to};
use crate::{Changes, Collection, Entry, Error, Iter, Result};

/// A map part (layer). Its objects are in [`crate::Omap::objects`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MapPart {
    /// The name of this map part.
    pub name: String,
}

impl MapPart {
    /// Create a new empty map part with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

handles! {
    /// A handle to a part in [`MapParts`]. Objects use it to name their part.
    MapPartId => [];
}

resolves_to! {
    MapPartId: MapPart => MapPart, part => part;
}

kinds! {
    MapPart => MapPartId;
}

/// The map's parts (layers), in file order.
///
/// A map always has at least one part, as in Mapper. The objects are in
/// [`crate::Omap::objects`]. Remove and merge parts through [`crate::Omap`],
/// so their objects are removed or moved too.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapParts {
    pub(crate) parts: Collection<MapPartId>,
}

#[expect(
    clippy::len_without_is_empty,
    reason = "a map always has at least one part, so it is never empty"
)]
impl MapParts {
    /// One empty part named "Map". Only an [`crate::Omap`] makes one, so its
    /// objects are always in its parts.
    pub(crate) fn new() -> Self {
        let mut parts = Collection::default();
        let _first = parts.push(MapPart::new("Map"));
        Self { parts }
    }

    /// These parts as read from a file, or one empty part if there are none.
    #[cfg(any(feature = "rsmap", feature = "xml"))]
    pub(crate) fn restored(parts: Collection<MapPartId>) -> Self {
        if parts.is_empty() {
            Self::new()
        } else {
            Self { parts }
        }
    }

    /// The number of parts.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    /// Whether `id` names a part here.
    pub fn contains(&self, id: MapPartId) -> bool {
        self.parts.contains(id)
    }

    /// The position of the part `id` names, or `None` if it was removed.
    pub fn position(&self, id: MapPartId) -> Option<usize> {
        self.parts.position(id)
    }

    /// Adds a part at the end.
    pub fn add(&mut self, part: MapPart) -> MapPartId {
        self.parts.push(part)
    }

    /// Inserts a part at `position`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if `position > self.len()`.
    pub fn insert(&mut self, position: usize, part: MapPart) -> Result<MapPartId> {
        self.parts.insert(position, part)
    }

    /// The part `id` names, or `None` if it was removed.
    pub fn get(&self, id: MapPartId) -> Option<&MapPart> {
        self.parts.get(id)
    }

    /// The part `id` names, to change, or `None` if it was removed.
    pub fn get_mut(&mut self, id: MapPartId) -> Option<&mut MapPart> {
        self.parts.get_mut(id)
    }

    /// The part at `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, MapPartId, MapPart>> {
        self.parts.at(position)
    }

    /// The part at `position`, to change.
    pub fn at_mut(&mut self, position: usize) -> Option<&mut MapPart> {
        self.parts.at_mut(position)
    }

    /// The first part. A map always has one.
    #[expect(
        clippy::expect_used,
        reason = "the last part cannot be removed, so there is always a first"
    )]
    pub fn first(&self) -> Entry<'_, MapPartId, MapPart> {
        self.parts.at(0).expect("a map has at least one part")
    }

    /// Replaces `id`'s part and returns the old one. Its objects stay.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `id` names no part.
    pub fn replace(&mut self, id: MapPartId, part: MapPart) -> Result<MapPart> {
        self.parts.replace(id, part)
    }

    /// Swaps the parts at two positions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if either position is past the
    /// end.
    pub fn swap(&mut self, first: usize, second: usize) -> Result<()> {
        self.parts.swap(first, second)
    }

    /// Every part with its handle.
    pub fn iter(&self) -> Iter<'_, MapPartId> {
        self.parts.iter()
    }

    /// Which parts changed here since `base`, an earlier clone of these parts.
    /// See [`Changes`].
    pub fn changes_since(&self, base: &Self) -> Changes<MapPartId> {
        self.parts.changes_since(&base.parts)
    }

    /// Every part.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &MapPart> + ExactSizeIterator + Clone {
        self.parts.values()
    }

    /// Every part, to change.
    pub fn values_mut(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = &mut MapPart> + ExactSizeIterator {
        self.parts.values_mut()
    }

    /// The first part with this name.
    pub fn find_by_name(&self, name: &str) -> Option<Entry<'_, MapPartId, MapPart>> {
        self.iter().find(|part| part.name == name)
    }

    /// Removes a part, but not its objects.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `id` is not a part here, or
    /// [`Error::LastPart`] if it is the only part.
    pub(crate) fn remove(&mut self, id: MapPartId) -> Result<MapPart> {
        if self.len() == 1 && self.contains(id) {
            return Err(Error::LastPart);
        }
        self.parts.remove(id).ok_or(Error::NotFound)
    }

    /// Removes every part but the first, but not their objects.
    pub(crate) fn remove_all_but_first(&mut self) {
        self.parts.keep_first();
    }
}

/// Refuses a map without parts.
#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for MapParts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Repr {
            parts: Collection<MapPartId>,
        }
        let Repr { parts } = Repr::deserialize(deserializer)?;
        if parts.is_empty() {
            return Err(serde::de::Error::custom("a map has at least one part"));
        }
        Ok(Self { parts })
    }
}

impl<'a> IntoIterator for &'a MapParts {
    type Item = Entry<'a, MapPartId, MapPart>;
    type IntoIter = Iter<'a, MapPartId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
