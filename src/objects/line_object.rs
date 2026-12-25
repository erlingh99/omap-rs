use crate::{Transformable, geo_referencing::try_transform_all};

use geo_types::Coord;

use super::{BezierPath, FlattenedPath, ObjectTags, PatternRotation, Tags};
use crate::{NonNegativeF64, Result, symbols::LinePathSymbolId, utils::LocalTransform};

/// The paths of a line object. Nearly every line has exactly one, but a file can
/// have several, such as one for each ring of an area with a hole.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BezierPaths {
    // Not in a `Vec` with the others, to save an allocation per line.
    first: BezierPath,
    others: Vec<BezierPath>,
}

impl BezierPaths {
    /// The first path, which is empty if there are none.
    pub fn first(&self) -> &BezierPath {
        &self.first
    }

    /// The first path, to change.
    pub fn first_mut(&mut self) -> &mut BezierPath {
        &mut self.first
    }

    /// Every path.
    pub fn iter(&self) -> impl Iterator<Item = &BezierPath> {
        std::iter::once(&self.first).chain(&self.others)
    }

    /// Every path, to change.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut BezierPath> {
        std::iter::once(&mut self.first).chain(&mut self.others)
    }

    /// Adds a path at the end.
    pub fn push(&mut self, path: BezierPath) {
        if self.is_empty() {
            self.first = path;
        } else {
            self.others.push(path);
        }
    }

    /// Whether every path is empty.
    pub fn is_empty(&self) -> bool {
        self.iter().all(BezierPath::is_empty)
    }
}

impl<P: Into<BezierPath>> From<P> for BezierPaths {
    fn from(path: P) -> Self {
        Self {
            first: path.into(),
            others: Vec::new(),
        }
    }
}

impl<P: Into<BezierPath>> FromIterator<P> for BezierPaths {
    fn from_iter<T: IntoIterator<Item = P>>(paths: T) -> Self {
        let mut paths = paths.into_iter().map(Into::into);
        Self {
            first: paths.next().unwrap_or_else(BezierPath::empty),
            others: paths.collect(),
        }
    }
}

impl IntoIterator for BezierPaths {
    type Item = BezierPath;
    type IntoIter = std::iter::Chain<std::iter::Once<BezierPath>, std::vec::IntoIter<BezierPath>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self.first).chain(self.others)
    }
}

/// Every path is transformed; topology and marks are kept.
impl Transformable for BezierPaths {
    fn try_transform<E>(self, transform: impl Fn(Coord) -> Result<Coord, E>) -> Result<Self, E> {
        Ok(Self {
            first: self.first.try_transform(&transform)?,
            others: try_transform_all(self.others, transform)?,
        })
    }
}

/// A line object whose geometry retains straight and cubic segments.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LineObject {
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "ObjectTags::is_empty")
    )]
    pub(crate) tags: ObjectTags,
    /// The line or combined-line symbol used to render this object.
    pub symbol: Option<LinePathSymbolId>,
    /// Where the object is, in mm of paper.
    pub geometry: BezierPaths,
    /// `None` if it is the default. Boxed, as it is on nearly every line.
    pub(crate) pattern_rotation: Option<Box<PatternRotation>>,
}

impl LineObject {
    /// Create a line object from a Bézier path, flattened path, or line string.
    /// To give it several paths, collect them into [`BezierPaths`].
    pub fn new(symbol: Option<LinePathSymbolId>, geometry: impl Into<BezierPaths>) -> Self {
        Self {
            tags: ObjectTags::default(),
            symbol,
            geometry: geometry.into(),
            pattern_rotation: None,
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

    /// The rotation and origin of a fill pattern. The format has them on lines
    /// too, where they have no effect.
    pub fn pattern_rotation(&self) -> PatternRotation {
        self.pattern_rotation
            .as_deref()
            .copied()
            .unwrap_or_default()
    }

    /// Sets the rotation and origin of a fill pattern.
    pub fn set_pattern_rotation(&mut self, pattern_rotation: PatternRotation) {
        self.pattern_rotation =
            (pattern_rotation != PatternRotation::default()).then(|| Box::new(pattern_rotation));
    }

    /// The paths flattened into straight segments.
    ///
    /// # Errors
    ///
    /// Returns an error when the tolerance is too small or a path is invalid.
    pub fn flatten(&self, allowed_error: NonNegativeF64) -> Result<Vec<FlattenedPath>> {
        self.geometry
            .iter()
            .map(|path| path.flatten(allowed_error))
            .collect()
    }

    /// Permanently replace curves with their flattened straight segments.
    ///
    /// # Errors
    ///
    /// Returns an error when flattening fails.
    pub fn flatten_in_place(&mut self, allowed_error: NonNegativeF64) -> Result<()> {
        self.geometry = self.flatten(allowed_error)?.into_iter().collect();
        Ok(())
    }

    /// Transform the geometry while preserving curves and marks.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(Coord) -> Coord,
    {
        if let Some(mut pattern) = self.pattern_rotation.as_deref().copied() {
            pattern.apply(&LocalTransform::at(pattern.coord, &transform));
            self.set_pattern_rotation(pattern);
        }
        self.geometry =
            std::mem::replace(&mut self.geometry, BezierPath::empty().into()).transform(transform);
    }

    /// Try to transform the geometry while preserving curves and marks.
    ///
    /// # Errors
    ///
    /// Returns the first error produced by `transform`. The object is unchanged
    /// when transformation fails.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(Coord) -> Result<Coord, E>,
    {
        let mut pattern_rotation = self.pattern_rotation.as_deref().copied();
        if let Some(pattern) = &mut pattern_rotation {
            pattern.apply(&LocalTransform::try_at(pattern.coord, &transform)?);
        }
        self.geometry = self.geometry.clone().try_transform(transform)?;
        if let Some(pattern) = pattern_rotation {
            self.set_pattern_rotation(pattern);
        }
        Ok(())
    }

    /// Reverse every path while keeping marks attached to their vertices.
    pub fn reverse(&mut self) {
        self.geometry.iter_mut().for_each(BezierPath::reverse);
    }
}

#[cfg(test)]
mod tests {
    use geo_types::LineString;

    use super::LineObject;
    use crate::{
        NonNegativeF64, Result,
        objects::{BezierPath, BezierSegment, FlattenedPath, VertexMarks},
    };

    #[test]
    fn fitted_line_string_can_construct_line_object() -> Result<()> {
        let path = BezierPath::fit_line_string(
            LineString::from(vec![
                (0.0, 0.0),
                (1.0, 1.0),
                (2.0, 0.0),
                (3.0, -1.0),
                (4.0, 0.0),
            ]),
            NonNegativeF64::clamped_from(0.1),
        )?;
        let line = LineObject::new(None, path);

        assert!(
            line.geometry
                .first()
                .geometry()
                .segments()
                .any(BezierSegment::is_bezier_curve)
        );
        assert_eq!(
            line.geometry.first().num_vertices(),
            line.geometry.first().num_segments() + 1
        );
        Ok(())
    }

    #[test]
    fn a_pattern_moved_back_to_the_default_is_the_default() {
        let path = |x: f64| LineString::from(vec![(x, 0.), (x + 1., 0.)]);
        let mut line = LineObject::new(None, path(1.));
        line.set_pattern_rotation(crate::objects::PatternRotation {
            rotation: 0.,
            coord: geo_types::Coord { x: 1., y: 0. },
        });
        line.transform(|c| geo_types::Coord {
            x: c.x - 1.,
            y: c.y,
        });
        assert_eq!(line, LineObject::new(None, path(0.)));
    }

    #[test]
    fn replacing_with_flattened_geometry_makes_straight_segments() -> Result<()> {
        let flattened = FlattenedPath::new(
            vec![(0., 0.), (1., 0.), (2., 0.)].into(),
            vec![VertexMarks::BOTH, VertexMarks::NONE, VertexMarks::BOTH],
        )?;
        let mut line = LineObject::new(None, flattened.clone());
        assert!(
            line.geometry
                .first()
                .geometry()
                .segments()
                .all(|segment| matches!(segment, BezierSegment::Line(_)))
        );

        line.geometry = flattened.into();
        assert_eq!(
            line.geometry.first().vertex_marks(),
            [VertexMarks::BOTH, VertexMarks::NONE, VertexMarks::BOTH]
        );
        assert_eq!(
            line.geometry.first().num_vertices(),
            line.geometry.first().num_segments() + 1
        );
        Ok(())
    }
}
