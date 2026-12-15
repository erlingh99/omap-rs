use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, Event},
};

use super::{MapPart, MapPartId};

use crate::{
    Changes, Collection, Entry, Error, Iter, OmapSection, Refused, Result,
    objects::{MapObject, MapObjects},
    symbols::SymbolSet,
    utils::try_get_attr_raw,
};

/// The map's parts (layers), in file order.
///
/// A map always has at least one part, as in Mapper, and one of them is the
/// current part, which [`crate::Omap::add_object`] adds to. The objects are in
/// [`crate::Omap::objects`]. Remove and merge parts through [`crate::Omap`],
/// so their objects are removed or moved too.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapParts {
    parts: Collection<MapPartId>,
    /// Always one of `parts`.
    current: MapPartId,
}

#[expect(
    clippy::len_without_is_empty,
    reason = "a map always has at least one part, so it is never empty"
)]
impl MapParts {
    /// One empty part named "Map". Only an [`crate::Omap`] makes one, so its
    /// objects are always in its parts.
    pub(crate) fn new() -> Self {
        let mut parts = Collection::new();
        let current = parts.push(MapPart::new("Map"));
        Self { parts, current }
    }

    /// The part new objects go to. Always one of the parts.
    pub fn current(&self) -> MapPartId {
        self.current
    }

    /// Makes `id` the current part.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`], and changes nothing, if `id` is not a
    /// part here.
    pub fn set_current(&mut self, id: MapPartId) -> Result<()> {
        if !self.contains(id) {
            return Err(Error::NotFound);
        }
        self.current = id;
        Ok(())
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
    /// Returns `part` in an [`Refused`] if `position > self.len()`.
    pub fn insert(
        &mut self,
        position: usize,
        part: MapPart,
    ) -> Result<MapPartId, Refused<MapPart>> {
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
    /// Returns `part` with [`crate::Error::NotFound`] if `id` names no part.
    pub fn replace(&mut self, id: MapPartId, part: MapPart) -> Result<MapPart, Refused<MapPart>> {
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

    /// What changed here since `base`, an earlier clone of these parts. See
    /// [`Changes`].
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

    /// Removes a part, but not its objects. If it was current, the part
    /// before it becomes current, or the next one if it was first.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NotFound`] if `id` is not a part here, or
    /// [`Error::LastPart`] if it is the only part.
    pub(crate) fn remove(&mut self, id: MapPartId) -> Result<MapPart> {
        let position = self.parts.position(id).ok_or(Error::NotFound)?;
        if self.len() == 1 {
            return Err(Error::LastPart);
        }
        let removed = self.parts.remove_at(position).ok_or(Error::NotFound)?;
        if self.current == id {
            let replacement = self.parts.at(position.saturating_sub(1));
            if let Some(replacement) = replacement {
                self.current = replacement.id();
            }
        }
        Ok(removed)
    }

    /// Removes every part but the first, which becomes current. Not their
    /// objects.
    pub(crate) fn remove_all_but_first(&mut self) {
        while self.parts.len() > 1 {
            let _removed = self.parts.remove_at(self.parts.len() - 1);
        }
        self.current = self.first().id();
    }
}

/// Refuses a map without parts, or whose current part is not one of them.
#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for MapParts {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Repr {
            parts: Collection<MapPartId>,
            current: MapPartId,
        }
        let Repr { parts, current } = Repr::deserialize(deserializer)?;
        if parts.is_empty() {
            return Err(serde::de::Error::custom("a map has at least one part"));
        }
        if !parts.contains(current) {
            return Err(serde::de::Error::custom(
                "the current part is not one of the parts",
            ));
        }
        Ok(Self { parts, current })
    }
}

impl<'a> IntoIterator for &'a MapParts {
    type Item = Entry<'a, MapPartId, MapPart>;
    type IntoIter = Iter<'a, MapPartId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl MapParts {
    /// Writes the parts and their objects. Objects in missing parts are left
    /// out.
    pub(crate) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        objects: &MapObjects,
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        let mut by_part: Vec<Vec<&MapObject>> = vec![Vec::new(); self.len()];
        for placed in objects.placed() {
            if let Some(position) = self.position(placed.part) {
                by_part[position].push(&placed.object);
            }
        }

        let current = self.position(self.current).unwrap_or_default();
        writer.write_event(Event::Start(BytesStart::new("parts").with_attributes([
            ("count", self.len().to_string().as_str()),
            ("current", current.to_string().as_str()),
        ])))?;
        writer.get_mut().write_all(b"\n")?;

        for (part, objects) in self.parts.values().zip(by_part) {
            part.write(writer, &objects, symbol_set)?;
            writer.get_mut().write_all(b"\n")?;
        }

        writer.write_event(Event::End(BytesEnd::new("parts")))?;
        Ok(())
    }

    /// Read the parts and their objects. A missing or unreadable current
    /// part reads as the first.
    pub(crate) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        start: &BytesStart<'_>,
        symbol_set: &SymbolSet,
    ) -> Result<(Self, MapObjects)> {
        let current_position: usize = try_get_attr_raw(start, "current")
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut parts = Collection::<MapPartId>::new();
        let mut objects = MapObjects::new();

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(bytes_start) => {
                    if matches!(bytes_start.local_name().as_ref(), "part") {
                        let (part, part_objects) =
                            MapPart::parse(reader, &bytes_start, symbol_set)?;
                        let id = parts.push(part);
                        for object in part_objects {
                            objects.add(id, object);
                        }
                    }
                }
                Event::End(bytes_end) if bytes_end.local_name().as_ref() == "parts" => break,
                Event::Eof => {
                    return Err(Error::UnexpectedEof(OmapSection::Parts));
                }
                _ => (),
            }
        }

        // Mapper always writes a part. Read a file without one as one empty part.
        let Some(first) = parts.at(0).map(|part| part.id()) else {
            return Ok((Self::new(), objects));
        };
        let current = parts.at(current_position).map_or(first, |part| part.id());
        Ok((Self { parts, current }, objects))
    }
}

#[cfg(test)]
mod tests {
    use super::MapParts;
    use crate::{Error, parts::MapPart};

    #[test]
    fn removing_the_current_part_makes_the_one_before_current() {
        let mut parts = MapParts::new();
        let first = parts.first().id();
        let second = parts.add(MapPart::new("Second"));
        let third = parts.add(MapPart::new("Third"));

        assert_eq!(parts.current(), first, "a new set starts on its first part");
        parts.set_current(third).expect("a part here");
        let _removed = parts.remove(third).expect("not the last part");
        assert_eq!(parts.current(), second);

        parts.set_current(first).expect("a part here");
        let _removed = parts.remove(first).expect("not the last part");
        assert_eq!(parts.current(), second, "the next part, as first was first");

        assert!(
            matches!(parts.set_current(first), Err(Error::NotFound)),
            "a removed part"
        );
        assert_eq!(parts.current(), second);
    }

    #[test]
    fn insert_and_find_by_name() {
        let mut parts = MapParts::new();
        let top = parts.insert(0, MapPart::new("Top")).expect("in range");

        assert_eq!(parts.find_by_name("Top").map(|part| part.id()), Some(top));
        let map = parts.find_by_name("Map").map(|part| part.id());
        assert_eq!(map.and_then(|id| parts.position(id)), Some(1));
        assert!(parts.find_by_name("Missing").is_none());
        assert!(parts.insert(3, MapPart::new("past the end")).is_err());
    }
}
