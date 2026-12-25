//! Line symbols.
//!
//! One OCAD line symbol can draw a main line, a framing line around it and a
//! double line with borders. The map model draws each with a line symbol of
//! its own, so a symbol that needs more than one becomes a combined line
//! symbol of private components, as Mapper reads it: main line, then double line,
//! then framing.

use std::io::Cursor;

use binrw::BinRead as _;

use super::icon::Picture;
use super::point::{data_size, extent, is_empty};
use super::raw::{Element, LineTail, read_elements, symbol_type};
use super::write::{LineParts, NO_MINIMUM_SIZE, SymbolBytes, Writer, units_i16, units_u16};
use super::{BEVEL_FLAT, LINE_STYLES, PLAIN_LINE_STYLES, Reader, line_style, read_line_style};
use crate::colors::SymbolColor;
use crate::ocd::Result;
use crate::ocd::units::length;
use crate::symbols::{
    BorderDash, BorderStyle, CapStyle, CombinedLineSymbol, DashStyle, DashSymbol, GroupDashes,
    JoinStyle, LineSymbol, LineSymbolBorder, MidSymbol, MidSymbolPlacement, PointSymbol,
    PublicOrPrivateSymbol, Symbol, SymbolCommon,
};
use crate::{Code, NonNegativeF64};

impl Reader<'_> {
    /// A line symbol, or a combined line symbol if it has a framing or double
    /// line besides its main line.
    pub(super) fn line_symbol(
        &mut self,
        common: SymbolCommon,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<Symbol> {
        let tail = LineTail::read_le(cursor)?;
        let code = common.code;
        let mut main = LineSymbol::new(code, common.name.clone());
        main.common = common.clone();
        self.main_line(&mut main, &tail);
        if tail.decrease_mode != 0 {
            self.warnings.symbol(
                code,
                "symbols decreasing along the line are drawn at full size",
            );
        }
        self.line_point_symbols(&mut main, &tail, cursor)?;

        // While nothing else draws with the main line, it can be the framing or
        // the double line itself.
        let new_line = || LineSymbol::new(code, common.name.clone());
        let mut framing = None;
        if tail.framing_width > 0 {
            framing = draws_on_its_own(&main).then(new_line);
            self.framing_line(framing.as_mut().unwrap_or(&mut main), &tail);
        }
        let mut double = None;
        if is_visible_double_line(&tail) {
            double = (is_dashed(&main) || draws_on_its_own(&main)).then(new_line);
            self.double_line(double.as_mut().unwrap_or(&mut main), &tail);
        }

        if tail.double_flags & LineTail::DOUBLE_BACKGROUND_ON != 0 {
            self.warnings
                .symbol(code, "the double line's background color is not supported");
        }

        if framing.is_none() && double.is_none() {
            return Ok(main.into());
        }
        let mut combined = CombinedLineSymbol::new(code, common.name.clone());
        combined.common = common;
        let parts = [
            Some((main, " - main line")),
            double.map(|d| (d, " - double line")),
            framing.map(|f| (f, " - framing")),
        ];
        for (mut part, suffix) in parts.into_iter().flatten() {
            part.common.name.push_str(suffix);
            part.common.is_hidden = false;
            part.common.is_protected = false;
            part.common.custom_icon = None;
            combined.push_component(PublicOrPrivateSymbol::Private(part));
        }
        Ok(combined.into())
    }

    /// Width, color, caps, joins, offsets and dashes of the main line.
    fn main_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        let code = symbol.common.code;
        symbol.line_width = length(tail.line_width);
        symbol.color = if tail.line_width > 0 {
            self.color(tail.line_color)
        } else {
            SymbolColor::NoColor
        };
        let (cap_style, join_style) = read_line_style(&LINE_STYLES, tail.line_style)
            .unwrap_or_else(|| {
                self.warnings.symbol(
                    code,
                    "an unknown line style was read as bevel joins and flat caps",
                );
                (CapStyle::Flat, JoinStyle::Bevel)
            });
        symbol.cap_style = cap_style;
        // OCAD draws round joins whenever the caps are pointed.
        symbol.join_style = if matches!(cap_style, CapStyle::Pointed) {
            JoinStyle::Round
        } else {
            join_style
        };
        symbol.start_offset = length(tail.distance_from_start);
        symbol.end_offset = length(tail.distance_to_end);
        if tail.main_gap == 0 && tail.secondary_gap == 0 {
            symbol.dash_style = DashStyle::NotDashed {
                segment_length: length(tail.main_length),
                end_length: length(tail.end_length),
            };
        } else if tail.main_length == 0 {
            self.warnings
                .symbol(code, "the dash pattern has no dash length and was not read");
        } else {
            symbol.dash_style = self.dash_style(code, tail);
        }
    }

    /// The dash pattern of a dashed line, read as Mapper reads it.
    fn dash_style(&mut self, code: Code, tail: &LineTail) -> DashStyle {
        let main_length = i32::from(tail.main_length);
        let end_length = i32::from(tail.end_length);
        let end_length_is_half = (main_length - 2 * end_length).abs() <= 1;
        if tail.main_gap == 0 {
            // Only the secondary gap: one dash per group, the gap swapped.
            if end_length != 0 && (tail.end_gap != 0 || !end_length_is_half) {
                self.approximated_ends(code);
            }
            return DashStyle::Dashed {
                dash_length: length(main_length - i32::from(tail.secondary_gap)),
                break_length: length(tail.secondary_gap),
                dash_group: GroupDashes::default(),
            };
        }
        let distinct_end = end_length != 0 && end_length != main_length;
        if (distinct_end && !end_length_is_half)
            || (end_length != 0 && tail.end_gap != tail.secondary_gap)
        {
            self.approximated_ends(code);
        }
        if tail.secondary_gap == 0 {
            return DashStyle::Dashed {
                dash_length: length(tail.main_length),
                break_length: length(tail.main_gap),
                dash_group: GroupDashes::UnGrouped {
                    half_outer_dashes: distinct_end
                        && f64::from(end_length) / f64::from(main_length) <= 0.75,
                },
            };
        }
        let in_group_break = i32::from(tail.secondary_gap);
        DashStyle::Dashed {
            dash_length: length(f64::from(main_length - in_group_break) / 2.),
            break_length: length(tail.main_gap),
            dash_group: GroupDashes::Grouped {
                dashes_in_group: 2,
                in_group_break_length: length(in_group_break),
            },
        }
    }

    fn approximated_ends(&mut self, code: Code) {
        self.warnings.symbol(
            code,
            "the length or gap of the first and last dashes was approximated",
        );
    }

    /// The point symbols along the line, at its corners and at its ends,
    /// which follow the line symbol in the file.
    fn line_point_symbols(
        &mut self,
        symbol: &mut LineSymbol,
        tail: &LineTail,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<()> {
        let code = symbol.common.code;
        let mut is_one_off = false;
        let mut slot = |size, is_on: bool| -> Result<_> {
            let elements = read_elements(cursor, size)?;
            is_one_off |= !is_on && !elements.is_empty();
            Ok((is_on && !elements.is_empty()).then(|| self.point_pattern(code, &elements)))
        };
        let is_active = |flag| tail.active_symbols & flag != 0;
        let primary = slot(tail.primary_data_size, true)?;
        let secondary = slot(tail.secondary_data_size, is_active(LineTail::USE_SECONDARY))?;
        let corner = slot(tail.corner_data_size, is_active(LineTail::USE_CORNER))?;
        let start = slot(tail.start_data_size, is_active(LineTail::USE_START))?;
        let end = slot(tail.end_data_size, is_active(LineTail::USE_END))?;
        if is_one_off {
            self.warnings
                .symbol(code, "a point symbol that is switched off was left out");
        }

        // With only a secondary gap, Mapper swaps the gaps.
        let gaps_swapped = tail.secondary_gap != 0 && tail.main_gap == 0 && tail.main_length != 0;
        let placement = if gaps_swapped == primary.is_some() {
            MidSymbolPlacement::CenterOfDashGroup
        } else {
            MidSymbolPlacement::CenterOfGap
        };
        if primary.is_some() && secondary.is_some() {
            self.warnings
                .symbol(code, "the secondary point symbol was skipped");
        }
        let is_primary = primary.is_some();
        symbol.mid_symbol = primary.or(secondary).map(|point| {
            let mut mid = mid_symbol(point, tail);
            mid.mid_symbol_placement = placement;
            if is_primary {
                mid.mid_symbols_per_spot = u16::try_from(tail.primary_symbol_count).unwrap_or(0);
                mid.mid_symbol_distance = length(tail.primary_symbol_distance);
            }
            Box::new(mid)
        });
        symbol.start_symbol = start.map(Box::new);
        symbol.end_symbol = end.map(Box::new);
        if let Some(corner) = corner {
            // OCAD leaves out the corner symbol at the ends when the line has
            // both a start and an end symbol.
            let suppress = symbol.start_symbol.is_some() && symbol.end_symbol.is_some();
            if suppress && code.major != 799 {
                self.warnings
                    .symbol(code, "the dash symbol is suppressed at the line ends");
            }
            symbol.dash_symbol = Some(Box::new(DashSymbol {
                suppress_dash_symbol_at_ends: suppress,
                scale_dash_symbol: true,
                dash_symbol: corner,
            }));
        }
        Ok(())
    }

    /// Make `symbol` the framing line.
    fn framing_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        symbol.line_width = length(tail.framing_width);
        symbol.color = self.color(tail.framing_color);
        match read_line_style(PLAIN_LINE_STYLES, tail.framing_style) {
            Some(style) => (symbol.cap_style, symbol.join_style) = style,
            None => self.warnings.symbol(
                symbol.common.code,
                "the framing line style is not supported",
            ),
        }
    }

    /// Make `symbol` the double line: its filling, borders and their dashes.
    fn double_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        symbol.line_width = length(tail.double_width);
        symbol.color = if tail.double_width > 0 && tail.double_flags & LineTail::DOUBLE_FILL_ON != 0
        {
            self.color(tail.double_fill_color)
        } else {
            SymbolColor::NoColor
        };
        symbol.cap_style = CapStyle::Flat;
        symbol.join_style = JoinStyle::Miter;

        let dashed = tail.double_gap > 0 && tail.double_mode != LineTail::DOUBLE_CONTINUOUS;
        let dash = || BorderDash {
            dash_length: length(tail.double_length),
            break_length: length(tail.double_gap),
        };
        let left = LineSymbolBorder {
            color: self.border_color(tail.double_left_width, tail.double_left_color),
            width: length(tail.double_left_width),
            shift: length(f64::from(tail.double_left_width) / 2.),
            dashed: dashed.then(dash),
        };
        let right = LineSymbolBorder {
            color: self.border_color(tail.double_right_width, tail.double_right_color),
            width: length(tail.double_right_width),
            shift: length(f64::from(tail.double_right_width) / 2.),
            dashed: (dashed && tail.double_mode != LineTail::DOUBLE_LEFT_DASHED).then(dash),
        };
        if dashed && tail.double_mode == LineTail::DOUBLE_ALL_DASHED {
            symbol.dash_style = DashStyle::Dashed {
                dash_length: length(tail.double_length),
                break_length: length(tail.double_gap),
                dash_group: GroupDashes::default(),
            };
        }
        symbol.border = Some(if left == right {
            BorderStyle::SymmetricBorder { both: left }
        } else {
            BorderStyle::AsymmetricBorder { left, right }
        });
    }

    fn border_color(&mut self, width: i16, color: u16) -> SymbolColor {
        if width > 0 {
            self.color(color)
        } else {
            SymbolColor::NoColor
        }
    }
}

/// Whether the main line draws something itself, so another line cannot
/// take its place.
fn draws_on_its_own(symbol: &LineSymbol) -> bool {
    (symbol.line_width.get() > 0. && symbol.color != SymbolColor::NoColor)
        || symbol
            .mid_symbol
            .as_ref()
            .is_some_and(|mid| !is_empty(&mid.mid_symbol))
}

/// Whether the line itself is dashed.
pub fn is_dashed(symbol: &LineSymbol) -> bool {
    matches!(symbol.dash_style, DashStyle::Dashed { .. })
}

fn is_visible_double_line(tail: &LineTail) -> bool {
    tail.double_mode != LineTail::DOUBLE_OFF
        && (tail.double_width > 0 || tail.double_left_width > 0 || tail.double_right_width > 0)
}

/// A mid symbol with Mapper's defaults, and the least number of them `tail`
/// gives: one more than the file says, so none for -1.
fn mid_symbol(symbol: PointSymbol, tail: &LineTail) -> MidSymbol {
    let minimum = match u16::try_from(tail.minimum_symbols) {
        Ok(more @ 1..) => more + 1,
        _ => 0,
    };
    MidSymbol {
        mid_symbols_per_spot: 1,
        mid_symbol_distance: NonNegativeF64::zero(),
        minimum_mid_symbol_count: minimum,
        minimum_mid_symbol_count_when_closed: minimum,
        show_at_least_one_mid_symbol: tail.minimum_symbols >= 0,
        mid_symbol_placement: MidSymbolPlacement::default(),
        mid_symbol: symbol,
    }
}

impl Writer<'_> {
    /// One OCAD line symbol drawing `parts`.
    pub(super) fn line_symbol(
        &mut self,
        number: i32,
        common: &SymbolCommon,
        parts: LineParts<'_>,
    ) -> Result<usize> {
        let code = common.code;
        let mut bytes = self.start(number, symbol_type::LINE, common);
        let mut tail = LineTail::default();
        let lines = [parts.main, parts.framing, parts.double];
        if lines
            .iter()
            .flatten()
            .any(|line| line.minimum_length.get() > 0.)
        {
            self.warnings.map(NO_MINIMUM_SIZE);
        }
        // The main line, or else the double line, carries the line's point
        // symbols and offsets.
        let carrier = parts.main.or(parts.double);
        if let Some(main) = parts.main {
            if let Some(color) = self.color(&mut bytes, main.color) {
                tail.line_color = color;
                tail.line_width = units_u16(main.line_width.get());
            }
            let style = line_style(&LINE_STYLES, main.cap_style, main.join_style);
            tail.line_style = style.unwrap_or_else(|| {
                self.warnings.symbol(code, "the line's caps and joins have no OCAD style; written as bevel joins and flat caps");
                BEVEL_FLAT
            });
            self.dash_pattern(code, main, &mut tail);
        } else if let Some(double) = parts.double
            && let DashStyle::NotDashed {
                segment_length,
                end_length,
            } = &double.dash_style
        {
            tail.main_length = units_i16(segment_length.get());
            tail.end_length = units_i16(end_length.get());
        }
        if let Some(carrier) = carrier {
            tail.distance_from_start = units_i16(carrier.start_offset.get());
            tail.distance_to_end = units_i16(carrier.end_offset.get());
        }
        if let Some(framing) = parts.framing
            && let Some(color) = self.color(&mut bytes, framing.color)
        {
            tail.framing_color = color;
            tail.framing_width = units_i16(framing.line_width.get());
            let style = line_style(PLAIN_LINE_STYLES, framing.cap_style, framing.join_style);
            tail.framing_style = style.unwrap_or_else(|| {
                self.warnings.symbol(
                    code,
                    "the framing's caps and joins have no OCAD style; written as bevel joins and flat caps",
                );
                BEVEL_FLAT
            });
        }
        if let Some(double) = parts.double {
            self.double_line(&mut bytes, code, double, &mut tail);
        }
        let elements = match carrier {
            Some(carrier) => self.line_point_symbols(&mut bytes, carrier, &mut tail)?,
            None => Default::default(),
        };
        bytes.append(&tail)?;
        bytes.append(&elements)?;
        // As OCAD and Mapper reckon it: the widest of the lines, a double
        // line with its borders, or the point symbols.
        let double = [
            tail.double_width,
            tail.double_left_width,
            tail.double_right_width,
        ]
        .into_iter()
        .map(|width| i32::from(width.max(0)))
        .sum::<i32>();
        let width = [
            i32::from(tail.line_width),
            i32::from(tail.framing_width.max(0)),
            double,
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        let extent = (width / 2).max(extent(elements.iter().flatten()));
        self.finish(bytes, extent, Picture::line(&tail, &elements))
    }

    /// The dash pattern of the main line.
    fn dash_pattern(&mut self, code: Code, main: &LineSymbol, tail: &mut LineTail) {
        let (dash_length, break_length, group) = match &main.dash_style {
            DashStyle::NotDashed {
                segment_length,
                end_length,
            } => {
                tail.main_length = units_i16(segment_length.get());
                tail.end_length = units_i16(end_length.get());
                return;
            }
            DashStyle::Dashed {
                dash_length,
                break_length,
                dash_group,
            } => (dash_length.get(), break_length.get(), dash_group),
        };
        let centered_in_dashes = main.mid_symbol.as_ref().is_some_and(|mid| {
            !is_empty(&mid.mid_symbol)
                && mid.mid_symbol_placement != MidSymbolPlacement::CenterOfGap
        });
        if let GroupDashes::Grouped {
            dashes_in_group: dashes_in_group @ 2..,
            in_group_break_length,
        } = group
        {
            if *dashes_in_group != 2 {
                self.warnings
                    .symbol(code, "dash groups other than pairs were written as pairs");
            }
            if centered_in_dashes {
                self.warnings.symbol(
                    code,
                    "mid symbols on groups of dashes were moved to the gaps between them",
                );
            }
            let in_group_break = in_group_break_length.get();
            tail.main_length = units_i16(2. * dash_length + in_group_break);
            tail.main_gap = units_i16(break_length);
            tail.secondary_gap = units_i16(in_group_break);
            tail.end_length = tail.main_length;
            tail.end_gap = tail.secondary_gap;
            return;
        }
        let has_half_ends = *group
            == GroupDashes::UnGrouped {
                half_outer_dashes: true,
            };
        if centered_in_dashes {
            // Only a secondary gap, as Mapper writes a dashed line with mid
            // symbols: they are centered in the dashes then.
            if has_half_ends {
                self.warnings.symbol(code, "half outer dashes were dropped");
            }
            tail.main_length = units_i16(dash_length + break_length);
            tail.end_length = tail.main_length / 2;
            tail.secondary_gap = units_i16(break_length);
        } else {
            tail.main_length = units_i16(dash_length);
            tail.end_length = if has_half_ends {
                tail.main_length / 2
            } else {
                tail.main_length
            };
            tail.main_gap = units_i16(break_length);
        }
    }

    /// The double line's filling and borders.
    fn double_line(
        &mut self,
        bytes: &mut SymbolBytes,
        code: Code,
        double: &LineSymbol,
        tail: &mut LineTail,
    ) {
        let (left, right) = match &double.border {
            Some(BorderStyle::SymmetricBorder { both }) => (both, both),
            Some(BorderStyle::AsymmetricBorder { left, right }) => (left, right),
            None => return,
        };
        if !matches!(double.cap_style, CapStyle::Flat)
            || !matches!(double.join_style, JoinStyle::Miter)
        {
            self.warnings.symbol(
                code,
                "a line with borders was written with flat caps and miter joins",
            );
        }
        tail.double_width = units_i16(double.line_width.get());
        if let Some(color) = self.color(bytes, double.color) {
            tail.double_flags |= LineTail::DOUBLE_FILL_ON;
            tail.double_fill_color = color;
        }
        // The dashes of the line itself, which its borders follow.
        let line_dash = self.double_line_dash(code, double);
        let mut border = |border: &LineSymbolBorder| {
            let width = units_i16(border.width.get());
            let dash = border.dashed.as_ref().map(DashUnits::of);
            match self.color(bytes, border.color) {
                Some(color) if width > 0 => {
                    if (border.shift.get() - border.width.get() / 2.).abs() > 0.005 {
                        self.warnings
                            .symbol(code, "a border's shift was written as half its width");
                    }
                    WrittenBorder {
                        color,
                        width,
                        dash: dash.or(line_dash),
                    }
                }
                _ => WrittenBorder {
                    color: 0,
                    width: 0,
                    dash,
                },
            }
        };
        let (left, right) = (border(left), border(right));
        (tail.double_left_color, tail.double_left_width) = (left.color, left.width);
        (tail.double_right_color, tail.double_right_width) = (right.color, right.width);

        let fill_dash = line_dash.filter(|_| tail.double_flags & LineTail::DOUBLE_FILL_ON != 0);
        tail.double_mode = match (left.dash, right.dash) {
            _ if fill_dash.is_some() => LineTail::DOUBLE_ALL_DASHED,
            (None, None) => LineTail::DOUBLE_CONTINUOUS,
            (Some(_), None) => LineTail::DOUBLE_LEFT_DASHED,
            (Some(_), Some(_)) => LineTail::DOUBLE_BORDERS_DASHED,
            (None, Some(_)) => {
                self.warnings.symbol(
                    code,
                    "a dashed right border alone was written with the left one dashed too",
                );
                LineTail::DOUBLE_BORDERS_DASHED
            }
        };
        // One pattern for all: that of the first border drawn, if any.
        let drawn: Vec<DashUnits> = [&left, &right]
            .into_iter()
            .filter(|border| border.width > 0)
            .filter_map(|border| border.dash)
            .chain(fill_dash)
            .collect();
        if drawn.iter().any(|dash| *dash != drawn[0]) {
            self.warnings.symbol(
                code,
                "the dashes of a line and its borders differ; all were written alike",
            );
        }
        if let Some(dash) = drawn.first().copied().or(left.dash).or(right.dash) {
            tail.double_length = dash.length;
            tail.double_gap = dash.gap;
        }
    }

    /// The dashes of a line with borders itself, if it is dashed.
    fn double_line_dash(&mut self, code: Code, double: &LineSymbol) -> Option<DashUnits> {
        let DashStyle::Dashed {
            dash_length,
            break_length,
            dash_group,
        } = &double.dash_style
        else {
            return None;
        };
        let is_plain = match dash_group {
            GroupDashes::Grouped {
                dashes_in_group, ..
            } => *dashes_in_group <= 1,
            GroupDashes::UnGrouped { half_outer_dashes } => !half_outer_dashes,
        };
        if !is_plain {
            self.warnings.symbol(
                code,
                "groups of dashes and half outer dashes were dropped from a line with borders",
            );
        }
        if double
            .mid_symbol
            .as_ref()
            .is_some_and(|mid| !is_empty(&mid.mid_symbol))
        {
            self.warnings.symbol(
                code,
                "mid symbols on a dashed line with borders do not follow its dashes",
            );
        }
        Some(DashUnits {
            length: units_i16(dash_length.get()),
            gap: units_i16(break_length.get()),
        })
    }

    /// The point symbols along, at the corners of and at the ends of
    /// `line`, in that order, with their data sizes set in `tail`.
    fn line_point_symbols(
        &mut self,
        bytes: &mut SymbolBytes,
        line: &LineSymbol,
        tail: &mut LineTail,
    ) -> Result<[Vec<Element>; 5]> {
        let code = line.common.code;
        let origin = geo_types::Coord::zero();
        let (primary, secondary) = self.mid_symbols(bytes, line, tail)?;
        let mut draw = |point: Option<&PointSymbol>| match point {
            Some(point) => self.elements(bytes, code, point, origin),
            None => Ok(Vec::new()),
        };
        let corner = draw(line.dash_symbol.as_ref().map(|dash| &dash.dash_symbol))?;
        let start = draw(line.start_symbol.as_deref())?;
        let end = draw(line.end_symbol.as_deref())?;
        if let Some(dash) = &line.dash_symbol
            && !corner.is_empty()
        {
            // OCAD leaves out the corner symbol at the ends of a line that has
            // both a start and an end symbol, and only then.
            let suppressed = !start.is_empty() && !end.is_empty();
            if dash.suppress_dash_symbol_at_ends != suppressed {
                self.warnings.symbol(
                    code,
                    if suppressed {
                        "the dash symbol is left out at the line ends in OCAD"
                    } else {
                        "the dash symbol is drawn at the line ends too in OCAD"
                    },
                );
            }
            if !dash.scale_dash_symbol {
                self.warnings
                    .symbol(code, "OCAD always scales the dash symbol at corners");
            }
        }
        // OCAD 11 and later draw only the point symbols marked active, as
        // OCAD itself and Mapper mark every one that has elements.
        for (elements, flag) in [
            (&secondary, LineTail::USE_SECONDARY),
            (&corner, LineTail::USE_CORNER),
            (&start, LineTail::USE_START),
            (&end, LineTail::USE_END),
        ] {
            if !elements.is_empty() {
                tail.active_symbols |= flag;
            }
        }
        let elements = [primary, secondary, corner, start, end];
        tail.primary_data_size = data_size(&elements[0])?;
        tail.secondary_data_size = data_size(&elements[1])?;
        tail.corner_data_size = data_size(&elements[2])?;
        tail.start_data_size = data_size(&elements[3])?;
        tail.end_data_size = data_size(&elements[4])?;
        Ok(elements)
    }

    /// The elements of the primary and the secondary symbol along `line`: its
    /// mid symbol and its second one, in the places that suit them.
    fn mid_symbols(
        &mut self,
        bytes: &mut SymbolBytes,
        line: &LineSymbol,
        tail: &mut LineTail,
    ) -> Result<(Vec<Element>, Vec<Element>)> {
        let code = line.common.code;
        let origin = geo_types::Coord::zero();
        let mut primary = Vec::new();
        let mut secondary = Vec::new();
        if let Some(mid) = &line.mid_symbol
            && !is_empty(&mid.mid_symbol)
        {
            let count = mid.minimum_mid_symbol_count;
            let minimum = count.max(mid.minimum_mid_symbol_count_when_closed);
            if count != mid.minimum_mid_symbol_count_when_closed {
                self.warnings.symbol(
                    code,
                    "the least number of mid symbols is the same for closed and open lines in OCAD",
                );
            }
            // One less than the least number: 0 for one, -1 for none.
            tail.minimum_symbols = if minimum > 0 {
                i16::try_from(minimum - 1).unwrap_or(i16::MAX)
            } else if mid.show_at_least_one_mid_symbol {
                0
            } else {
                -1
            };
            let elements = self.elements(bytes, code, &mid.mid_symbol, origin)?;
            let in_dash_groups = mid.mid_symbol_placement == MidSymbolPlacement::CenterOfDashGroup;
            if in_dash_groups && !is_dashed(line) && mid.mid_symbols_per_spot <= 1 {
                secondary = elements;
            } else {
                tail.primary_symbol_count =
                    i16::try_from(mid.mid_symbols_per_spot).unwrap_or(i16::MAX);
                tail.primary_symbol_distance = units_i16(mid.mid_symbol_distance.get());
                primary = elements;
            }
        }
        Ok((primary, secondary))
    }
}

/// The lengths of a dash and the gap after it, in file units.
#[derive(Clone, Copy, PartialEq, Eq)]
struct DashUnits {
    length: i16,
    gap: i16,
}

impl DashUnits {
    fn of(dash: &BorderDash) -> Self {
        Self {
            length: units_i16(dash.dash_length.get()),
            gap: units_i16(dash.break_length.get()),
        }
    }
}

/// A border of a double line. One that draws nothing has no width.
struct WrittenBorder {
    color: u16,
    width: i16,
    dash: Option<DashUnits>,
}
