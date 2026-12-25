//! Area symbols: a fill, hatching, a structure of point symbols, and a
//! border drawn by another symbol.
//!
//! An area with a border becomes a combined area symbol, as Mapper reads it:
//! the area as its private component, then the border line symbol as its public
//! component, which is resolved once every symbol is read.

use std::io::Cursor;

use binrw::BinRead as _;

use super::icon::Picture;
use super::point::data_size;
use super::raw::{AreaTail, BaseSymbol, Element, read_elements, symbol_type};
use super::write::{NO_MINIMUM_SIZE, SymbolBytes, Writer, units_u16};
use super::{ReadSymbol, Reader};
use crate::colors::SymbolColor;
use crate::ocd::Result;
use crate::ocd::units::{length, radians, to_tenths_of_degree};
use crate::symbols::{
    AreaOrLineSymbol, AreaSymbol, ClippingOption, CombinedAreaSymbol, Component, FillPattern,
    Irregularity, SymbolCommon,
};
use crate::{Code, NonNegativeF64};

impl Reader<'_> {
    pub(super) fn area_symbol(
        &mut self,
        common: SymbolCommon,
        base: &BaseSymbol,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<ReadSymbol> {
        let tail = AreaTail::read_le(cursor)?;
        let elements = read_elements(cursor, tail.data_size)?;
        let code = common.code;

        let mut area = AreaSymbol::new(code, common.name.clone());
        area.common = common.clone();
        area.is_rotatable = base.flags & BaseSymbol::ROTATABLE != 0;
        area.color = if tail.fill_on != 0 {
            self.color(tail.fill_color)
        } else {
            SymbolColor::NoColor
        };

        if tail.hatch_mode != AreaTail::HATCH_NONE && tail.hatch_line_width > 0 {
            let color = self.color(tail.hatch_color);
            let hatch = |angle: i16| FillPattern::LinePattern {
                angle: radians(angle),
                line_spacing: length(tail.hatch_distance),
                line_offset: NonNegativeF64::zero(),
                offset_along_line: NonNegativeF64::zero(),
                clip_options: ClippingOption::default(),
                line_color: color,
                line_width: length(tail.hatch_line_width),
                rotatable: true,
            };
            area.patterns.push(hatch(tail.hatch_angle_1));
            if tail.hatch_mode == AreaTail::HATCH_CROSS {
                area.patterns.push(hatch(tail.hatch_angle_2));
            }
        }

        if tail.structure_mode != AreaTail::STRUCTURE_NONE
            && tail.structure_width > 0
            && tail.structure_height > 0
            && !elements.is_empty()
        {
            self.structure(&mut area, &tail, &elements);
        }

        if tail.border_on == 0 {
            return Ok(ReadSymbol::new(area));
        }
        if tail.border_symbol == base.number {
            self.warnings
                .symbol(code, "the border names the area itself and was skipped");
            return Ok(ReadSymbol::new(area));
        }
        let mut combined = CombinedAreaSymbol::new(code, common.name.clone());
        combined.common = common;
        // The icon is that of the whole.
        area.common.custom_icon = None;
        combined.push_component(Component::Private(AreaOrLineSymbol::Area(area)));
        combined.push_component(Component::Public(None));
        let mut read = ReadSymbol::new(combined);
        read.refers_to = Some(tail.border_symbol);
        Ok(read)
    }

    /// Add the structure's point patterns. Shifted rows become two patterns of
    /// twice the row spacing, the second offset by half a row and half a
    /// point, as Mapper reads them.
    fn structure(&mut self, area: &mut AreaSymbol, tail: &AreaTail, elements: &[Element]) {
        let code = area.common.code;
        let clip_options = match tail.structure_draw {
            1 => ClippingOption::NoClippingIfCompletelyInside,
            2 => ClippingOption::NoClippingIfCenterInside,
            3 => ClippingOption::NoClippingIfPartiallyInside,
            _ => ClippingOption::ClipElementsAtBoundary,
        };
        let point = self.point_pattern(code, elements);
        let shifted = tail.structure_mode == AreaTail::STRUCTURE_SHIFTED;
        let rows = if shifted { 2. } else { 1. };
        let line_spacing = length(f64::from(tail.structure_height) * rows);
        // The variation is in percent.
        let irregularity = Irregularity {
            along_rows: NonNegativeF64::clamped_from(f64::from(tail.structure_variation_x) / 100.),
            // Of each of the two patterns, every other row is missing.
            across_rows: NonNegativeF64::clamped_from(
                f64::from(tail.structure_variation_y) / 100. / rows,
            ),
            minimum_distance: length(tail.structure_minimum_distance),
        };
        let pattern = |line_offset, offset_along_line| FillPattern::PointPattern {
            clip_options,
            angle: radians(tail.structure_angle),
            line_spacing,
            line_offset,
            offset_along_line,
            point_distance: length(tail.structure_width),
            point: point.clone(),
            irregularity,
            rotatable: true,
        };
        area.patterns
            .push(pattern(NonNegativeF64::zero(), NonNegativeF64::zero()));
        if shifted {
            area.patterns.push(pattern(
                length(tail.structure_height),
                length(f64::from(tail.structure_width) / 2.),
            ));
        }
    }
}

impl Writer<'_> {
    /// An area symbol, with `border` the number of its border line.
    pub(super) fn area_symbol(
        &mut self,
        number: i32,
        common: &SymbolCommon,
        area: &AreaSymbol,
        border: Option<i32>,
    ) -> Result<usize> {
        let code = common.code;
        let mut bytes = self.start(number, symbol_type::AREA, common);
        if area.is_rotatable {
            bytes.base.flags |= BaseSymbol::ROTATABLE;
        }
        if area.minimum_area.get() > 0. {
            self.warnings.map(NO_MINIMUM_SIZE);
        }
        let mut tail = AreaTail::default();
        if let Some(color) = self.color(&mut bytes, area.color) {
            tail.fill_on = 1;
            tail.fill_color = color;
        }
        if let Some(border) = border {
            tail.border_on = 1;
            tail.border_symbol = border;
        }
        let mut hatches = Vec::new();
        let mut structures = Vec::new();
        for pattern in &area.patterns {
            match pattern {
                FillPattern::LinePattern { .. } => hatches.push(pattern),
                FillPattern::PointPattern { .. } => structures.push(pattern),
            }
        }
        self.hatching(&mut bytes, code, &hatches, &mut tail);
        let elements = self.structure(&mut bytes, code, &structures, &mut tail)?;
        bytes.append(&tail)?;
        bytes.append(&elements)?;
        self.finish(bytes, 0, Picture::area(&tail, &elements))
    }

    fn hatching(
        &mut self,
        bytes: &mut SymbolBytes,
        code: Code,
        hatches: &[&FillPattern],
        tail: &mut AreaTail,
    ) {
        let mut lines: Vec<_> = hatches
            .iter()
            .filter_map(|pattern| match pattern {
                FillPattern::LinePattern {
                    angle,
                    line_spacing,
                    line_offset,
                    line_color,
                    line_width,
                    ..
                } => Some((
                    *angle,
                    *line_spacing,
                    *line_offset,
                    *line_color,
                    *line_width,
                )),
                FillPattern::PointPattern { .. } => None,
            })
            .collect();
        // One that draws nothing does not take the place of one that does.
        lines.retain(|&(_, _, _, color, width)| {
            units_u16(width.get()) > 0 && self.colors.number(color).is_some()
        });
        let mut lines = lines.into_iter();
        let Some((angle, spacing, offset, color, width)) = lines.next() else {
            return;
        };
        let Some(color_number) = self.color(bytes, color) else {
            return;
        };
        let mut has_offset = offset.get() != 0.;
        tail.hatch_mode = 1;
        tail.hatch_color = color_number;
        tail.hatch_line_width = units_u16(width.get());
        tail.hatch_distance = units_u16(spacing.get());
        tail.hatch_angle_1 = to_tenths_of_degree(angle);
        if let Some((second_angle, second_spacing, second_offset, second_color, second_width)) =
            lines.next()
        {
            if second_color == color && second_spacing == spacing && second_width == width {
                tail.hatch_mode = AreaTail::HATCH_CROSS;
                tail.hatch_angle_2 = to_tenths_of_degree(second_angle);
                has_offset |= second_offset.get() != 0.;
            } else {
                self.warnings
                    .symbol(code, "a hatch unlike the first was dropped");
            }
        }
        if lines.next().is_some() {
            self.warnings
                .symbol(code, "hatches beyond two were dropped");
        }
        if has_offset {
            self.warnings.symbol(code, "a hatch's offset was dropped");
        }
    }

    fn structure(
        &mut self,
        bytes: &mut SymbolBytes,
        code: Code,
        structures: &[&FillPattern],
        tail: &mut AreaTail,
    ) -> Result<Vec<Element>> {
        let mut points: Vec<_> = structures
            .iter()
            .filter_map(|pattern| match pattern {
                FillPattern::PointPattern {
                    clip_options,
                    angle,
                    line_spacing,
                    line_offset,
                    offset_along_line,
                    point_distance,
                    irregularity,
                    point,
                    ..
                } => Some((
                    *clip_options,
                    *angle,
                    *line_spacing,
                    *line_offset,
                    *offset_along_line,
                    *point_distance,
                    *irregularity,
                    point,
                )),
                FillPattern::LinePattern { .. } => None,
            })
            .collect();
        // One that draws nothing does not take the place of one that does.
        points.retain(|&(.., point)| !super::point::is_empty(point));
        let Some(&(clip, angle, spacing, offset, along, distance, irregularity, point)) =
            points.first()
        else {
            return Ok(Vec::new());
        };
        let elements = self.elements(bytes, code, point, geo_types::Coord::zero())?;
        let second_elements = match points.get(1) {
            Some(&(.., second)) => {
                // Only to compare: its colors do not count as used.
                let mut unused = self.start(0, symbol_type::AREA, &SymbolCommon::default());
                self.elements(&mut unused, code, second, geo_types::Coord::zero())?
            }
            None => Vec::new(),
        };
        let shifted = points.get(1).is_some_and(|&(c, a, s, o, al, d, i, _)| {
            second_elements == elements
                && std::mem::discriminant(&c) == std::mem::discriminant(&clip)
                && (a - angle).abs() < 1e-9
                && s == spacing
                && d == distance
                && i == irregularity
                && (o.get() - spacing.get() / 2.).abs() < 0.005
                && (al.get() - distance.get() / 2.).abs() < 0.005
        });
        if offset.get() != 0. || along.get() != 0. {
            self.warnings
                .symbol(code, "a structure's offsets were dropped");
        }
        if points.len() > if shifted { 2 } else { 1 } {
            self.warnings
                .symbol(code, "structures beyond the first were dropped");
        }
        tail.structure_mode = if shifted {
            AreaTail::STRUCTURE_SHIFTED
        } else {
            AreaTail::STRUCTURE_ALIGNED
        };
        tail.structure_draw = clip as u8;
        tail.structure_width = units_u16(distance.get());
        tail.structure_height = units_u16(if shifted {
            spacing.get() / 2.
        } else {
            spacing.get()
        });
        tail.structure_angle = to_tenths_of_degree(angle);
        let percent = |share: f64| (share * 100.).round() as u8;
        let rows = if shifted { 2. } else { 1. };
        tail.structure_variation_x = percent(irregularity.along_rows.get());
        tail.structure_variation_y = percent(irregularity.across_rows.get() * rows);
        tail.structure_minimum_distance = units_u16(irregularity.minimum_distance.get());
        tail.data_size = data_size(&elements)?;
        Ok(elements)
    }
}
