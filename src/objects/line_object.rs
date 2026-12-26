use geo_types::Coord;

use super::{BezierPath, ObjectExtras};
use crate::{NonNegativeF64, Result, Transformable, symbols::LinePathSymbolId};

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

    /// The paths with their curves replaced by straight segments, at most
    /// `allowed_error` from them. Marks are kept.
    ///
    /// # Errors
    ///
    /// Returns an error when the tolerance is too small or a path is invalid.
    pub fn flatten(&self, allowed_error: NonNegativeF64) -> Result<Self> {
        self.iter()
            .map(|path| path.flatten(allowed_error))
            .collect()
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
    fn try_transform<E>(&mut self, transform: impl Fn(Coord) -> Result<Coord, E>) -> Result<(), E> {
        self.iter_mut()
            .try_for_each(|path| path.try_transform(&transform))
    }
}

/// A line object whose geometry retains straight and cubic segments.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LineObject {
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "ObjectExtras::is_empty")
    )]
    /// The tags of the object, and what else few objects have.
    pub extras: ObjectExtras,
    /// The line or combined-line symbol used to render this object.
    pub symbol: Option<LinePathSymbolId>,
    /// Where the object is, in mm of paper.
    pub geometry: BezierPaths,
}

impl LineObject {
    /// Create a line object from a Bézier path, flattened path, or line string.
    /// To give it several paths, collect them into [`BezierPaths`].
    pub fn new(symbol: Option<LinePathSymbolId>, geometry: impl Into<BezierPaths>) -> Self {
        Self {
            extras: ObjectExtras::default(),
            symbol,
            geometry: geometry.into(),
        }
    }

    /// Reverse every path while keeping marks attached to their vertices.
    pub fn reverse(&mut self) {
        self.geometry.iter_mut().for_each(BezierPath::reverse);
    }
}

impl Transformable for LineObject {
    fn try_transform<E>(&mut self, transform: impl Fn(Coord) -> Result<Coord, E>) -> Result<(), E> {
        self.geometry.try_transform(transform)
    }
}
