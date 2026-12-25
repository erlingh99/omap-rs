//! What Mapper has no place for.
//!
//! The rest of the writer approximates these or leaves them out without a word.
//! They are reported here, in one place for the whole map.

use crate::Omap;
use crate::warning::{Warning, Warnings};
use crate::xml::objects::geometry_is_empty;

/// What writing `map` loses.
pub(in crate::xml) fn of(map: &Omap) -> Vec<Warning> {
    let mut warnings = Warnings::default();
    for object in map.iter_all_objects() {
        if geometry_is_empty(object) {
            warnings.map("lines, areas and texts without any geometry were left out");
        }
    }
    warnings.into_vec()
}
