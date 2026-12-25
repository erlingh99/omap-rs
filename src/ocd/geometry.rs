//! Paths: the file's coordinate lists, as Bézier paths of the map model.
//!
//! A curve is stored as its start point, two control points flagged as such,
//! then its end point. The first point of a hole carries the hole flag, which
//! starts a new ring.

use linestring2bezier::BezierSegment;

use crate::objects::{BezierPath, BezierPolygon, PathBuilder, VertexMarks};
use crate::ocd::Result;
use crate::ocd::units::FileCoord;

/// The rings `coords` describe, each as a Bézier path; empty rings are left
/// out.
pub fn read_rings(coords: &[FileCoord]) -> Vec<BezierPath> {
    let mut rings = Vec::new();
    let mut ring = PathBuilder::default();
    let mut rest = coords;
    while let [coord, after @ ..] = rest {
        if coord.is_hole_start() {
            rings.extend(std::mem::take(&mut ring).finish());
        }
        rest = if coord.is_first_control_point()
            && let [second, end, after @ ..] = after
        {
            ring.curve_to((coord.coord(), second.coord()), end.coord(), end.marks());
            after
        } else {
            ring.line_to(coord.coord(), coord.marks());
            after
        };
    }
    rings.extend(ring.finish());
    for ring in &mut rings {
        if ring.geometry().is_closed() {
            ring.close();
        }
    }
    rings
}

/// The area `coords` describe: the first ring is its outline, any later ones
/// its holes. Every ring is closed.
pub fn read_polygon(coords: &[FileCoord]) -> Option<BezierPolygon> {
    let mut rings = read_rings(coords).into_iter();
    let exterior = rings.next()?;
    BezierPolygon::new(exterior, rings.collect()).ok()
}

/// The coordinates of `rings`, each after the first starting a hole. A
/// vertex that is both a corner and a dash point can only be one of them in
/// OCAD, and gets the flag `both`.
pub fn write_rings<'a>(
    rings: impl IntoIterator<Item = &'a BezierPath>,
    both: i32,
) -> Result<Vec<FileCoord>> {
    let flag = |marks: VertexMarks| match marks {
        VertexMarks::NONE => 0,
        VertexMarks::CORNER => FileCoord::CORNER_POINT,
        VertexMarks::DASH_POINT => FileCoord::DASH_POINT,
        VertexMarks::BOTH => both,
    };
    let mut coords = Vec::new();
    for (ring_index, ring) in rings.into_iter().enumerate() {
        let marks = ring.vertex_marks();
        let mut segments = ring.geometry().segments();
        let Some(first) = segments.next() else {
            continue;
        };
        let mut start = FileCoord::from_coord(first.start())?;
        if ring_index > 0 {
            start.y |= FileCoord::HOLE_START;
        }
        start.y |= flag(marks.first().copied().unwrap_or_default());
        coords.push(start);
        for (index, segment) in std::iter::once(first).chain(segments).enumerate() {
            if let BezierSegment::Bezier(curve) = segment {
                let mut first = FileCoord::from_coord(curve.handle1)?;
                first.x |= FileCoord::FIRST_CONTROL_POINT;
                let mut second = FileCoord::from_coord(curve.handle2)?;
                second.x |= FileCoord::SECOND_CONTROL_POINT;
                coords.extend([first, second]);
            }
            let mut end = FileCoord::from_coord(segment.end())?;
            end.y |= flag(marks.get(index + 1).copied().unwrap_or_default());
            coords.push(end);
        }
    }
    Ok(coords)
}

#[cfg(test)]
mod tests {
    use super::{read_polygon, read_rings};
    use crate::objects::VertexMarks;
    use crate::ocd::units::FileCoord;

    fn point(x: i32, y: i32) -> FileCoord {
        FileCoord {
            x: x << 8,
            y: y << 8,
        }
    }

    fn flagged(mut coord: FileCoord, x_flags: i32, y_flags: i32) -> FileCoord {
        coord.x |= x_flags;
        coord.y |= y_flags;
        coord
    }

    #[test]
    fn control_points_make_a_curve_and_flags_mark_vertices() {
        let coords = [
            point(0, 0),
            flagged(point(100, 0), FileCoord::FIRST_CONTROL_POINT, 0),
            flagged(point(200, 100), FileCoord::SECOND_CONTROL_POINT, 0),
            flagged(point(200, 200), 0, FileCoord::DASH_POINT),
            flagged(point(0, 200), 0, FileCoord::CORNER_POINT),
        ];
        let rings = read_rings(&coords);
        assert_eq!(rings.len(), 1);
        let path = &rings[0];
        assert_eq!(path.num_segments(), 2);
        assert!(
            path.geometry()
                .segments()
                .next()
                .is_some_and(|s| s.is_bezier_curve())
        );
        assert_eq!(
            path.vertex_marks(),
            [
                VertexMarks::NONE,
                VertexMarks::DASH_POINT,
                VertexMarks::CORNER
            ]
        );
    }

    #[test]
    fn a_hole_flag_starts_the_next_ring_and_rings_close() -> crate::Result<()> {
        let coords = [
            point(0, 0),
            point(1000, 0),
            point(1000, 1000),
            point(0, 1000),
            flagged(point(200, 200), 0, FileCoord::HOLE_START),
            point(400, 200),
            point(400, 400),
        ];
        let polygon = read_polygon(&coords).ok_or(crate::Error::ObjectError)?;
        assert_eq!(polygon.interiors().len(), 1);
        assert!(polygon.exterior().is_closed());
        assert!(polygon.interiors()[0].is_closed());
        Ok(())
    }
}
