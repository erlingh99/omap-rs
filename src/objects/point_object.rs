use geo_types::{Coord, Point};

use crate::{
    Result,
    objects::{ObjectTags, Tags},
    symbols::PointSymbolId,
    utils::LocalTransform,
};

/// A point object placed at a single location on the map.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PointObject {
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "ObjectTags::is_empty")
    )]
    pub(crate) tags: ObjectTags,
    /// Rotation of the symbol in radians.
    pub rotation: f64,
    /// The point symbol used to render this object, or `None` for the
    /// format's unknown-symbol sentinel.
    pub symbol: Option<PointSymbolId>,
    /// Where the object is, in mm of paper.
    pub geometry: Point,
}

impl PointObject {
    /// Create a new point object with the given symbol and position.
    pub fn new(symbol: Option<PointSymbolId>, geometry: Point) -> Self {
        Self {
            tags: ObjectTags::default(),
            rotation: 0.0,
            symbol,
            geometry,
        }
    }

    /// The tags associated with the object.
    pub fn tags(&self) -> &Tags {
        self.tags.get()
    }

    /// Mutably access the tags, allocating the map on first use.
    pub fn tags_mut(&mut self) -> &mut Tags {
        self.tags.get_mut()
    }

    /// Transform the point position and symbol rotation.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(Coord) -> Coord,
    {
        let local = LocalTransform::at(self.geometry.0, transform);
        self.geometry.0 = local.position;
        self.rotation = local.rotate(self.rotation);
    }

    /// Try to transform the point position and symbol rotation.
    ///
    /// # Errors
    ///
    /// Returns any error produced by `transform`. The object is unchanged on
    /// failure.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(Coord) -> Result<Coord, E>,
    {
        let local = LocalTransform::try_at(self.geometry.0, transform)?;
        self.geometry.0 = local.position;
        self.rotation = local.rotate(self.rotation);
        Ok(())
    }
}
