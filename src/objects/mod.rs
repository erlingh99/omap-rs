/// The accessors of an object's `extras` field.
macro_rules! extras_accessors {
    () => {
        /// The tags associated with the object.
        pub fn tags(&self) -> &$crate::objects::Tags {
            &self.extras.get().tags
        }

        /// Mutably access the tags, allocating the map on first use.
        pub fn tags_mut(&mut self) -> &mut $crate::objects::Tags {
            &mut self.extras.get_mut().tags
        }

        /// Whether this object is hidden, whatever its symbol. An object is
        /// also not drawn if its symbol is hidden, which this does not tell.
        pub fn is_hidden(&self) -> bool {
            self.extras.get().is_hidden
        }

        /// Hides this object, or shows it again.
        pub fn set_hidden(&mut self, is_hidden: bool) {
            self.extras.set_hidden(is_hidden);
        }

        /// The name of the layer the object was on in the file it was imported
        /// from, such as a DXF file. OCAD keeps it.
        pub fn layer(&self) -> Option<&str> {
            self.extras.get().layer.as_deref()
        }

        /// Sets the layer the object was imported from.
        pub fn set_layer(&mut self, layer: Option<String>) {
            self.extras.set_layer(layer);
        }
    };
}
mod area_object;
mod line_object;
mod point_object;
mod rectangle_object;
mod text_object;

mod map_object;

use crate::Transformable;
use geo_types::{Coord, LineString};
use indexmap::IndexMap;
pub use linestring2bezier::{BezierSegment, BezierString};

pub use area_object::{AreaObject, BezierPolygon, FlattenedPolygon, PatternRotation};
pub use line_object::{BezierPaths, LineObject};
pub use point_object::PointObject;
pub use rectangle_object::RectangleObject;
pub use text_object::{HorizontalAlign, TextGeometry, TextObject, VerticalAlign, WrapBox};

pub use map_object::MapObject;

use super::{Error, Result};

/// The tags of an object, in the order they were added.
pub type Tags = IndexMap<String, String>;

/// How a line symbol treats a vertex of a path.
///
/// Mapper has one kind of dash point, which does both: it takes the line's dash
/// symbol, and the dashes are fitted to it. OCAD has a kind for each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct VertexMarks {
    /// The dash symbol of the line, which OCAD calls its corner symbol, is
    /// drawn here.
    pub is_corner: bool,
    /// The dashes of the line are fitted to this vertex.
    pub is_dash_point: bool,
}

impl VertexMarks {
    /// A vertex like any other.
    pub const NONE: Self = Self {
        is_corner: false,
        is_dash_point: false,
    };
    /// Only the corner mark.
    pub const CORNER: Self = Self {
        is_corner: true,
        is_dash_point: false,
    };
    /// Only the dash point mark.
    pub const DASH_POINT: Self = Self {
        is_corner: false,
        is_dash_point: true,
    };
    /// Both marks, as a dash point in Mapper.
    pub const BOTH: Self = Self {
        is_corner: true,
        is_dash_point: true,
    };

    /// Whether the vertex has either mark.
    pub const fn is_marked(self) -> bool {
        self.is_corner || self.is_dash_point
    }

    /// Whether the vertex has one mark and not the other.
    pub const fn is_single(self) -> bool {
        self.is_corner != self.is_dash_point
    }

    /// The marks either has.
    pub(crate) const fn or(self, other: Self) -> Self {
        Self {
            is_corner: self.is_corner || other.is_corner,
            is_dash_point: self.is_dash_point || other.is_dash_point,
        }
    }
}

/// A mixed straight/cubic Bézier path with [`VertexMarks`] on its vertices.
///
/// A nonempty path has marks for the start of every segment, followed by those
/// of the final segment's end. Consequently, a nonempty path with `n` segments
/// always has `n + 1` marks. An empty path has no vertices and no marks. For a closed path, the first and final entries describe the same
/// seam vertex and have the same value.
///
/// A closed path has its ends in the same place, but a path with its ends in
/// the same place is not always closed: a line can end where it started. See
/// [`Self::is_closed`].
///
/// The path is the geometry stored by line and area objects.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BezierPath {
    /// The straight and cubic segments forming the path.
    pub(crate) geometry: BezierString,
    /// The marks of each path vertex. Boxed to leave room
    /// for `is_closed`, as a map has a path or more per object.
    pub(crate) vertex_marks: Box<[VertexMarks]>,
    pub(crate) is_closed: bool,
    /// Flags of the last point that say nothing if no path follows. Kept to
    /// write a file as it was read.
    #[cfg_attr(feature = "serde", serde(default = "default_end_marks"))]
    #[cfg_attr(
        not(any(feature = "serde", feature = "xml")),
        expect(dead_code, reason = "only a file has it")
    )]
    pub(crate) end_marks: u8,
}

/// [`BezierPath::end_marks`] of a path that is not from a file: the flag Mapper
/// marks the end of a path with.
fn default_end_marks() -> u8 {
    16
}

/// Two paths are equal if their coordinates and dash points are, and both or
/// neither are closed.
impl PartialEq for BezierPath {
    fn eq(&self, other: &Self) -> bool {
        self.is_closed == other.is_closed
            && self.vertex_marks == other.vertex_marks
            && self.num_segments() == other.num_segments()
            && self.geometry.segments().zip(other.geometry.segments()).all(
                |segments| match segments {
                    (BezierSegment::Line(a), BezierSegment::Line(b)) => a == b,
                    (BezierSegment::Bezier(a), BezierSegment::Bezier(b)) => {
                        (a.start, a.handle1, a.handle2, a.end)
                            == (b.start, b.handle1, b.handle2, b.end)
                    }
                    _ => false,
                },
            )
    }
}

impl BezierPath {
    /// Build a path from its geometry and the marks of its vertices. It is closed
    /// if its ends are in the same place, see [`Self::open`].
    ///
    /// Empty geometry must have no marks. Otherwise there must be marks for
    /// every segment start plus those of the final segment end, adjacent
    /// segments must be connected, and the two copies of a closed path's seam
    /// marks must agree.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidBezierPath`] when an invariant is not upheld.
    pub fn new(geometry: BezierString, vertex_marks: Vec<VertexMarks>) -> Result<Self> {
        let path = Self {
            is_closed: ends_meet(&geometry),
            geometry,
            vertex_marks: vertex_marks.into(),
            end_marks: default_end_marks(),
        };
        path.validate()?;
        Ok(path)
    }

    /// Build a path from what [`Self::into_parts`] returned. Unlike with
    /// [`Self::new`], a path whose ends are in the same place can be open.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidBezierPath`] when an invariant is not upheld, such
    /// as when a path is closed but its ends are apart.
    pub fn from_parts(
        geometry: BezierString,
        vertex_marks: Vec<VertexMarks>,
        is_closed: bool,
    ) -> Result<Self> {
        let path = Self {
            is_closed,
            geometry,
            vertex_marks: vertex_marks.into(),
            end_marks: default_end_marks(),
        };
        path.validate()?;
        Ok(path)
    }

    /// Construct an empty path.
    pub fn empty() -> Self {
        Self {
            geometry: BezierString::empty(),
            vertex_marks: Box::default(),
            is_closed: false,
            end_marks: default_end_marks(),
        }
    }

    /// Fit a smooth Bézier path to a line string within `allowed_error`.
    ///
    /// No vertex of the fitted path is marked. Use [`Self::set_vertex_marks`] to
    /// mark fitted segment boundaries.
    ///
    /// Unlike [`From<LineString>`], which preserves every input segment as a
    /// straight line, this method may replace several input segments with one
    /// cubic Bézier segment.
    ///
    /// # Errors
    ///
    /// Returns an error when the line string contains fewer than two
    /// coordinates or `allowed_error` is too small for fitting.
    pub fn fit_line_string(
        line_string: LineString,
        allowed_error: crate::NonNegativeF64,
    ) -> Result<Self> {
        let geometry = BezierString::from_line_string(line_string, allowed_error.get())?;
        let vertex_marks = vec![VertexMarks::NONE; geometry.num_segments() + 1];
        Self::new(geometry, vertex_marks)
    }

    /// Get the mixed straight/cubic geometry.
    pub fn geometry(&self) -> &BezierString {
        &self.geometry
    }

    /// The marks of every segment start, then those of the final segment's end.
    pub fn vertex_marks(&self) -> &[VertexMarks] {
        &self.vertex_marks
    }

    /// Return the number of segments in the path.
    pub fn num_segments(&self) -> usize {
        self.geometry.num_segments()
    }

    /// Return the number of path vertices.
    ///
    /// This is zero for an empty path and [`Self::num_segments`] plus one for
    /// every nonempty path.
    pub fn num_vertices(&self) -> usize {
        self.vertex_marks.len()
    }

    /// Set the marks of a path vertex.
    ///
    /// When the path is closed, changing either copy of the seam vertex also
    /// changes the other copy. Returns `false` for an out-of-range index.
    pub fn set_vertex_marks(&mut self, index: usize, marks: VertexMarks) -> bool {
        let Some(vertex) = self.vertex_marks.get_mut(index) else {
            return false;
        };
        *vertex = marks;

        if self.is_closed && self.vertex_marks.len() > 1 {
            let last = self.vertex_marks.len() - 1;
            if index == 0 {
                self.vertex_marks[last] = marks;
            } else if index == last {
                self.vertex_marks[0] = marks;
            }
        }
        true
    }

    /// Mutably iterate over the straight and cubic segments.
    ///
    /// This permits editing endpoints and handles but not changing the segment
    /// count. Use [`Self::into_parts`] and [`Self::from_parts`] for structural
    /// edits. The ends of adjacent segments, and of a closed path, must stay
    /// together: an invalid path cannot be flattened or written.
    pub fn segments_mut(&mut self) -> std::slice::IterMut<'_, BezierSegment> {
        self.geometry.segments_mut()
    }

    /// Return whether the path has no segments.
    pub fn is_empty(&self) -> bool {
        self.geometry.is_empty()
    }

    /// Whether the path is closed, so that it has no ends. An empty path is
    /// not.
    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// Close a nonempty path, with a straight segment if its ends are not in
    /// the same place.
    pub fn close(&mut self) {
        if self.is_empty() || self.is_closed {
            return;
        }
        let mut marks = std::mem::take(&mut self.vertex_marks).into_vec();
        if ends_meet(&self.geometry) {
            join_seam(&mut marks);
        } else {
            self.geometry.close();
            marks.push(marks.first().copied().unwrap_or_default());
        }
        self.vertex_marks = marks.into();
        self.is_closed = true;
    }

    /// Open a closed path. Its ends stay in the same place.
    pub fn open(&mut self) {
        self.is_closed = false;
    }

    /// Reverse the path while keeping marks attached to their vertices.
    pub fn reverse(&mut self) {
        self.geometry.0 = self
            .geometry
            .segments()
            .rev()
            .map(|segment| match segment {
                BezierSegment::Bezier(curve) => {
                    BezierSegment::new(curve.end, Some((curve.handle2, curve.handle1)), curve.start)
                }
                BezierSegment::Line(line) => BezierSegment::new(line.end, None, line.start),
            })
            .collect();
        self.vertex_marks.reverse();
    }

    /// Flatten the path while retaining the marks of its vertices.
    ///
    /// Approximation vertices inserted inside a Bézier segment are not marked.
    ///
    /// # Errors
    ///
    /// Returns an error when the tolerance is too small or the path has become
    /// invalid after mutable segment access.
    pub fn flatten(&self, allowed_error: crate::NonNegativeF64) -> Result<FlattenedPath> {
        self.validate()?;
        let (geometry, segment_end_indices) = self
            .geometry
            .to_line_string_with_segment_ends(allowed_error.get())?;
        let mut vertex_marks = vec![VertexMarks::NONE; geometry.0.len()];

        if let Some(first) = vertex_marks.first_mut() {
            *first = self.vertex_marks.first().copied().unwrap_or_default();
        }
        for (index, marks) in segment_end_indices
            .into_iter()
            .zip(self.vertex_marks.iter().copied().skip(1))
        {
            vertex_marks[index] = marks;
        }

        let path = FlattenedPath {
            geometry,
            vertex_marks,
            is_closed: self.is_closed,
        };
        path.validate()?;
        Ok(path)
    }

    /// Consume the path and return its geometry, the marks of its vertices and
    /// whether it is closed. See [`Self::from_parts`].
    pub fn into_parts(self) -> (BezierString, Vec<VertexMarks>, bool) {
        (self.geometry, self.vertex_marks.into_vec(), self.is_closed)
    }

    /// Iterate over segments paired with the marks of their start vertices.
    ///
    /// Those of the final segment end are the last item returned by
    /// [`Self::vertex_marks`].
    pub fn segments(&self) -> impl ExactSizeIterator<Item = (&BezierSegment, VertexMarks)> {
        self.geometry
            .segments()
            .zip(self.vertex_marks.iter().copied())
    }

    /// Validate segment continuity and the number of marks.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidBezierPath`] when an invariant is not upheld.
    pub fn validate(&self) -> Result<()> {
        if self.geometry.is_empty() {
            return if self.vertex_marks.is_empty() {
                Ok(())
            } else {
                Err(Error::InvalidBezierPath)
            };
        }

        if self.num_vertices() != self.num_segments() + 1 {
            return Err(Error::InvalidBezierPath);
        }

        let mut segments = self.geometry.segments();
        let Some(first) = segments.next() else {
            return Err(Error::InvalidBezierPath);
        };
        let mut previous_end = first.end();
        for segment in segments {
            if segment.start() != previous_end {
                return Err(Error::InvalidBezierPath);
            }
            previous_end = segment.end();
        }

        if self.is_closed
            && (!ends_meet(&self.geometry) || self.vertex_marks.first() != self.vertex_marks.last())
        {
            return Err(Error::InvalidBezierPath);
        }
        Ok(())
    }
}

/// Every endpoint and Bézier handle is transformed; topology and the marks
/// of the vertices are kept.
impl Transformable for BezierPath {
    fn try_transform<E>(
        mut self,
        transform: impl Fn(Coord) -> Result<Coord, E>,
    ) -> Result<Self, E> {
        self.geometry = self.geometry.try_transform(transform)?;
        Ok(self)
    }
}

/// The path is closed if the ends of the line string are in the same place.
impl From<LineString> for BezierPath {
    fn from(geometry: LineString) -> Self {
        let vertex_marks = vec![VertexMarks::NONE; geometry.0.len()];
        FlattenedPath {
            is_closed: geometry.0.len() > 1 && geometry.is_closed(),
            geometry,
            vertex_marks,
        }
        .into()
    }
}

/// An owned flattened path with [`VertexMarks`] for every coordinate.
///
/// Coordinates are implicit straight-segment starts except for the last,
/// which is the final segment end. Thus a flattened path with `n` segments
/// has `n + 1` of them. A path without coordinates has none.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlattenedPath {
    geometry: LineString,
    vertex_marks: Vec<VertexMarks>,
    is_closed: bool,
}

impl FlattenedPath {
    /// Construct flattened geometry and validate its metadata. It is closed if
    /// its ends are in the same place.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidFlattenedPath`] unless there are marks for every
    /// coordinate and those of a closed path's seam agree.
    pub fn new(geometry: LineString, vertex_marks: Vec<VertexMarks>) -> Result<Self> {
        let path = Self {
            is_closed: geometry.0.len() > 1 && geometry.is_closed(),
            geometry,
            vertex_marks,
        };
        path.validate()?;
        Ok(path)
    }

    /// Construct flattened geometry from what [`Self::into_parts`] returned.
    /// Unlike with [`Self::new`], a path whose ends are in the same place can be
    /// open.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidFlattenedPath`] when an invariant is not upheld.
    pub fn from_parts(
        geometry: LineString,
        vertex_marks: Vec<VertexMarks>,
        is_closed: bool,
    ) -> Result<Self> {
        let path = Self {
            geometry,
            vertex_marks,
            is_closed,
        };
        path.validate()?;
        Ok(path)
    }

    /// Whether the path is closed, as for [`BezierPath::is_closed`].
    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// Get the flattened coordinates.
    pub fn geometry(&self) -> &LineString {
        &self.geometry
    }

    /// The marks of every coordinate.
    pub fn vertex_marks(&self) -> &[VertexMarks] {
        &self.vertex_marks
    }

    /// Return the number of implicit straight segments.
    pub fn num_segments(&self) -> usize {
        self.geometry.0.len().saturating_sub(1)
    }

    /// Return the number of flattened vertices.
    pub fn num_vertices(&self) -> usize {
        self.vertex_marks.len()
    }

    /// Consume the path and return its coordinates, their marks and whether
    /// it is closed. See [`Self::from_parts`].
    pub fn into_parts(self) -> (LineString, Vec<VertexMarks>, bool) {
        (self.geometry, self.vertex_marks, self.is_closed)
    }

    /// Validate the number of coordinates and marks.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidFlattenedPath`] when an invariant is not upheld.
    pub fn validate(&self) -> Result<()> {
        if self.geometry.0.len() != self.num_vertices()
            || (self.is_closed
                && (!self.geometry.is_closed()
                    || self.vertex_marks.first() != self.vertex_marks.last()))
        {
            return Err(Error::InvalidFlattenedPath);
        }
        Ok(())
    }
}

impl From<FlattenedPath> for BezierPath {
    fn from(path: FlattenedPath) -> Self {
        let FlattenedPath {
            geometry,
            vertex_marks,
            is_closed,
        } = path;
        if geometry.0.len() < 2 {
            return Self::empty();
        }
        let segments = geometry
            .0
            .windows(2)
            .map(|pair| BezierSegment::new(pair[0], None, pair[1]))
            .collect();
        let path = Self {
            geometry: BezierString::new(segments),
            vertex_marks: vertex_marks.into(),
            is_closed,
            end_marks: default_end_marks(),
        };
        debug_assert_eq!(
            path.num_vertices(),
            path.num_segments() + 1,
            "flattened coordinates must have marks for every segment start and the final end"
        );
        path
    }
}

/// A path being read from a file, vertex by vertex.
#[cfg(feature = "ocd")]
#[derive(Default)]
pub(crate) struct PathBuilder {
    last: Option<Coord>,
    segments: Vec<BezierSegment>,
    marks: Vec<VertexMarks>,
}

#[cfg(feature = "ocd")]
impl PathBuilder {
    /// Goes straight to `end`, or starts there.
    pub(crate) fn line_to(&mut self, end: Coord, marks: VertexMarks) {
        self.segment_to(None, end, marks);
    }

    /// Curves to `end`. If nothing is before it, only its end is kept.
    pub(crate) fn curve_to(&mut self, handles: (Coord, Coord), end: Coord, marks: VertexMarks) {
        self.segment_to(Some(handles), end, marks);
    }

    fn segment_to(&mut self, handles: Option<(Coord, Coord)>, end: Coord, marks: VertexMarks) {
        if let Some(start) = self.last {
            self.segments.push(BezierSegment::new(start, handles, end));
        }
        self.marks.push(marks);
        self.last = Some(end);
    }

    /// The path, open, unless it has no segments.
    pub(crate) fn finish(self) -> Option<BezierPath> {
        let path = BezierPath::from_parts(BezierString::new(self.segments), self.marks, false);
        path.ok().filter(|path| !path.is_empty())
    }
}

/// Whether a nonempty path ends where it starts.
fn ends_meet(geometry: &BezierString) -> bool {
    !geometry.is_empty() && geometry.is_closed()
}

/// Gives both ends of a closed path the marks either has.
fn join_seam(marks: &mut [VertexMarks]) {
    if let [first, .., last] = marks {
        *first = first.or(*last);
        *last = *first;
    }
}

/// What few objects have.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub(crate) struct Extras {
    pub(crate) tags: Tags,
    pub(crate) is_hidden: bool,
    pub(crate) layer: Option<String>,
}

/// The [`Extras`] of an object. Boxed, as most objects have none.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub(crate) struct ObjectExtras(Option<Box<Extras>>);

impl ObjectExtras {
    pub(crate) fn get(&self) -> &Extras {
        static NONE: std::sync::LazyLock<Extras> = std::sync::LazyLock::new(Extras::default);
        self.0.as_deref().unwrap_or(&NONE)
    }

    /// Allocates the extras on first use.
    pub(crate) fn get_mut(&mut self) -> &mut Extras {
        self.0.get_or_insert_with(Box::default)
    }

    fn set_layer(&mut self, layer: Option<String>) {
        if self.get().layer != layer {
            self.get_mut().layer = layer;
        }
    }

    fn set_hidden(&mut self, is_hidden: bool) {
        if self.get().is_hidden != is_hidden {
            self.get_mut().is_hidden = is_hidden;
        }
    }

    #[cfg_attr(
        not(feature = "serde"),
        expect(dead_code, reason = "only skips a field")
    )]
    fn is_empty(&self) -> bool {
        *self.get() == Extras::default()
    }
}

/// No extras are equal to ones with nothing in them.
impl PartialEq for ObjectExtras {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

#[cfg(test)]
mod tests {
    use geo_types::{Coord, LineString};
    use linestring2bezier::{BezierSegment, BezierString};

    use super::{BezierPath, FlattenedPath, PointObject, VertexMarks};
    use crate::{Error, NonNegativeF64, Result, Transformable as _};

    fn assert_vertex_flag_count(path: &BezierPath) {
        let expected = if path.is_empty() {
            0
        } else {
            path.num_segments() + 1
        };
        assert_eq!(path.num_vertices(), expected);
        assert_eq!(path.vertex_marks().len(), expected);
    }

    #[test]
    fn extras_that_are_removed_are_equal_to_none() {
        let object = PointObject::new(None, geo_types::Point::new(0., 0.));
        let mut changed = object.clone();
        let _old = changed.tags_mut().insert("key".to_owned(), String::new());
        assert_ne!(changed, object);
        changed.tags_mut().clear();
        assert_eq!(changed, object);

        changed.set_hidden(true);
        assert_ne!(changed, object);
        changed.set_hidden(false);
        assert_eq!(changed, object);
    }

    #[test]
    fn bezier_path_construction_enforces_invariants() -> Result<()> {
        assert!(BezierPath::new(BezierString::empty(), Vec::new())?.is_empty());
        assert!(matches!(
            BezierPath::new(BezierString::empty(), vec![VertexMarks::NONE]),
            Err(Error::InvalidBezierPath)
        ));

        let open_geometry = BezierString::new(vec![BezierSegment::new(
            Coord { x: 0.0, y: 0.0 },
            None,
            Coord { x: 1.0, y: 0.0 },
        )]);
        assert!(matches!(
            BezierPath::new(open_geometry.clone(), vec![VertexMarks::NONE]),
            Err(Error::InvalidBezierPath)
        ));
        assert!(matches!(
            BezierPath::new(
                open_geometry.clone(),
                vec![VertexMarks::NONE, VertexMarks::NONE, VertexMarks::NONE]
            ),
            Err(Error::InvalidBezierPath)
        ));
        assert!(BezierPath::new(open_geometry, vec![VertexMarks::NONE, VertexMarks::BOTH]).is_ok());

        let closed_geometry = BezierString::new(vec![
            BezierSegment::new(Coord { x: 0.0, y: 0.0 }, None, Coord { x: 1.0, y: 0.0 }),
            BezierSegment::new(Coord { x: 1.0, y: 0.0 }, None, Coord { x: 0.0, y: 0.0 }),
        ]);
        assert!(matches!(
            BezierPath::new(
                closed_geometry.clone(),
                vec![VertexMarks::NONE, VertexMarks::NONE, VertexMarks::BOTH]
            ),
            Err(Error::InvalidBezierPath)
        ));
        assert!(
            BezierPath::new(
                closed_geometry,
                vec![VertexMarks::BOTH, VertexMarks::NONE, VertexMarks::BOTH]
            )
            .is_ok()
        );

        assert!(matches!(
            FlattenedPath::new(
                LineString::from(vec![(0.0, 0.0), (1.0, 0.0)]),
                vec![VertexMarks::NONE]
            ),
            Err(Error::InvalidFlattenedPath)
        ));
        assert!(matches!(
            FlattenedPath::new(
                LineString::from(vec![(0.0, 0.0), (1.0, 0.0)]),
                vec![VertexMarks::NONE, VertexMarks::NONE, VertexMarks::NONE]
            ),
            Err(Error::InvalidFlattenedPath)
        ));
        Ok(())
    }

    /// Also one that is open though it ends where it started.
    #[test]
    fn a_path_taken_apart_can_be_put_together_again() -> Result<()> {
        let ring = LineString::from(vec![(0., 0.), (1., 0.), (0., 0.)]);
        let closed = BezierPath::from(ring);
        let mut open = closed.clone();
        open.open();
        assert!(open.set_vertex_marks(0, VertexMarks::BOTH));

        for path in [closed, open] {
            let flat = path.flatten(NonNegativeF64::one())?;
            let (geometry, flags, is_closed) = flat.clone().into_parts();
            assert_eq!(FlattenedPath::from_parts(geometry, flags, is_closed)?, flat);

            let (geometry, flags, is_closed) = path.clone().into_parts();
            assert_eq!(BezierPath::from_parts(geometry, flags, is_closed)?, path);
        }
        let apart = LineString::from(vec![(0., 0.), (1., 0.)]);
        let (geometry, flags, _) = BezierPath::from(apart).into_parts();
        assert!(BezierPath::from_parts(geometry, flags, true).is_err());
        Ok(())
    }

    #[test]
    fn every_conversion_and_structural_operation_preserves_vertex_flag_count() -> Result<()> {
        let mut path = BezierPath::from(LineString::from(vec![(0.0, 0.0), (1.0, 0.0), (2.0, 1.0)]));
        assert_vertex_flag_count(&path);

        path.close();
        assert_vertex_flag_count(&path);

        path.reverse();
        assert_vertex_flag_count(&path);

        path = path.transform(|coord| Coord {
            x: coord.x + 1.0,
            y: coord.y - 1.0,
        });
        assert_vertex_flag_count(&path);

        let flattened = path.flatten(NonNegativeF64::clamped_from(0.1))?;
        assert_eq!(flattened.num_vertices(), flattened.num_segments() + 1);
        assert_eq!(flattened.vertex_marks().len(), flattened.geometry().0.len());

        let rebuilt = BezierPath::from(flattened);
        assert_vertex_flag_count(&rebuilt);
        Ok(())
    }

    #[test]
    fn try_transform_preserves_bezier_structure_and_flags() -> Result<()> {
        let geometry = BezierString::new(vec![BezierSegment::new(
            Coord { x: 0.0, y: 0.0 },
            Some((Coord { x: 0.0, y: 1.0 }, Coord { x: 1.0, y: 1.0 })),
            Coord { x: 1.0, y: 0.0 },
        )]);
        let path = BezierPath::new(geometry, vec![VertexMarks::BOTH, VertexMarks::NONE])?;

        let path = path.try_transform(|coord| {
            Ok::<_, Error>(Coord {
                x: coord.x + 2.0,
                y: coord.y - 3.0,
            })
        })?;

        assert_eq!(path.vertex_marks(), [VertexMarks::BOTH, VertexMarks::NONE]);
        assert_vertex_flag_count(&path);
        let Some(BezierSegment::Bezier(curve)) = path.geometry().segments().next() else {
            return Err(Error::InvalidBezierPath);
        };
        assert_eq!(curve.start, Coord { x: 2.0, y: -3.0 });
        assert_eq!(curve.handle1, Coord { x: 2.0, y: -2.0 });
        assert_eq!(curve.handle2, Coord { x: 3.0, y: -2.0 });
        assert_eq!(curve.end, Coord { x: 3.0, y: -3.0 });
        Ok(())
    }

    #[test]
    fn fitting_line_string_creates_curves_with_one_flag_per_vertex() -> Result<()> {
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

        assert!(
            path.geometry()
                .segments()
                .any(BezierSegment::is_bezier_curve)
        );
        assert_vertex_flag_count(&path);
        assert!(path.vertex_marks().iter().all(|marks| !marks.is_marked()));
        Ok(())
    }

    #[test]
    fn reversing_keeps_flags_on_their_vertices() -> Result<()> {
        let mut path = BezierPath::new(
            BezierString::new(vec![
                BezierSegment::new(Coord { x: 0.0, y: 0.0 }, None, Coord { x: 1.0, y: 0.0 }),
                BezierSegment::new(Coord { x: 1.0, y: 0.0 }, None, Coord { x: 2.0, y: 0.0 }),
            ]),
            vec![
                VertexMarks::CORNER,
                VertexMarks::NONE,
                VertexMarks::DASH_POINT,
            ],
        )?;
        path.reverse();
        assert_eq!(
            path.vertex_marks(),
            [
                VertexMarks::DASH_POINT,
                VertexMarks::NONE,
                VertexMarks::CORNER
            ]
        );
        assert_vertex_flag_count(&path);
        assert_eq!(
            path.geometry().segments().next().map(BezierSegment::start),
            Some(Coord { x: 2.0, y: 0.0 })
        );
        Ok(())
    }
}
