//! What Mapper has no place for.
//!
//! The rest of the writer approximates these or leaves them out without a word.
//! They are reported here, in one place for the whole map.

use crate::Omap;
use crate::objects::{BezierPath, MapObject};
use crate::warning::{Warning, Warnings};
use crate::xml::objects::geometry_is_empty;

/// What writing `map` loses.
pub(in crate::xml) fn of(map: &Omap) -> Vec<Warning> {
    let mut warnings = Warnings::default();
    for object in map.iter_all_objects() {
        if geometry_is_empty(object) {
            warnings.map("lines, areas and texts without any geometry were left out");
        }
        if paths(object)
            .iter()
            .any(|path| path.vertex_marks().iter().any(|marks| marks.is_single()))
        {
            warnings.map("Mapper does not tell corner points from dash points; each kind was written as a dash point, which is both");
        }
    }
    warnings.into_vec()
}

/// The paths of a line or an area.
fn paths(object: &MapObject) -> Vec<&BezierPath> {
    match object {
        MapObject::Line(line) => line.geometry.iter().collect(),
        MapObject::Area(area) => area.geometry.rings().collect(),
        MapObject::Point(_) | MapObject::Text(_) => Vec::new(),
    }
}
