//! What Mapper has no place for.
//!
//! The rest of the writer approximates these or leaves them out without a word.
//! They are reported here, in one place for the whole map.

use crate::objects::{BezierPath, HorizontalAlign, MapObject, TextGeometry};
use crate::symbols::{
    AreaOrLineSymbol, AreaSymbol, Element, FramingMode, JoinStyle, LineSymbol, OuterDashes,
    PatternKind, PointSymbol, Symbol, TextSymbol,
};
use crate::warning::{Warning, Warnings};
use crate::xml::objects::geometry_is_empty;
use crate::{NonNegativeF64, Omap};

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
        if object.extras().layer.is_some() {
            warnings.map("the layers that objects were imported from were left out");
        }
        if object.extras().is_hidden {
            warnings.map("Mapper cannot hide a single object; those hidden were written visible");
        }
        if let MapObject::Text(text) = object
            && matches!(text.geometry, TextGeometry::Path(_))
        {
            warnings.map("Mapper cannot draw text along a path; it was written straight");
        } else if let MapObject::Text(text) = object
            && text.h_align == HorizontalAlign::Justified
        {
            warnings.map("Mapper cannot justify text; it was aligned to the left");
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
                AreaOrLineSymbol::Area(area) => area_issues(area),
            })
            .collect(),
        Symbol::Text(text) => text_issues(text),
        Symbol::Area(area) => area_issues(area),
        Symbol::Rectangle(rectangle) => {
            let mut issues = vec!["a rectangle symbol became a line symbol"];
            if rectangle.grid.is_some() {
                issues.push("the grid of the rectangles was left out");
            }
            issues
        }
        Symbol::Point(point) => point_issues(point),
    }
}

/// What Mapper lacks of the symbols in `point`.
fn point_issues(point: &PointSymbol) -> Vec<&'static str> {
    let element_issues = |element: &Element| match element {
        Element::Point { symbol, .. } => point_issues(symbol),
        Element::Line { symbol, .. } => line_issues(symbol),
        Element::Area { symbol, .. } => area_issues(symbol),
    };
    point.elements.iter().flat_map(element_issues).collect()
}

fn area_issues(area: &AreaSymbol) -> Vec<&'static str> {
    let mut issues = Vec::new();
    for pattern in &area.patterns {
        if let PatternKind::Points {
            irregularity,
            point,
            ..
        } = &pattern.kind
        {
            if !irregularity.is_regular() {
                issues.push("an irregular pattern was made regular");
            }
            issues.extend(point_issues(point));
        }
    }
    issues
}

fn text_issues(text: &TextSymbol) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if text.follows_path {
        issues.push("text along a path has no symbols of its own; it became one for ordinary text");
    }
    if text.weight != TextSymbol::NORMAL && text.weight != TextSymbol::BOLD {
        issues.push("the font can only be normal or bold; its weight was rounded");
    }
    if text.word_spacing != NonNegativeF64::one() {
        issues.push("the word spacing was left out");
    }
    if text.first_line_indent.get() != 0. || text.other_lines_indent.get() != 0. {
        issues.push("the indents were left out");
    }
    match &text.framing {
        Some(framing) if framing.mode == FramingMode::Rectangle => {
            issues.push("the rectangle that frames the text was left out");
        }
        Some(framing)
            if framing.mode == FramingMode::Line && framing.line_join != JoinStyle::Miter =>
        {
            issues.push("the corners of the framing line can only be mitered");
        }
        _ => (),
    }
    if text.framing_symbol.is_some() {
        issues.push("the point symbol that frames the text was left out");
    }
    issues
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
    if line.shrinking.is_some() {
        issues.push("symbols that get smaller along the line were made as large everywhere");
    }
    if line
        .switched_off
        .as_ref()
        .is_some_and(|off| !off.is_empty())
    {
        issues.push("point symbols that are switched off were left out");
    }
    let along = [
        &line.start_symbol,
        &line.mid_symbol,
        &line.end_symbol,
        &line.dash_symbol,
    ];
    issues.extend(
        along
            .into_iter()
            .flatten()
            .flat_map(|symbol| point_issues(symbol)),
    );
    issues
}

/// The paths of a line or an area.
fn paths(object: &MapObject) -> Vec<&BezierPath> {
    match object {
        MapObject::Line(line) => line.geometry.iter().collect(),
        MapObject::Area(area) => area.geometry.rings().collect(),
        MapObject::Point(_) | MapObject::Text(_) | MapObject::Rectangle(_) => Vec::new(),
    }
}
