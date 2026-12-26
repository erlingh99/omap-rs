//! Paths: the file's coordinate lists, as Bézier paths of the map model.
//!
//! A curve is stored as its start point, two control points flagged as such,
//! then its end point. The first point of a hole carries the hole flag, which
//! starts a new ring.

use crate::objects::{BezierPath, BezierPolygon, PathBuilder};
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

#[cfg(test)]
mod tests {
    use super::read_polygon;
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
