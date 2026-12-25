use crate::{Transformable, geo_referencing::try_transform_all};

use geo_types::{Coord, Polygon};

use super::{BezierPath, FlattenedPath, ObjectTags, Tags};
use crate::{Error, NonNegativeF64, Result, symbols::AreaPathSymbolId, utils::LocalTransform};

/// A polygon whose exterior and interior rings retain straight and cubic
/// Bézier segments and dash-point metadata.
///
/// A ring in a file can be open. The area is filled as if it was closed, but
/// the outline of a combined symbol is not drawn between its ends.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BezierPolygon {
    /// The polygon's exterior ring.
    pub(crate) exterior: BezierPath,
    /// The polygon's interior rings.
    pub(crate) interiors: Vec<BezierPath>,
}

impl BezierPolygon {
    /// Construct a polygon, closing every nonempty ring with a straight segment.
    ///
    /// # Errors
    ///
    /// Returns an error when a path is invalid.
    pub fn new(mut exterior: BezierPath, mut interiors: Vec<BezierPath>) -> Result<Self> {
        exterior.validate()?;
        exterior.close();
        interiors.retain(|ring| !ring.is_empty());
        for ring in &mut interiors {
            ring.validate()?;
            ring.close();
        }
        Ok(Self {
            exterior,
            interiors,
        })
    }

    /// Construct an empty polygon.
    pub fn empty() -> Self {
        Self {
            exterior: BezierPath::empty(),
            interiors: Vec::new(),
        }
    }

    /// Fit smooth Bézier paths to every ring within `allowed_error`.
    ///
    /// Every fitted vertex initially has its forced dash-point state disabled.
    /// Empty interior rings are omitted, and an empty exterior produces an
    /// empty polygon.
    ///
    /// Unlike [`From<Polygon>`], which preserves every input segment as a
    /// straight line, this method may replace several input segments with one
    /// cubic Bézier segment.
    ///
    /// # Errors
    ///
    /// Returns an error when a nonempty ring contains fewer than two
    /// coordinates or `allowed_error` is too small for fitting.
    pub fn fit_polygon(polygon: Polygon, allowed_error: NonNegativeF64) -> Result<Self> {
        let (exterior, interiors) = polygon.into_inner();
        let exterior = if exterior.0.is_empty() {
            BezierPath::empty()
        } else {
            BezierPath::fit_line_string(exterior, allowed_error)?
        };
        let interiors = interiors
            .into_iter()
            .filter(|ring| !ring.0.is_empty())
            .map(|ring| BezierPath::fit_line_string(ring, allowed_error))
            .collect::<Result<Vec<_>>>()?;
        Self::new(exterior, interiors)
    }

    /// Get the exterior ring.
    pub fn exterior(&self) -> &BezierPath {
        &self.exterior
    }

    /// Get the interior rings.
    pub fn interiors(&self) -> &[BezierPath] {
        &self.interiors
    }

    /// Get mutable access to the exterior ring.
    pub fn exterior_mut(&mut self) -> &mut BezierPath {
        &mut self.exterior
    }

    /// Get mutable access to the interior rings.
    pub fn interiors_mut(&mut self) -> &mut [BezierPath] {
        &mut self.interiors
    }

    /// Consume the polygon and return its rings.
    pub fn into_parts(self) -> (BezierPath, Vec<BezierPath>) {
        (self.exterior, self.interiors)
    }

    /// Return whether the exterior ring is empty.
    pub fn is_empty(&self) -> bool {
        self.exterior.is_empty()
    }

    /// Flatten every ring while retaining dash-point metadata. Open rings are
    /// closed, as they are filled as if they were.
    ///
    /// # Errors
    ///
    /// Returns an error when a tolerance is too small or a ring is invalid.
    pub fn flatten(&self, allowed_error: NonNegativeF64) -> Result<FlattenedPolygon> {
        let flatten = |ring: &BezierPath| {
            let mut ring = std::borrow::Cow::Borrowed(ring);
            if !ring.is_closed() {
                ring.to_mut().close();
            }
            ring.flatten(allowed_error)
        };
        let exterior = flatten(&self.exterior)?;
        let interiors = self
            .interiors
            .iter()
            .filter(|ring| !ring.is_empty())
            .map(flatten)
            .collect::<Result<Vec<_>>>()?;
        FlattenedPolygon::new(exterior, interiors)
    }

    /// Reverse the winding order of every ring.
    pub fn reverse(&mut self) {
        self.exterior.reverse();
        for ring in &mut self.interiors {
            ring.reverse();
        }
    }

    /// Every ring, the exterior first.
    pub fn rings(&self) -> impl Iterator<Item = &BezierPath> {
        std::iter::once(&self.exterior).chain(&self.interiors)
    }

    /// Validate the metadata of every ring.
    ///
    /// # Errors
    ///
    /// Returns an error when a path is invalid.
    pub fn validate(&self) -> Result<()> {
        self.rings().try_for_each(BezierPath::validate)
    }
}

/// Every ring is transformed; topology and dash-point metadata are kept.
impl Transformable for BezierPolygon {
    fn try_transform<E>(
        mut self,
        transform: impl Fn(Coord) -> Result<Coord, E>,
    ) -> Result<Self, E> {
        self.exterior = self.exterior.try_transform(&transform)?;
        self.interiors = try_transform_all(self.interiors, transform)?;
        Ok(self)
    }
}

impl From<Polygon> for BezierPolygon {
    fn from(polygon: Polygon) -> Self {
        let (exterior, interiors) = polygon.into_inner();
        Self {
            exterior: exterior.into(),
            interiors: interiors.into_iter().map(BezierPath::from).collect(),
        }
    }
}

/// An owned flattened polygon whose rings retain dash-point metadata.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlattenedPolygon {
    /// The flattened exterior ring.
    exterior: FlattenedPath,
    /// The flattened interior rings.
    interiors: Vec<FlattenedPath>,
}

impl FlattenedPolygon {
    /// Construct a flattened polygon from closed rings.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OpenPolygonRing`] when a nonempty ring is not closed.
    pub fn new(exterior: FlattenedPath, interiors: Vec<FlattenedPath>) -> Result<Self> {
        if (!exterior.geometry().0.is_empty() && !exterior.geometry().is_closed())
            || interiors
                .iter()
                .any(|ring| !ring.geometry().0.is_empty() && !ring.geometry().is_closed())
        {
            return Err(Error::OpenPolygonRing);
        }
        Ok(Self {
            exterior,
            interiors,
        })
    }

    /// Get the exterior ring.
    pub fn exterior(&self) -> &FlattenedPath {
        &self.exterior
    }

    /// Get the interior rings.
    pub fn interiors(&self) -> &[FlattenedPath] {
        &self.interiors
    }

    /// Consume the polygon and return its rings.
    pub fn into_parts(self) -> (FlattenedPath, Vec<FlattenedPath>) {
        (self.exterior, self.interiors)
    }

    /// Consume the flattened polygon and discard dash metadata.
    pub fn into_polygon(self) -> Polygon {
        let exterior = self.exterior.into_parts().0;
        let interiors = self
            .interiors
            .into_iter()
            .map(|ring| ring.into_parts().0)
            .collect();
        Polygon::new(exterior, interiors)
    }
}

impl From<FlattenedPolygon> for BezierPolygon {
    fn from(polygon: FlattenedPolygon) -> Self {
        let (exterior, interiors) = polygon.into_parts();
        Self {
            exterior: exterior.into(),
            interiors: interiors.into_iter().map(BezierPath::from).collect(),
        }
    }
}

/// A fill pattern rotation and origin. The format also has one on line
/// objects, where it has no effect.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PatternRotation {
    /// Rotation of the fill pattern in radians.
    pub rotation: f64,
    /// Origin coordinate for the pattern.
    pub coord: Coord,
}

impl PatternRotation {
    /// Moves the origin and turns the pattern with a transform around it.
    pub(super) fn apply(&mut self, local: &LocalTransform) {
        self.coord = local.position;
        self.rotation = local.rotate(self.rotation);
    }
}

/// An area object whose geometry retains straight and cubic rings.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AreaObject {
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "ObjectTags::is_empty")
    )]
    pub(crate) tags: ObjectTags,
    /// The fill-pattern rotation and origin.
    pub pattern_rotation: PatternRotation,
    /// The area or combined-area symbol used to render this object.
    pub symbol: Option<AreaPathSymbolId>,
    /// Where the object is, in mm of paper.
    pub geometry: BezierPolygon,
}

impl AreaObject {
    /// Create an area object from a Bézier or `geo_types` polygon.
    pub fn new(symbol: Option<AreaPathSymbolId>, geometry: impl Into<BezierPolygon>) -> Self {
        Self {
            tags: ObjectTags::default(),
            pattern_rotation: PatternRotation::default(),
            symbol,
            geometry: geometry.into(),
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

    /// The geometry flattened into straight segments.
    ///
    /// # Errors
    ///
    /// Returns an error when flattening fails.
    pub fn flatten(&self, allowed_error: NonNegativeF64) -> Result<FlattenedPolygon> {
        self.geometry.flatten(allowed_error)
    }

    /// Replace the rings with straight flattened segments.
    pub fn replace_with_flattened(&mut self, geometry: FlattenedPolygon) {
        self.geometry = geometry.into();
    }

    /// Permanently replace curves with their flattened straight segments. Open
    /// rings stay open.
    ///
    /// # Errors
    ///
    /// Returns an error when flattening fails. The object is then unchanged.
    pub fn flatten_in_place(&mut self, allowed_error: NonNegativeF64) -> Result<()> {
        let flatten = |ring: &BezierPath| Ok(ring.flatten(allowed_error)?.into());
        self.geometry = BezierPolygon {
            exterior: flatten(&self.geometry.exterior)?,
            interiors: self
                .geometry
                .interiors
                .iter()
                .map(flatten)
                .collect::<Result<_>>()?,
        };
        Ok(())
    }

    /// Transform the polygon and pattern orientation.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(Coord) -> Coord,
    {
        let geometry =
            std::mem::replace(&mut self.geometry, BezierPolygon::empty()).transform(&transform);
        let pattern = LocalTransform::at(self.pattern_rotation.coord, &transform);

        self.geometry = geometry;
        self.pattern_rotation.apply(&pattern);
    }

    /// Try to transform the polygon and pattern orientation.
    ///
    /// # Errors
    ///
    /// Returns the first transformation error. The object is unchanged on
    /// failure.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(Coord) -> Result<Coord, E>,
    {
        let geometry = self.geometry.clone().try_transform(&transform)?;
        let pattern = LocalTransform::try_at(self.pattern_rotation.coord, &transform)?;

        self.geometry = geometry;
        self.pattern_rotation.apply(&pattern);
        Ok(())
    }

    /// Reverse the winding order of every ring.
    pub fn reverse(&mut self) {
        self.geometry.reverse();
    }
}

#[cfg(test)]
mod tests {
    use geo_types::{LineString, Polygon};

    use super::{AreaObject, BezierPolygon};
    use crate::{NonNegativeF64, Result, objects::BezierSegment};

    #[test]
    fn fitted_polygon_can_construct_area_object() -> Result<()> {
        let polygon = Polygon::new(
            LineString::from(vec![
                (0.0, 2.0),
                (1.4, 1.4),
                (2.0, 0.0),
                (1.4, -1.4),
                (0.0, -2.0),
                (-1.4, -1.4),
                (-2.0, 0.0),
                (-1.4, 1.4),
                (0.0, 2.0),
            ]),
            vec![LineString::from(vec![
                (0.0, 1.0),
                (0.7, 0.7),
                (1.0, 0.0),
                (0.7, -0.7),
                (0.0, -1.0),
                (-0.7, -0.7),
                (-1.0, 0.0),
                (-0.7, 0.7),
                (0.0, 1.0),
            ])],
        );
        let polygon = BezierPolygon::fit_polygon(polygon, NonNegativeF64::clamped_from(0.2))?;
        let area = AreaObject::new(None, polygon);

        assert_eq!(area.geometry.interiors().len(), 1);
        for ring in std::iter::once(area.geometry.exterior()).chain(area.geometry.interiors()) {
            assert!(ring.is_closed());
            assert_eq!(ring.num_vertices(), ring.num_segments() + 1);
            assert!(ring.vertex_is_dash_point().iter().all(|flag| !flag));
        }
        assert!(
            area.geometry
                .exterior()
                .geometry()
                .segments()
                .any(BezierSegment::is_bezier_curve)
        );
        Ok(())
    }
}
