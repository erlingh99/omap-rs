//! What Mapper has no place for.
//!
//! The rest of the writer approximates these or leaves them out without a word.
//! They are reported here, in one place for the whole map.

use crate::Omap;
use crate::objects::{BezierPath, MapObject};
use crate::symbols::{AreaOrLineSymbol, LineSymbol, OuterDashes, Symbol};
use crate::warning::{Warning, Warnings};
use crate::xml::objects::geometry_is_empty;

/// What writing `map` loses.
pub(in crate::xml) fn of(map: &Omap) -> Vec<Warning> {
    let mut warnings = Warnings::default();
    for symbol in map.symbol_set.values() {
        for issue in symbol_issues(symbol) {
            warnings.symbol(symbol.code(), issue);
        }
    }
    for object in map.iter_all_objects() {
        if geometry_is_empty(object) {
            warnings.map("lines, areas and texts without any geometry were left out");
        }
        if object.is_hidden() {
            warnings.map("Mapper cannot hide a single object; those hidden were written visible");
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

/// What Mapper lacks of `symbol`.
fn symbol_issues(symbol: &Symbol) -> Vec<&'static str> {
    match symbol {
        Symbol::Line(line) => line_issues(line),
        Symbol::CombinedLine(combined) => combined
            .private_components()
            .flat_map(line_issues)
            .collect(),
        Symbol::CombinedArea(combined) => combined
            .private_components()
            .flat_map(|part| match part {
                AreaOrLineSymbol::Line(line) => line_issues(line),
                AreaOrLineSymbol::Area(_) => Vec::new(),
            })
            .collect(),
        Symbol::Point(_) | Symbol::Area(_) | Symbol::Text(_) => Vec::new(),
    }
}

fn line_issues(line: &LineSymbol) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if line.second_mid_symbol.is_some() {
        issues.push("the second mid symbol was left out");
    }
    if line.is_dashed && matches!(line.dash_style.outer_dashes, OuterDashes::Custom { .. }) {
        issues
            .push("the first and last dashes can only be full or half ones; their length changed");
    }
    if line
        .switched_off
        .as_ref()
        .is_some_and(|off| !off.is_empty())
    {
        issues.push("point symbols that are switched off were left out");
    }
    issues
}

/// The paths of a line or an area.
fn paths(object: &MapObject) -> Vec<&BezierPath> {
    match object {
        MapObject::Line(line) => line.geometry.iter().collect(),
        MapObject::Area(area) => area.geometry.rings().collect(),
        MapObject::Point(_) | MapObject::Text(_) => Vec::new(),
    }
}
